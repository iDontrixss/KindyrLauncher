//! Extensiones del núcleo para la interfaz de Kindyr: edición de instancias (nombre, icono, ajustes de
//! lanzamiento, versión, modpack) y listas de versiones de loaders.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kp_download::{Checksum, DownloadItem};
use kp_forge::ForgeKind;
use kp_instance::{Instance, Loader};
use kp_java::JavaRuntime;
use kp_minecraft::{GameExit, LaunchOptions, OnlineAuth, ResolvedVersion};
use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult, NullSink};
use serde_json::{json, Value};

use crate::{Core, LoaderChoice};

pub(crate) const MIN_MEMORY_MB: u32 = 512;
pub(crate) const MAX_MEMORY_MB: u32 = 32768;
/// RAM por defecto sin poder consultar la del equipo.
const FALLBACK_MEMORY_MB: u32 = 4096;
/// Tope de los argumentos JVM que se guardan en una instancia.
const MAX_STORED_JVM_ARGS_BYTES: usize = 500;
const MAX_ICON_BYTES: u64 = 5 * 1024 * 1024;
const ICON_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// Memoria física total del equipo en bytes (Windows: `GlobalMemoryStatusEx`; Linux: `/proc/meminfo`).
#[cfg(windows)]
fn total_physical_memory_bytes() -> Option<u64> {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }
    let mut status = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    // SAFETY: `status` es una MEMORYSTATUSEX con `dwLength` rellenado y vive durante la llamada.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0 && status.total_phys > 0).then_some(status.total_phys)
}

#[cfg(not(windows))]
fn total_physical_memory_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb: u64 = text.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.trim().trim_end_matches("kB").trim().parse().ok()?;
    Some(kb * 1024)
}

/// Memoria física total del equipo en MB (consultada una sola vez). `None` si no se puede saber.
pub fn total_physical_memory_mb() -> Option<u64> {
    static TOTAL: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *TOTAL.get_or_init(|| total_physical_memory_bytes().map(|b| b / (1024 * 1024)))
}

/// RAM por defecto para una instancia nueva según la memoria del equipo: ≤ 4 GB → 2048 MB; ≤ 8 GB → 3072 MB;
/// más → 4096 MB (sin dato, 4096 MB). Siempre dentro de `MIN_MEMORY_MB..=MAX_MEMORY_MB`.
pub fn memory_default_for(total_mb: Option<u64>) -> u32 {
    let mb = match total_mb {
        Some(total) if total <= 4096 => 2048,
        Some(total) if total <= 8192 => 3072,
        _ => FALLBACK_MEMORY_MB,
    };
    mb.clamp(MIN_MEMORY_MB, MAX_MEMORY_MB)
}

/// RAM por defecto de una instancia nueva en este equipo (ver `memory_default_for`).
pub fn default_memory_mb() -> u32 {
    memory_default_for(total_physical_memory_mb())
}

/// Versión de un loader para una versión de Minecraft.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LoaderVersionInfo {
    pub version: String,
    pub stable: bool,
}

/// Icono elegido para una instancia.
#[derive(Debug, Clone)]
pub enum IconChoice {
    /// Sin icono.
    None,
    /// Preset de Font Awesome (`fa`, sin prefijo) con color de fondo `#rrggbb`.
    Preset { fa: String, bg: String },
    /// Imagen local que se copia a la carpeta de la instancia.
    File(PathBuf),
}

/// Proyecto de Modrinth que se instala solo al crear una instancia (dependencia base del loader).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaseDep {
    pub project_id: &'static str,
    /// Loader exacto con el que se busca la versión (sin respaldo entre loaders).
    pub loader: &'static str,
    pub label: &'static str,
}

/// Fabric API en Modrinth (`fabric-api`).
pub const FABRIC_API: BaseDep = BaseDep { project_id: "P7dR8mSH", loader: "fabric", label: "Fabric API" };
/// QSL (Quilted Fabric API) en Modrinth (`qsl`).
pub const QSL: BaseDep = BaseDep { project_id: "qvIfYCYJ", loader: "quilt", label: "QSL" };

/// Dependencias base por loader. Fabric: Fabric API. Quilt: solo QSL; no se usa Fabric API como respaldo porque
/// requiere `fabricloader` y Quilt no lo cumple (el juego aborta al cargar, comprobado con 1.21.1). Forge y
/// NeoForge no necesitan ninguna API aparte: sus mods declaran sus propias dependencias.
pub fn base_dependencies(loader: &Loader) -> Vec<BaseDep> {
    match loader {
        Loader::Fabric => vec![FABRIC_API],
        Loader::Quilt => vec![QSL],
        Loader::Vanilla | Loader::Forge | Loader::Neoforge => Vec::new(),
    }
}

fn invalid(msg: impl Into<String>) -> KpError {
    KpError::new(ErrorCode::InstanceInvalid, msg)
}

/// Clave de orden de una versión de loader: números de la base (`0.20.1`, `21.1.267`), las versiones
/// finales por encima de las `-beta`/`-rc` de la misma base, y los números del sufijo (`beta.10` > `beta.9`).
fn loader_version_key(version: &str) -> (Vec<u64>, bool, Vec<u64>) {
    let (base, suffix) = match version.find(['-', '+']) {
        Some(i) => (&version[..i], &version[i + 1..]),
        None => (version, ""),
    };
    let nums = |s: &str| s.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).map(|p| p.parse().unwrap_or(0)).collect::<Vec<u64>>();
    (nums(base), suffix.is_empty(), nums(suffix))
}

fn ascending_with_last_stable(mut list: Vec<LoaderVersionInfo>) -> Vec<LoaderVersionInfo> {
    // Las fuentes no garantizan el orden (Quilt llega desordenado): se ordena por versión, de la más
    // antigua a la más nueva, para que "la última estable" sea siempre la más reciente.
    list.sort_by_cached_key(|v| loader_version_key(&v.version));
    if !list.is_empty() && !list.iter().any(|v| v.stable) {
        if let Some(last) = list.last_mut() {
            last.stable = true;
        }
    }
    list
}

fn validate_memory(value: Option<u32>) -> KpResult<Option<u32>> {
    match value {
        Some(mb) if !(MIN_MEMORY_MB..=MAX_MEMORY_MB).contains(&mb) => {
            Err(invalid(format!("RAM inválida: usa números {MIN_MEMORY_MB}-{MAX_MEMORY_MB}.")))
        }
        other => Ok(other),
    }
}

impl Core {
    /// Versiones del loader para una versión de Minecraft, de la más antigua a la más nueva.
    /// Loader desconocido, vanilla o sin versiones: lista vacía.
    pub async fn loader_versions_for(&self, loader: &str, mc_version: &str) -> KpResult<Vec<LoaderVersionInfo>> {
        let mc = mc_version.trim();
        if mc.is_empty() {
            return Ok(Vec::new());
        }
        match loader {
            "fabric" => match match &self.loader_meta_base {
                Some(base) => kp_instance::fabric_loader_versions_from(&self.dl, &self.paths.meta_dir(), mc, base).await,
                None => kp_instance::fabric_loader_versions(&self.dl, &self.paths.meta_dir(), mc).await,
            } {
                Ok(list) => Ok(ascending_with_last_stable(
                    list.into_iter().map(|l| LoaderVersionInfo { version: l.version, stable: l.stable }).collect(),
                )),
                Err(e) if e.code == ErrorCode::InstanceInvalid => Ok(Vec::new()),
                Err(e) => Err(e),
            },
            "quilt" => match match &self.loader_meta_base {
                Some(base) => kp_instance::quilt_loader_versions_from(&self.dl, &self.paths.meta_dir(), mc, base).await,
                None => kp_instance::quilt_loader_versions(&self.dl, &self.paths.meta_dir(), mc).await,
            } {
                Ok(list) => Ok(ascending_with_last_stable(
                    list.into_iter().map(|l| LoaderVersionInfo { version: l.version, stable: l.stable }).collect(),
                )),
                Err(e) if e.code == ErrorCode::InstanceInvalid => Ok(Vec::new()),
                Err(e) => Err(e),
            },
            "forge" | "neoforge" => {
                let kind = if loader == "forge" { ForgeKind::Forge } else { ForgeKind::NeoForge };
                let all = kp_forge::loader_versions(&self.dl, &self.paths.root, kind, mc).await?;
                // La marca "estable" de la interfaz es la versión por defecto (recomendada en Forge, la más nueva estable en NeoForge).
                let promotions = match kind {
                    ForgeKind::Forge => kp_forge::fetch_forge_promotions(&self.dl, &self.paths.root).await,
                    ForgeKind::NeoForge => None,
                };
                let default = kp_forge::pick_default_version(kind, mc, &all, promotions.as_deref());
                let prefix = format!("{mc}-");
                let list = all
                    .into_iter()
                    .map(|v| {
                        let stable = default.as_deref() == Some(v.as_str());
                        // Forge: el Maven trae "<mc>-<forge>"; la interfaz usa solo la parte del loader.
                        let version = if kind == ForgeKind::Forge { v.strip_prefix(&prefix).unwrap_or(&v).to_string() } else { v };
                        LoaderVersionInfo { version, stable }
                    })
                    .collect();
                Ok(ascending_with_last_stable(list))
            }
            _ => Ok(Vec::new()),
        }
    }

    /// Instala las dependencias base del loader (ver `base_dependencies`) en una instancia recién creada.
    /// Nunca falla: si no hay red, no hay versión compatible o la instalación falla, devuelve avisos (que
    /// también se emiten como `warn`) y la instancia queda creada igual. Respeta el ajuste
    /// `autoInstallBaseDeps` (activado por defecto).
    /// `enabled_override` (por creación) prevalece sobre el ajuste global `autoInstallBaseDeps` cuando es `Some`;
    /// `None` usa el ajuste global.
    pub(crate) async fn install_base_dependencies_with(
        &self,
        instance: &Instance,
        sink: &dyn EventSink,
        cancel: &CancelToken,
        enabled_override: Option<bool>,
    ) -> Vec<String> {
        let mut warnings = Vec::new();
        let enabled = enabled_override
            .unwrap_or_else(|| self.settings_get().ok().and_then(|s| s["autoInstallBaseDeps"].as_bool()).unwrap_or(true));
        let candidates = base_dependencies(&instance.loader);
        if !enabled || candidates.is_empty() {
            return warnings;
        }
        let mut warn = |message: String| {
            sink.emit(Event::Log { level: "warn".into(), message: message.clone() });
            warnings.push(message);
        };
        let labels: Vec<&str> = candidates.iter().map(|d| d.label).collect();
        let game_dir = match self.instances.game_dir(&instance.id) {
            Ok(dir) => dir,
            Err(e) => {
                warn(format!("No se instalaron {}: {}", labels.join(" ni "), e.message));
                return warnings;
            }
        };
        for dep in candidates.iter() {
            let plan = match kp_content::plan_install_exact(&self.modrinth, &self.dl, &game_dir, &instance.mc_version, dep.loader, dep.project_id).await {
                Ok(plan) => plan,
                Err(e) => {
                    warn(format!("No se pudo instalar {} para Minecraft {}: {}. La instancia se creó igual.", dep.label, instance.mc_version, e.message));
                    return warnings;
                }
            };
            if plan.items.is_empty() {
                continue;
            }
            if let Err(e) = kp_content::apply_plan(&self.dl, &game_dir, &plan, sink, cancel).await {
                warn(format!("No se pudo instalar {}: {}. La instancia se creó igual.", dep.label, e.message));
                return warnings;
            }
            crate::log(sink, format!("{} instalado en {}.", dep.label, instance.name));
            return warnings;
        }
        warn(format!(
            "No hay {} compatible con Minecraft {}. La instancia se creó igual; puedes instalarla desde Contenido.",
            labels.join(" ni "),
            instance.mc_version
        ));
        warnings
    }

    pub fn instance_rename(&self, id: &str, name: &str) -> KpResult<Instance> {
        let clean: String = name.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(48).collect();
        if clean.is_empty() {
            return Err(invalid("Elige un nombre válido."));
        }
        self.instances.update(id, |i| {
            i.name = clean;
            Ok(())
        })
    }

    pub fn instance_set_channel(&self, id: &str, channel: &str) -> KpResult<Instance> {
        if !["release", "beta", "alpha"].contains(&channel) {
            return Err(invalid("Canal inválido."));
        }
        self.instances.update(id, |i| {
            i.version_type = Some(channel.to_string());
            Ok(())
        })
    }

    pub fn instance_set_icon(&self, id: &str, icon: IconChoice) -> KpResult<Instance> {
        let dir = self.instances.instance_path(id)?;
        // Valida antes de tocar nada.
        match &icon {
            IconChoice::None => {}
            IconChoice::Preset { fa, bg } => {
                if fa.is_empty() || !fa.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    return Err(invalid("Ícono inválido."));
                }
                let hex = bg.strip_prefix('#').unwrap_or("");
                if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid("Color de ícono inválido."));
                }
            }
            IconChoice::File(path) => {
                let text = path.to_string_lossy();
                if !path.is_absolute() || text.starts_with("\\\\") || text.starts_with("//") {
                    return Err(invalid("El ícono debe estar en un disco local."));
                }
                let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
                if !ICON_EXTS.contains(&ext.as_str()) {
                    return Err(invalid("El ícono debe ser PNG, JPG, WebP o GIF."));
                }
                let meta = std::fs::metadata(path).map_err(|e| KpError::from_io("No se pudo leer el ícono", &e))?;
                if !meta.is_file() {
                    return Err(invalid("No es un archivo válido."));
                }
                if meta.len() > MAX_ICON_BYTES {
                    return Err(invalid("El ícono supera los 5 MiB."));
                }
            }
        }
        // Un icono de archivo se copia primero a un temporal: si la copia falla no se pierde el icono actual.
        let staged: Option<(PathBuf, PathBuf)> = match &icon {
            IconChoice::File(path) => {
                let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_else(|| "png".into());
                let dest = dir.join(format!("icon.{ext}"));
                let tmp = dir.join(format!("icon.{ext}.{}.tmp", std::process::id()));
                std::fs::copy(path, &tmp).map_err(|e| {
                    let _ = std::fs::remove_file(&tmp);
                    KpError::from_io("No se pudo guardar el ícono", &e)
                })?;
                Some((tmp, dest))
            }
            _ => None,
        };
        // El nuevo reemplaza al del mismo formato; luego se quitan los iconos de archivo de otros formatos.
        let keep: Option<PathBuf> = match &staged {
            Some((tmp, dest)) => {
                if let Err(e) = std::fs::rename(tmp, dest) {
                    let _ = std::fs::remove_file(tmp);
                    return Err(KpError::from_io("No se pudo guardar el ícono", &e));
                }
                dest.file_name().map(PathBuf::from)
            }
            None => None,
        };
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let file_name = entry.file_name();
                if keep.as_deref() == Some(Path::new(&file_name)) {
                    continue;
                }
                let name = file_name.to_string_lossy().to_ascii_lowercase();
                if let Some(ext) = name.strip_prefix("icon.") {
                    if ICON_EXTS.contains(&ext) {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
        }
        let (icon_value, color) = match icon {
            IconChoice::None => (None, None),
            IconChoice::Preset { fa, bg } => (Some(format!("fa:{fa}")), Some(bg)),
            IconChoice::File(_) => {
                let dest = staged.map(|(_, dest)| dest).unwrap_or_default();
                (Some(dest.to_string_lossy().into_owned()), None)
            }
        };
        self.instances.update(id, |i| {
            i.icon = icon_value;
            i.icon_color = color;
            Ok(())
        })
    }

    /// RAM mínima/máxima (`None` = sin valor propio), carpeta de Java y argumentos extra de la instancia.
    pub fn instance_set_launch_opts(
        &self,
        id: &str,
        memory_min_mb: Option<u32>,
        memory_max_mb: Option<u32>,
        java_home: &str,
        java_args: &str,
    ) -> KpResult<Instance> {
        let min = validate_memory(memory_min_mb)?;
        let max = validate_memory(memory_max_mb)?;
        if let (Some(a), Some(b)) = (min, max) {
            if a > b {
                return Err(invalid("La RAM mínima no puede ser mayor que la máxima."));
            }
        }
        let java_home = java_home.trim();
        // KL-05: mismo criterio que el Java global (k_java_set_path) y que el de una petición de
        // lanzamiento (requested_java) — no alcanza con que la carpeta tenga un java.exe que responda
        // -version: tiene que ser un binario ya aprobado (diálogo nativo) o gestionado/detectado por
        // Kindyr. Antes de este fix, cualquier carpeta pasaba (H1 del pentest de 2026-11-14).
        let java_home: String = if java_home.is_empty() {
            String::new()
        } else {
            let validated = self.java_validate(java_home, None)?;
            if !self.java_is_trusted(&validated.canonical)? {
                return Err(invalid(
                    "Ese Java no está aprobado. Usa «Buscar» para elegirlo y aprobarlo.",
                ));
            }
            validated.home.display().to_string()
        };
        // KL-06: lo que se guarda ya pasó por la lista de permitidos (el plan de lanzamiento la vuelve a aplicar).
        let tokens: Vec<String> = java_args.split_whitespace().map(str::to_string).collect();
        let (allowed, _rejected) = sanitize_custom_args(&tokens);
        // Tope de 500 caracteres cortando por argumento completo (nunca a mitad de uno).
        let mut args = String::new();
        for arg in crate::extra_jvm_args(&allowed.join(" ")) {
            let extra = arg.len() + usize::from(!args.is_empty());
            if args.len() + extra > MAX_STORED_JVM_ARGS_BYTES {
                break;
            }
            if !args.is_empty() {
                args.push(' ');
            }
            args.push_str(&arg);
        }
        self.instances.update(id, |i| {
            if let Some(m) = max {
                i.memory_mb = m;
            }
            if let Some(m) = min {
                if m > i.memory_mb {
                    return Err(invalid("La RAM mínima no puede ser mayor que la máxima."));
                }
            }
            i.memory_min_mb = min;
            i.java_home = (!java_home.is_empty()).then(|| java_home.to_string());
            i.java_args = (!args.is_empty()).then_some(args);
            Ok(())
        })
    }

    /// GPU propia de la instancia: "" = usar la de Ajustes; si no, `auto`, `high` o `low`.
    pub fn instance_set_gpu(&self, id: &str, preference: &str) -> KpResult<Instance> {
        let preference = preference.trim();
        if !preference.is_empty() && crate::gpu::GpuPreference::parse(preference).is_none() {
            return Err(invalid("Opción de GPU no válida."));
        }
        self.instances.update(id, |i| {
            i.gpu_preference = (!preference.is_empty()).then(|| preference.to_string());
            Ok(())
        })
    }

    /// Cambia la versión de Minecraft y/o el loader de una instancia, instalando lo necesario.
    /// Instala la versión y el loader sin registrar ninguna instancia auxiliar (antes se creaba una "cambio-version"
    /// visible en la lista y con descarga inútil de Fabric API/QSL) y solo al final actualiza la instancia real.
    /// El llamador debe comprobar antes que la instancia no tenga una partida abierta.
    pub async fn instance_change_version(
        &self,
        id: &str,
        mc_version: &str,
        loader: LoaderChoice,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Instance> {
        self.instances.get(id)?;
        let (kind, loader_version, version_id) = self.install_loader_version(mc_version, &loader, sink, cancel).await?;
        self.instances.update(id, |i| {
            i.mc_version = mc_version.to_string();
            i.loader = kind;
            i.loader_version = loader_version.clone();
            i.version_id = version_id.clone();
            if kind == Loader::Vanilla {
                i.kind = Some("vanilla".into());
            } else if i.kind.as_deref() != Some("modpack") {
                i.kind = Some("loader".into());
            }
            Ok(())
        })
    }

    /// Desvincula la instancia de su modpack (conserva archivos y mods).
    pub fn instance_unlink_modpack(&self, id: &str) -> KpResult<Instance> {
        self.instances.update(id, |i| {
            i.modpack_source = None;
            i.modpack_project_id = None;
            i.modpack_slug = None;
            i.modpack_version_id = None;
            if i.kind.as_deref() == Some("modpack") {
                i.kind = Some(if i.loader == Loader::Vanilla { "vanilla" } else { "loader" }.into());
            }
            Ok(())
        })
    }
}

// ====================================================================== detalles de instancia

/// Milisegundos Unix a ISO 8601 UTC (como `toISOString()` de JavaScript).
fn iso_ms(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3600, rem % 3600 / 60, rem % 60, ms % 1000)
}

fn mtime_iso(meta: &std::fs::Metadata) -> String {
    let ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    iso_ms(ms)
}

/// Entradas de una carpeta con la forma de `listFiles` de Kindyr: `{name, type, size, updatedAt}`.
fn list_entries(dir: &Path, want_dir: bool, accept: impl Fn(&str) -> bool, prefix: &str) -> Vec<Value> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, Value)> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = std::fs::metadata(entry.path()) else {
            continue;
        };
        if meta.is_dir() != want_dir || !accept(&name) {
            continue;
        }
        out.push((
            name.to_lowercase(),
            json!({
                "name": format!("{prefix}{name}"),
                "type": if want_dir { "folder" } else { "file" },
                "size": meta.len(),
                "updatedAt": mtime_iso(&meta),
            }),
        ));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|(_, v)| v).collect()
}

fn ends_with_ci(name: &str, suffix: &str) -> bool {
    name.len() >= suffix.len() && name.is_char_boundary(name.len() - suffix.len()) && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

impl Core {
    /// Datos de la vista de detalle (misma forma que `get-instance-details` de Kindyr, sin la clave
    /// `instance`, que añade el llamador): `counts`, `mods`, `content`, `worlds` y `logs`.
    pub fn instance_details(&self, id: &str) -> KpResult<Value> {
        let instance = self.instances.get(id)?;
        let game = self.instances.game_dir(id)?;
        // En un juego externo adoptado (p. ej. un `.minecraft` existente) no se crean carpetas que no son suyas.
        if instance.external_game_dir.is_none() {
            for sub in ["mods", "resourcepacks", "shaderpacks", "datapacks", "saves", "logs"] {
                let _ = std::fs::create_dir_all(game.join(sub));
            }
        }
        let launcher_logs = self.instances.instance_path(id)?.join("launcher-logs");
        let _ = std::fs::create_dir_all(&launcher_logs);

        let mods = list_entries(&game.join("mods"), false, |n| ends_with_ci(n, ".jar") || ends_with_ci(n, ".jar.disabled"), "");
        let worlds = list_entries(&game.join("saves"), true, |_| true, "");
        let mut logs = list_entries(&game.join("logs"), false, |n| ends_with_ci(n, ".log") || ends_with_ci(n, ".log.gz"), "");
        logs.extend(list_entries(&launcher_logs, false, |n| ends_with_ci(n, ".log"), "launcher-logs/"));
        let content: Vec<Value> = self
            .content_list(id)
            .unwrap_or_default()
            .into_iter()
            .map(|mut item| {
                // Kindyr entrega la fecha como texto ISO.
                if let Some(ms) = item["updatedAt"].as_u64() {
                    item["updatedAt"] = Value::String(iso_ms(ms));
                }
                item
            })
            .collect();
        Ok(json!({
            "counts": { "mods": mods.len(), "content": content.len(), "worlds": worlds.len(), "logs": logs.len() },
            "mods": mods,
            "content": content,
            "worlds": worlds,
            "logs": logs,
        }))
    }
}

// ====================================================================== versiones creables

const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
const QUILT_META: &str = "https://meta.quiltmc.org/v3";

impl Core {
    /// Versiones de Minecraft que admite un loader, con la versión de loader más reciente para cada una
    /// (`minecraft -> loaderVersion`). Vanilla no se filtra: usa `None`. Loader desconocido: mapa vacío.
    pub async fn supported_minecraft_versions(&self, loader: &str) -> KpResult<Option<HashMap<String, String>>> {
        let mut map: HashMap<String, String> = HashMap::new();
        match loader {
            "vanilla" => return Ok(None),
            "fabric" | "quilt" => {
                let base = if loader == "fabric" { FABRIC_META } else { QUILT_META };
                let meta = self.paths.meta_dir();
                let games: Value = self.dl.fetch_json(&format!("{base}/versions/game"), Some(&meta.join(format!("{loader}-game.json")))).await?;
                let loaders: Value = self.dl.fetch_json(&format!("{base}/versions/loader"), Some(&meta.join(format!("{loader}-loader-list.json")))).await?;
                let entries: Vec<&Value> = loaders.as_array().map(|a| a.iter().collect()).unwrap_or_default();
                let node = |v: &Value| -> (String, bool) {
                    let n = if v["loader"].is_object() { &v["loader"] } else { v };
                    (n["version"].as_str().unwrap_or("").trim().to_string(), n["stable"].as_bool() == Some(true))
                };
                // Las fuentes listan de la más nueva a la más antigua: la primera estable es la más reciente.
                let latest = entries
                    .iter()
                    .map(|v| node(v))
                    .find(|(v, stable)| *stable && !v.is_empty())
                    .or_else(|| entries.iter().map(|v| node(v)).find(|(v, _)| !v.is_empty()))
                    .map(|(v, _)| v)
                    .unwrap_or_default();
                for game in games.as_array().into_iter().flatten() {
                    if let Some(v) = game["version"].as_str().or_else(|| game["id"].as_str()) {
                        map.insert(v.trim().to_string(), latest.clone());
                    }
                }
            }
            "forge" | "neoforge" => {
                let kind = if loader == "forge" { ForgeKind::Forge } else { ForgeKind::NeoForge };
                for v in self.maven_all_versions(kind).await? {
                    // La lista va de la más antigua a la más nueva: la última de cada versión gana.
                    if kind == ForgeKind::Forge {
                        if let Some((mc, rest)) = v.split_once('-') {
                            if !mc.is_empty() && !rest.is_empty() {
                                map.insert(mc.to_string(), rest.to_string());
                            }
                        }
                    } else if let Some(mc) = kp_forge::neoforge_minecraft_version(&v) {
                        map.insert(mc, v);
                    }
                }
            }
            _ => {}
        }
        Ok(Some(map))
    }

    /// Todas las versiones del maven-metadata de Forge/NeoForge (con la caché de `kp-forge` como respaldo sin red).
    async fn maven_all_versions(&self, kind: ForgeKind) -> KpResult<Vec<String>> {
        let (artifact, base) = match kind {
            ForgeKind::Forge => ("forge", kp_forge::FORGE_MAVEN_BASE),
            ForgeKind::NeoForge => ("neoforge", kp_forge::NEOFORGE_MAVEN_BASE),
        };
        let meta = self.paths.meta_dir();
        let cache = meta.join(format!("{artifact}-maven-metadata.xml"));
        // Temporal único por llamada: dos peticiones simultáneas del mismo loader no se pisan.
        static VLIST_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = VLIST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = meta.join(format!("{artifact}-maven-metadata.xml.{}-{n}.vlist", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let item = DownloadItem { url: format!("{base}/maven-metadata.xml"), dest: tmp.clone(), checksum: None, size: None };
        let fetched = self.dl.fetch_one(&item, "loader-meta", &NullSink, &CancelToken::new()).await;
        let xml = match fetched {
            Ok(()) => std::fs::read_to_string(&tmp).map_err(|e| KpError::from_io("No se pudo leer los metadatos del loader", &e)),
            Err(e) => std::fs::read_to_string(&cache).map_err(|_| e),
        };
        let _ = std::fs::remove_file(&tmp);
        kp_forge::parse_maven_versions(&xml?)
    }
}

// ====================================================================== reparar

impl Core {
    /// Verificación completa por hash de lo que necesita la instancia: JSON de versión (si Mojang
    /// publica su sha1), client.jar, librerías y assets se vuelven a comprobar y se descargan de nuevo si
    /// no coinciden; los natives se extraen otra vez. No toca mundos ni contenido.
    pub async fn instance_repair(&self, id: &str, sink: &dyn EventSink, cancel: &CancelToken) -> KpResult<Instance> {
        let instance = self.instances.get(id)?;
        // Un JSON de versión de Mojang corrupto se borra para que se descargue de nuevo.
        if let Ok(manifest) = self.list_versions().await {
            let mut ids = vec![instance.mc_version.clone(), instance.version_id.clone()];
            ids.dedup();
            for version in ids {
                if let Some(entry) = manifest.iter().find(|v| v.id == version && !v.sha1.is_empty()) {
                    let path = self.paths.version_json(&version);
                    if path.is_file() && !kp_download::file_matches(&path, Some(&Checksum::Sha1(entry.sha1.to_ascii_lowercase())), None).await {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }
        cancel.check()?;
        kp_minecraft::install_version(&self.dl, &self.paths, &instance.version_id, sink, cancel).await?;
        cancel.check()?;
        if let Ok(resolved) = kp_minecraft::resolve_version(&self.paths, &instance.version_id) {
            let _ = std::fs::remove_dir_all(self.paths.natives_dir(&resolved.id));
        }
        self.prepare(id, sink, cancel).await?;
        self.instances.get(id)
    }
}

// ====================================================================== argumentos de lanzamiento

// Lista de permitidos portada de `main/launch/args.js` de Kindyr (KL-06): solo pasa lo que ajusta
// rendimiento y la ventana del juego, y ningún valor puede contener rutas.
const MAX_CUSTOM_ARGS: usize = 32;
/// Opciones `-XX` booleanas: se escriben `-XX:+Nombre` o `-XX:-Nombre` (sin valor).
const ALLOWED_XX_BOOL_FLAGS: &[&str] = &[
    "UseG1GC", "UseZGC", "ZGenerational", "UseShenandoahGC", "UseParallelGC", "UseSerialGC",
    "UnlockExperimentalVMOptions", "ParallelRefProcEnabled", "DisableExplicitGC", "AlwaysPreTouch",
    "G1UseAdaptiveIHOP", "PerfDisableSharedMem", "UseStringDeduplication", "UseNUMA", "UseLargePages",
    "UseTransparentHugePages", "UseCompressedOops", "OptimizeStringConcat", "UseCodeCacheFlushing",
    "UseAdaptiveSizePolicy", "UseCriticalJavaThreadPriority", "UseVectorCmov",
];
/// Opciones `-XX` con valor: se escriben `-XX:Nombre=valor` (valor no vacío, sin signo).
const ALLOWED_XX_VALUE_FLAGS: &[&str] = &[
    "MaxGCPauseMillis", "G1NewSizePercent", "G1MaxNewSizePercent", "G1HeapRegionSize", "G1ReservePercent",
    "G1HeapWastePercent", "G1MixedGCCountTarget", "InitiatingHeapOccupancyPercent",
    "G1MixedGCLiveThresholdPercent", "G1RSetUpdatingPauseTimePercent", "SurvivorRatio",
    "MaxTenuringThreshold", "ConcGCThreads", "ParallelGCThreads", "ReservedCodeCacheSize",
    "MetaspaceSize", "MaxMetaspaceSize", "MaxDirectMemorySize", "SoftMaxHeapSize", "MaxInlineLevel",
    "ThreadPriorityPolicy", "AllocatePrefetchStyle",
];
const ALLOWED_SYSTEM_PROPERTIES: &[&str] = &[
    "file.encoding", "stdout.encoding", "stderr.encoding", "sun.stdout.encoding", "sun.stderr.encoding",
    "java.net.preferIPv4Stack", "java.net.preferIPv6Addresses", "log4j2.formatMsgNoLookups",
    "user.language", "user.country", "user.region",
    "fml.ignoreInvalidMinecraftCertificates", "fml.ignorePatchDiscrepancies", "fml.earlyprogresswindow",
    "fabric.debug.disableClassPathIsolation",
];
const GAME_FLAGS: &[&str] = &["--fullscreen", "--demo"];

/// `/^[A-Za-z0-9._+-]{0,64}$/`
fn safe_value(v: &str) -> bool {
    v.len() <= 64 && v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
}

/// `/^\d{1,6}[kKmMgG]?$/`
fn size_value(v: &str) -> bool {
    let digits = match v.as_bytes().last() {
        Some(b'k' | b'K' | b'm' | b'M' | b'g' | b'G') => &v[..v.len() - 1],
        _ => v,
    };
    !digits.is_empty() && digits.len() <= 6 && digits.bytes().all(|b| b.is_ascii_digit())
}

fn digits_between(v: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit())
}

/// `/^[A-Za-z0-9.-]{1,253}$/`
fn host_value(v: &str) -> bool {
    (1..=253).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

fn is_allowed_jvm_arg(arg: &str) -> bool {
    if let Some(rest) = arg.strip_prefix("-XX:") {
        let (sign, rest) = match rest.as_bytes().first() {
            Some(b'+' | b'-') => (true, &rest[1..]),
            _ => (false, rest),
        };
        let name_len = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
        if name_len == 0 {
            return false;
        }
        let (name, tail) = rest.split_at(name_len);
        let value = if tail.is_empty() {
            None
        } else if let Some(v) = tail.strip_prefix('=') {
            Some(v)
        } else {
            return false;
        };
        // La JVM rechaza `-XX:Nombre` sin signo ni valor, `-XX:+Nombre=valor` y `-XX:Nombre=` vacío: cada opción
        // admite solo su forma (booleana con signo, o con valor no vacío).
        return match value {
            None => sign && ALLOWED_XX_BOOL_FLAGS.contains(&name),
            Some(v) => !sign && !v.is_empty() && ALLOWED_XX_VALUE_FLAGS.contains(&name) && safe_value(v),
        };
    }
    if let Some(rest) = arg.strip_prefix("-D") {
        let Some((key, value)) = rest.split_once('=') else {
            return false;
        };
        let key_ok = !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        return key_ok && ALLOWED_SYSTEM_PROPERTIES.contains(&key) && safe_value(value);
    }
    // -Xss / -Xmn: pila y generación joven. -Xmx/-Xms los gestionan los ajustes de RAM.
    if let Some(rest) = arg.strip_prefix("-Xss").or_else(|| arg.strip_prefix("-Xmn")) {
        return !rest.is_empty() && size_value(rest);
    }
    false
}

fn game_option_value_ok(option: &str, value: &str) -> Option<bool> {
    Some(match option {
        "--width" | "--height" => digits_between(value, 2, 5),
        "--server" => host_value(value),
        "--port" => digits_between(value, 1, 5),
        "--quickPlayMultiplayer" => match value.split_once(':') {
            Some((host, port)) => host_value(host) && digits_between(port, 1, 5),
            None => host_value(value),
        },
        "--quickPlaySingleplayer" => {
            // Es el nombre de la carpeta de un mundo: sin separadores de ruta ni `..` (SEC-04).
            let n = value.chars().count();
            (1..=64).contains(&n)
                && !value.contains("..")
                && value.chars().all(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && (c as u32) >= 0x20)
        }
        "--quickPlayRealms" => digits_between(value, 1, 12),
        _ => return None,
    })
}

/// `sanitizeCustomArgs`: devuelve (permitidos, descartados).
fn sanitize_custom_args(raw: &[String]) -> (Vec<String>, Vec<String>) {
    let list: Vec<&str> = raw.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let mut filtered: Vec<String> = Vec::new();
    let mut rejected: Vec<String> = Vec::new();
    let mut i = 0;
    while i < list.len() {
        let arg = list[i];
        i += 1;
        if filtered.len() >= MAX_CUSTOM_ARGS {
            rejected.push(arg.to_string());
            continue;
        }
        if arg.chars().count() > 256 || arg.contains(['\0', '\n', '\r']) {
            rejected.push(arg.to_string());
            continue;
        }
        if arg.starts_with("-X") || arg.starts_with("-D") {
            if is_allowed_jvm_arg(arg) {
                filtered.push(arg.to_string());
            } else {
                rejected.push(arg.to_string());
            }
            continue;
        }
        if GAME_FLAGS.contains(&arg) {
            filtered.push(arg.to_string());
            continue;
        }
        if i < list.len() && game_option_value_ok(arg, list[i]) == Some(true) {
            filtered.push(arg.to_string());
            filtered.push(list[i].to_string());
            i += 1;
            continue;
        }
        rejected.push(arg.to_string());
    }
    (filtered, rejected)
}

/// `parseMemory`: `2G`, `4096M`, `4GB`, `1.5G`… entre 512 MB y 32 GB.
/// Resolución y pantalla completa de los ajustes globales (`gameWidth`/`gameHeight`/`gameFullscreen`).
/// La instancia (sus argumentos `--width`/`--height`) tiene prioridad; `--fullscreen` no se duplica.
fn aplicar_ajustes_de_juego(global: &Value, width: Option<u32>, height: Option<u32>, game_args: &mut Vec<String>) -> (Option<u32>, Option<u32>) {
    let (mut width, mut height) = (width, height);
    if width.is_none() && height.is_none() {
        if let Some((w, h)) = crate::ext_settings::configured_game_size(global) {
            width = Some(w);
            height = Some(h);
        }
    }
    if global["gameFullscreen"].as_bool().unwrap_or(false) && !game_args.iter().any(|a| a == "--fullscreen") {
        game_args.push("--fullscreen".to_string());
    }
    (width, height)
}

fn parse_memory(value: &str) -> KpResult<u32> {
    let raw: String = value.split_whitespace().collect::<String>().to_ascii_uppercase();
    let split = raw.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(raw.len());
    let (num, unit) = raw.split_at(split);
    let num_ok = !num.is_empty()
        && num.matches('.').count() <= 1
        && !num.starts_with('.')
        && !num.ends_with('.')
        && num.bytes().next().is_some_and(|b| b.is_ascii_digit());
    if !num_ok || !["", "G", "M", "GB", "MB"].contains(&unit) {
        return Err(invalid("La RAM debe tener formato como 2G, 4096M o 4G."));
    }
    let amount: f64 = num.parse().map_err(|_| invalid("La RAM debe tener formato como 2G, 4096M o 4G."))?;
    let mb = if unit.starts_with('G') { (amount * 1024.0).round() } else { amount.round() };
    if !mb.is_finite() || !(512.0..=32768.0).contains(&mb) {
        return Err(invalid("La RAM debe estar entre 512M y 32G."));
    }
    Ok(mb as u32)
}

/// Lo que llega en la petición de lanzar (todos los campos son opcionales: vacío = usar los de la instancia).
#[derive(Debug, Clone, Default)]
pub struct LaunchRequest {
    pub min_ram: String,
    pub max_ram: String,
    pub java_home: String,
    pub custom_args: String,
}

/// Petición ya validada, lista para construir la línea de comandos.
#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub min_mb: u32,
    pub max_mb: u32,
    /// Java pedido expresamente; `None` = el de la instancia o el automático.
    pub java: Option<JavaRuntime>,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Argumentos descartados por no estar permitidos (para el registro).
    pub rejected: Vec<String>,
    /// GPU con la que abrir el juego: la de la instancia o la general.
    pub gpu: crate::gpu::GpuPreference,
}

/// Versión resuelta para la arquitectura del Java elegido (`JavaRuntime.arch`, normalizada). Si no se conoce o
/// coincide con la del launcher, es la resolución que ya hay. Si faltan archivos de esa arquitectura (los
/// natives de otra arquitectura no los descarga la instalación), error claro en vez de un lanzamiento roto.
fn resolved_for_java_in(paths: &kp_minecraft::GamePaths, version_id: &str, resolved: ResolvedVersion, java: &JavaRuntime) -> KpResult<ResolvedVersion> {
    let Some(arch) = java.arch.as_deref().map(kp_java::normalize_arch) else {
        return Ok(resolved);
    };
    if arch == kp_java::host_arch() {
        return Ok(resolved);
    }
    let target = kp_minecraft::resolve_version_for_arch(paths, version_id, &arch)?;
    let missing = kp_minecraft::missing_files(paths, &target);
    if let Some(first) = missing.first() {
        return Err(KpError::new(
            ErrorCode::InstanceInvalid,
            format!("Faltan archivos de la versión para la arquitectura {arch} del Java elegido. Repara la instancia o elige otro Java."),
        )
        .with_detail(format!("{} archivos faltan; el primero: {}", missing.len(), first.display())));
    }
    Ok(target)
}

/// Qué se considera de confianza para ejecutar un Java sin preguntar: el runtime gestionado y los binarios
/// aprobados que siguen existiendo (mismo criterio que `Core::java_is_trusted`, pero con datos propios).
pub(crate) struct TrustCtx {
    managed: PathBuf,
    approved: Vec<String>,
}

impl TrustCtx {
    fn is_trusted(&self, canonical: &str) -> bool {
        if let Ok(dir) = std::fs::canonicalize(&self.managed) {
            if Path::new(canonical).starts_with(&dir) {
                return true;
            }
        }
        self.approved.iter().any(|a| a == canonical) && Path::new(canonical).is_file()
    }
}

/// Ejecutable de un JAVA_HOME (el mismo que elige `kp_java::inspect_home`): `bin/javaw.exe` en Windows si
/// existe, si no `bin/java(.exe)`.
fn java_executable_of(home: &Path) -> Option<PathBuf> {
    let bin = home.join("bin");
    #[cfg(windows)]
    {
        let javaw = bin.join("javaw.exe");
        if javaw.is_file() {
            return Some(javaw);
        }
    }
    let console = bin.join(if cfg!(windows) { "java.exe" } else { "java" });
    console.is_file().then_some(console)
}

/// Inspecciona un JAVA_HOME solo si su ejecutable es de confianza. La comprobación va ANTES de inspeccionar:
/// `inspect_home` lee el archivo `release` y, si no trae versión, ejecuta `java -version`; con una ruta no
/// confiable no se ejecuta nada (S6-09 / SEC-02).
pub(crate) fn inspect_trusted_home(home: &Path, ctx: &TrustCtx) -> Option<JavaRuntime> {
    let exe = java_executable_of(home)?;
    let canonical = crate::ext_accounts::canonical_string(&exe).ok()?;
    if !ctx.is_trusted(&canonical) {
        return None;
    }
    kp_java::inspect_home(home, kp_java::JavaSource::System)
}

/// Java elegido en una instancia (`java_home`: carpeta JAVA_HOME o ejecutable dentro de `bin/`), solo si es de
/// confianza. Versión sin `&Core`, para usarla desde un hilo bloqueante.
pub(crate) fn instance_java_in(raw: Option<&str>, ctx: &TrustCtx) -> Option<JavaRuntime> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let path = Path::new(raw);
    let home = if path.is_file() { path.parent()?.parent()?.to_path_buf() } else { path.to_path_buf() };
    inspect_trusted_home(&home, ctx)
}

impl Core {
    /// Datos para decidir la confianza de un binario de Java sin necesitar `&Core` (se pueden mover a un hilo
    /// bloqueante): carpeta gestionada y lista de aprobados de `settings.json`.
    pub(crate) fn trust_ctx(&self) -> TrustCtx {
        let managed = self.managed_java.clone().unwrap_or_else(|| self.root.join("runtime"));
        TrustCtx { managed, approved: self.java_approved().unwrap_or_default() }
    }

    /// Java global de `settings.json` para ese major (`javaInstalls`), si la instancia no tiene el suyo.
    fn global_java(&self, major: u32) -> Option<JavaRuntime> {
        let home = self.java_home_saved(major).ok()?;
        let home = home.trim();
        if home.is_empty() {
            return None;
        }
        // Hoy el único escritor de `javaInstalls` (k_java_set_path) ya exige aprobación antes de
        // guardar, pero esta función no debe confiar ciegamente en lo que haya en settings.json
        // (defensa en profundidad: mismo criterio que instance_java/requested_java). La confianza se
        // comprueba antes de ejecutar nada del binario.
        inspect_trusted_home(Path::new(home), &self.trust_ctx())
    }

    /// Java pedido en la petición de lanzar: solo si es un binario aprobado (KL-05), gestionado o detectado.
    fn requested_java(&self, raw: &str) -> KpResult<JavaRuntime> {
        let refused = || invalid("La ruta de Java no está autorizada. Elígela de nuevo con Examinar en los ajustes de la instancia (vacío = automático).");
        let checked = self.java_validate(raw, None).map_err(|_| refused())?;
        let detected = self.detect_java().iter().any(|r| {
            std::fs::canonicalize(&r.executable).map(|c| c.to_string_lossy().into_owned()).is_ok_and(|s| {
                s.strip_prefix(r"\\?\").unwrap_or(&s) == checked.canonical
            })
        });
        // La decisión de confianza va antes de inspeccionar (que puede ejecutar `java -version` si falta `release`).
        if !(detected || self.java_is_trusted(&checked.canonical)?) {
            return Err(refused());
        }
        kp_java::inspect_home(&checked.home, kp_java::JavaSource::System).ok_or_else(refused)
    }

    /// Valida RAM, Java y argumentos de la petición con las reglas de Kindyr y los combina con los de la instancia.
    /// Sin valor propio en la instancia, usa los globales de `settings.json` (`minRamMb`, `javaArgs`, Java por major).
    pub fn plan_launch(&self, instance_id: &str, req: &LaunchRequest) -> KpResult<LaunchPlan> {
        let instance = self.instances.get(instance_id)?;
        let global = self.settings_get()?;
        let global_min = global["minRamMb"].as_u64().and_then(|v| u32::try_from(v).ok()).filter(|v| (MIN_MEMORY_MB..=MAX_MEMORY_MB).contains(v));
        let max_mb = if req.max_ram.trim().is_empty() { instance.memory_mb } else { parse_memory(&req.max_ram)? };
        let min_mb = if req.min_ram.trim().is_empty() {
            instance.memory_min_mb.or(global_min).unwrap_or(512).min(max_mb)
        } else {
            parse_memory(&req.min_ram)?
        };
        if min_mb > max_mb {
            return Err(invalid("La RAM minima no puede ser mayor que la maxima."));
        }
        let instance_has_java = instance.java_home.as_deref().is_some_and(|h| !h.trim().is_empty());
        let java = if !req.java_home.trim().is_empty() {
            Some(self.requested_java(req.java_home.trim())?)
        } else if instance_has_java {
            None
        } else {
            let required = kp_minecraft::resolve_version(&self.paths, &instance.version_id).ok().and_then(|r| r.java_major).unwrap_or(8);
            self.global_java(required)
        };

        // Primero los de la instancia (o los globales si no tiene) y luego los de la petición; cada lista pasa por la lista de permitidos.
        let inst_args: String = match instance.java_args.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(own) => own.to_string(),
            None => global["javaArgs"].as_str().unwrap_or("").to_string(),
        };
        let mut rejected = Vec::new();
        let mut accepted: Vec<String> = Vec::new();
        for text in [inst_args.as_str(), req.custom_args.as_str()] {
            let tokens: Vec<String> = text.split_whitespace().map(str::to_string).collect();
            let (ok, rej) = sanitize_custom_args(&tokens);
            accepted.extend(ok);
            rejected.extend(rej);
        }
        // Los de una sola raya (-X/-D) van a la JVM (sin repetir); el resto, al juego (la última opción gana).
        let mut jvm_args: Vec<String> = Vec::new();
        let mut options: Vec<(String, Option<String>)> = Vec::new();
        let mut at = 0;
        while at < accepted.len() {
            let arg = accepted[at].clone();
            at += 1;
            if arg.starts_with("-X") || arg.starts_with("-D") {
                if !jvm_args.contains(&arg) {
                    jvm_args.push(arg);
                }
                continue;
            }
            let value = if GAME_FLAGS.contains(&arg.as_str()) {
                None
            } else {
                let v = accepted.get(at).cloned();
                at += 1;
                v
            };
            match options.iter_mut().find(|(k, _)| *k == arg) {
                Some(slot) => slot.1 = value,
                None => options.push((arg, value)),
            }
        }
        let (mut width, mut height) = (None, None);
        let mut game_args: Vec<String> = Vec::new();
        for (key, value) in options {
            match (key.as_str(), value) {
                ("--width", Some(v)) => width = v.parse::<u32>().ok(),
                ("--height", Some(v)) => height = v.parse::<u32>().ok(),
                (_, value) => {
                    game_args.push(key);
                    game_args.extend(value);
                }
            }
        }
        (width, height) = aplicar_ajustes_de_juego(&global, width, height, &mut game_args);
        let gpu = crate::gpu::GpuPreference::effective(instance.gpu_preference.as_deref(), global["gpuPreference"].as_str());
        Ok(LaunchPlan { min_mb, max_mb, java, jvm_args, game_args, width, height, rejected, gpu })
    }

    /// Como `launch_as`, pero con RAM, Java y argumentos de un `LaunchPlan`; avisa del PID al crear el proceso.
    #[allow(clippy::too_many_arguments)]
    pub async fn launch_planned(
        &self,
        instance_id: &str,
        username: &str,
        auth: Option<&OnlineAuth>,
        plan: &LaunchPlan,
        sink: &dyn EventSink,
        cancel: &CancelToken,
        stop_when: Option<&str>,
        grace: Duration,
        on_spawn: Option<&(dyn Fn(u32) + Send + Sync)>,
    ) -> KpResult<GameExit> {
        let instance = self.instances.get(instance_id)?;
        let resolved = self.prepare(instance_id, sink, cancel).await?;
        let required = resolved.java_major.unwrap_or(8);
        // Detectar y ejecutar Java es síncrono y pesado: va a un hilo bloqueante, no al del runtime.
        let chosen = match plan.java.clone() {
            Some(runtime) => Some(runtime),
            None => {
                let (raw, ctx) = (instance.java_home.clone(), self.trust_ctx());
                crate::run_blocking(move || instance_java_in(raw.as_deref(), &ctx)).await?
            }
        };
        let java = match chosen {
            Some(runtime) => {
                if runtime.major < required {
                    crate::log(sink, format!("Aviso: el Java elegido es el {} y Minecraft pide el {required}.", runtime.major));
                }
                runtime
            }
            None => {
                if instance.java_home.as_deref().is_some_and(|h| !h.trim().is_empty()) {
                    crate::log(sink, "El Java elegido para la instancia no es válido; se usa el automático.");
                }
                self.ensure_java(&resolved, sink, cancel).await?
            }
        };
        crate::log(sink, format!("Java {} ({}) en {}", java.major, java.version, java.executable.display()));
        let game_dir = self.instances.game_dir(instance_id)?;
        std::fs::create_dir_all(&game_dir).map_err(|e| KpError::from_io("No se pudo crear la carpeta del juego", &e))?;
        let (width, height) = match (plan.width, plan.height) {
            (None, None) => (None, None),
            (w, h) => (Some(w.unwrap_or(854)), Some(h.unwrap_or(480))),
        };
        let options = LaunchOptions {
            java: java.executable.clone(),
            game_dir: game_dir.clone(),
            username: username.to_string(),
            min_memory_mb: plan.min_mb.min(plan.max_mb),
            max_memory_mb: plan.max_mb,
            width,
            height,
        };
        // Natives de la arquitectura del Java que se va a usar, no de la del launcher (STB-12): un Java de 32 bits en
        // un SO de 64 bits necesita los natives x86 de la versión. Resolver, enlazar assets antiguos, extraer natives
        // y construir la línea de comandos es E/S síncrona: se hace en un hilo bloqueante (K-21).
        let (paths, version_id, runtime, opts, online) = (self.paths.clone(), instance.version_id.clone(), java.clone(), options.clone(), auth.cloned());
        let mut command = crate::run_blocking(move || {
            let resolved = resolved_for_java_in(&paths, &version_id, resolved, &runtime)?;
            kp_minecraft::build_command_with_auth(&paths, &resolved, &opts, online.as_ref())
        })
        .await??;
        // Argumentos de JVM extra: justo tras -Xms/-Xmx y antes de los de la versión.
        if !plan.jvm_args.is_empty() {
            let at = 2.min(command.args.len());
            command.args.splice(at..at, plan.jvm_args.iter().cloned());
        }
        command.args.extend(plan.game_args.iter().cloned());
        // GPU: en Windows es una preferencia por ejecutable; en Linux, entorno del proceso. Si falla, se juega igual.
        command.env = crate::gpu::child_env(plan.gpu);
        let (root, exe, gpu) = (self.root.clone(), java.executable.clone(), plan.gpu);
        if let Err(e) = crate::run_blocking(move || crate::gpu::apply_to_executable(&root, &exe, gpu)).await? {
            crate::log(sink, format!("Aviso: {} Minecraft usará la GPU que decida el sistema.", e.message));
        }
        sink.emit(kp_types::Event::StageStarted { stage: "launch".into() });
        let exit = kp_minecraft::launch_notify(&command, sink, cancel, stop_when, grace, on_spawn).await?;
        sink.emit(kp_types::Event::StageFinished { stage: "launch".into() });
        if !exit.killed && exit.code.unwrap_or(-1) != 0 {
            let code = exit.code.map_or_else(|| "desconocido".to_string(), |c| c.to_string());
            return Err(KpError::new(ErrorCode::GameCrashed, format!("Minecraft terminó con código {code}."))
                .with_detail(format!("Revisa {}", options.game_dir.join("logs").join("latest.log").display())));
        }
        Ok(exit)
    }
}

// ====================================================================== procesos huérfanos

// Como `main/orphan.js`: al lanzar se guarda `orphan-minecraft.json` (pid, carpeta de juego, hora de
// inicio). Tras reiniciar el launcher, solo se ofrece matar la JVM si el SO confirma que el pid sigue
// siendo esa JVM (la carpeta del juego aparece en su línea de comandos y su hora de inicio encaja).
// Si algo no se puede comprobar, no se mata nada.
const START_WINDOW_BEFORE_MS: u64 = 120_000;
const START_WINDOW_AFTER_MS: u64 = 10_000;
const PROCESS_QUERY_TIMEOUT: Duration = Duration::from_secs(10);
/// Una entrada viva que no se puede validar (sin información del SO o registro antiguo) se descarta tras este
/// número de consultas o pasadas 24 h desde que se registró: no debe bloquear el lanzamiento para siempre.
const UNVERIFIED_MAX_CHECKS: u64 = 3;
const UNVERIFIED_MAX_AGE_MS: u64 = 24 * 60 * 60 * 1000;

/// Proceso de juego huérfano ya comprobado.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanStatus {
    pub instance_id: String,
    pub pid: u32,
    pub validated: bool,
    pub reason: String,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Ruta absoluta de una herramienta de `%SystemRoot%\\System32` (no se resuelve por el PATH).
#[cfg(windows)]
pub(crate) fn system32(rel: &str) -> String {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join(rel).to_string_lossy().into_owned()
}

/// Ejecuta un programa sin ventana y devuelve su salida; `None` si no se pudo ejecutar, falló o tardó demasiado.
pub(crate) fn run_hidden(program: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    // Dentro de un AppImage, `ps` no hereda las variables del AppRun (no-op en el resto de casos).
    kp_types::child_env::sanitize_command(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        text
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = reader.join().ok()?;
                return status.success().then_some(out);
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => return None,
        }
    }
}

/// Línea de comandos y hora de inicio (ms Unix) de un proceso. `None` = no se pudo consultar;
/// `Some(None)` = el proceso no existe.
#[allow(clippy::option_option)]
fn process_info(pid: u32) -> Option<Option<(String, u64)>> {
    #[cfg(windows)]
    {
        let script = format!(
            "$p = Get-CimInstance Win32_Process -Filter \"ProcessId={pid}\"; if ($p) {{ @{{ cmd = $p.CommandLine; start = ([DateTimeOffset]$p.CreationDate).ToUnixTimeMilliseconds() }} | ConvertTo-Json -Compress }}"
        );
        let powershell = system32(r"WindowsPowerShell\v1.0\powershell.exe");
        let out = run_hidden(&powershell, &["-NoProfile", "-NonInteractive", "-Command", &script], PROCESS_QUERY_TIMEOUT)?;
        let out = out.trim();
        if out.is_empty() {
            return Some(None);
        }
        let parsed: Value = serde_json::from_str(out).ok()?;
        let start = parsed["start"].as_u64().or_else(|| parsed["start"].as_f64().map(|f| f as u64)).unwrap_or(0);
        Some(Some((parsed["cmd"].as_str().unwrap_or("").to_string(), start)))
    }
    #[cfg(not(windows))]
    {
        // En Linux se lee /proc (sin depender de `ps`); si /proc no está disponible, se cae a `ps`.
        #[cfg(target_os = "linux")]
        {
            if let Some(found) = process_info_proc(pid) {
                return Some(found);
            }
        }
        // `etimes` (segundos desde el inicio) existe en Linux; en otros sistemas no se puede validar.
        let out = run_hidden("ps", &["-ww", "-o", "etimes=", "-o", "command=", "-p", &pid.to_string()], PROCESS_QUERY_TIMEOUT)?;
        let out = out.trim();
        if out.is_empty() {
            return Some(None);
        }
        let (elapsed, command) = out.split_once(char::is_whitespace)?;
        let secs: u64 = elapsed.trim().parse().ok()?;
        Some(Some((command.trim().to_string(), now_ms().saturating_sub(secs * 1000))))
    }
}

/// Ticks de reloj desde el arranque en que empezó el proceso: campo 22 de `/proc/<pid>/stat`. El nombre
/// (`comm`, campo 2) va entre paréntesis y puede contener espacios y paréntesis: se busca el último `)`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_proc_stat_start_ticks(stat: &str) -> Option<u64> {
    let after = &stat[stat.rfind(')')? + 1..];
    // Tras el `)` empieza el campo 3 (estado): el 22 es el vigésimo elemento (índice 19).
    after.split_whitespace().nth(19)?.parse().ok()
}

/// `/proc/<pid>/cmdline` (argumentos separados por NUL) como una línea con espacios, igual que `ps command=`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn cmdline_to_string(raw: &[u8]) -> String {
    let parts: Vec<String> = raw.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect();
    parts.join(" ")
}

/// Hora de arranque del sistema (`btime` de /proc/stat, segundos Unix).
#[cfg(target_os = "linux")]
fn boot_time_secs() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    stat.lines().find_map(|l| l.strip_prefix("btime ")).and_then(|v| v.trim().parse().ok())
}

/// `process_info` con /proc. `None` = /proc no sirve (usar `ps`); `Some(None)` = el proceso no existe.
#[cfg(target_os = "linux")]
#[allow(clippy::option_option)]
fn process_info_proc(pid: u32) -> Option<Option<(String, u64)>> {
    let dir = PathBuf::from(format!("/proc/{pid}"));
    if !PathBuf::from("/proc/self").exists() {
        return None;
    }
    let Ok(stat) = std::fs::read_to_string(dir.join("stat")) else {
        // Sin `stat` pero con carpeta: no se puede leer (permisos); sin carpeta: no existe.
        return if dir.exists() { None } else { Some(None) };
    };
    let ticks = parse_proc_stat_start_ticks(&stat)?;
    // SAFETY: `sysconf` no tiene precondiciones.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if hz <= 0 {
        return None;
    }
    let start_ms = (boot_time_secs()? * 1000).saturating_add(ticks.saturating_mul(1000) / hz as u64);
    let cmd = cmdline_to_string(&std::fs::read(dir.join("cmdline")).ok()?);
    Some(Some((cmd, start_ms)))
}

/// Envía una señal (solo Unix). Rechaza pid 0 y 1 y los que no caben en `pid_t`: `kill(0, ..)` y negativos
/// señalan a grupos de procesos.
#[cfg(unix)]
fn send_signal(pid: u32, signal: i32) -> bool {
    if pid <= 1 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: `kill` solo recibe enteros; el pid se validó arriba.
    unsafe { libc::kill(pid as libc::pid_t, signal) == 0 }
}

/// Cierra el proceso `pid` (Windows: `taskkill /F` con ruta absoluta; otros: SIGTERM y, a los 5 s, SIGKILL
/// solo si el pid sigue siendo el mismo proceso: misma línea de comandos y hora de inicio).
fn kill_process(pid: u32) -> bool {
    #[cfg(windows)]
    {
        run_hidden(&system32("taskkill.exe"), &["/PID", &pid.to_string(), "/F"], Duration::from_secs(5)).is_some()
    }
    #[cfg(not(windows))]
    {
        // Identidad del proceso antes de señalarlo, para no matar a otro que reutilice el pid en esos 5 s.
        let before = process_info(pid).flatten();
        let ok = send_signal(pid, libc::SIGTERM);
        if ok {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(5));
                // Sin identidad previa no se puede asegurar que sea el mismo proceso: no se envía SIGKILL.
                let (Some((cmd0, start0)), Some(Some((cmd1, start1)))) = (before, process_info(pid)) else {
                    return;
                };
                // La hora de inicio de `ps` es aproximada (se calcula con segundos enteros): margen de 3 s.
                if cmd0 == cmd1 && start0.abs_diff(start1) <= 3000 {
                    let _ = send_signal(pid, libc::SIGKILL);
                }
            });
        }
        ok
    }
}

fn same_game_dir(command_line: &str, game_dir: &str) -> bool {
    if command_line.is_empty() || game_dir.is_empty() {
        return false;
    }
    let abs = std::path::absolute(game_dir).unwrap_or_else(|_| PathBuf::from(game_dir));
    let norm = |s: &str| {
        let s = s.replace('\\', "/");
        if cfg!(windows) {
            s.to_lowercase()
        } else {
            s
        }
    };
    norm(command_line).contains(&norm(&abs.to_string_lossy()))
}

#[derive(Debug)]
struct OrphanCheck {
    alive: bool,
    validated: bool,
    reason: &'static str,
}

/// Serializa las lecturas-modificaciones-escrituras del registro de JVM (varias sesiones a la vez).
static ORPHAN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Lee el registro: formato nuevo `{ "version": 2, "sessions": [..] }` o el antiguo de un solo registro
/// (un objeto con `pid`). Descarta entradas sin pid válido.
fn parse_orphan_registry(bytes: &[u8]) -> Vec<Value> {
    let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    let valid = |e: &Value| e["pid"].as_u64().is_some_and(|p| p > 0);
    match v.get("sessions").and_then(Value::as_array) {
        Some(list) => list.iter().filter(|e| valid(e)).cloned().collect(),
        None if valid(&v) => vec![v],
        None => Vec::new(),
    }
}

impl Core {
    fn orphan_file(&self) -> PathBuf {
        self.root.join("orphan-minecraft.json")
    }

    fn orphan_entries(&self) -> Vec<Value> {
        std::fs::read(self.orphan_file()).map(|b| parse_orphan_registry(&b)).unwrap_or_default()
    }

    /// Escribe la lista completa (formato nuevo) de forma atómica; vacía = borra el archivo.
    fn orphan_write(&self, entries: &[Value]) {
        if entries.is_empty() {
            let _ = std::fs::remove_file(self.orphan_file());
            return;
        }
        match serde_json::to_vec_pretty(&json!({ "version": 2, "sessions": entries })) {
            Ok(bytes) => {
                if let Err(e) = kp_types::atomic::atomic_write(&self.orphan_file(), &bytes) {
                    eprintln!("[kindyr] no se pudo guardar el registro de juegos abiertos: {e}");
                }
            }
            Err(e) => eprintln!("[kindyr] no se pudo serializar el registro de juegos abiertos: {e}"),
        }
    }

    /// Aplica en una sola pasada (con el candado) el resultado de `orphan_list`: quita las entradas `dead` y anota
    /// en las `unverified` cuántas veces se ha intentado validar sin éxito.
    fn orphan_apply(&self, dead: &[u32], unverified: &[(u32, u64)]) {
        if dead.is_empty() && unverified.is_empty() {
            return;
        }
        let _guard = ORPHAN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = self.orphan_entries();
        let before = entries.len();
        entries.retain(|e| !dead.iter().any(|d| e["pid"].as_u64() == Some(u64::from(*d))));
        let mut changed = entries.len() != before;
        for (pid, checks) in unverified {
            if let Some(e) = entries.iter_mut().find(|e| e["pid"].as_u64() == Some(u64::from(*pid))) {
                if e["unverifiedChecks"].as_u64() != Some(*checks) {
                    e["unverifiedChecks"] = json!(checks);
                    changed = true;
                }
            }
        }
        if changed {
            self.orphan_write(&entries);
        }
    }

    /// Registra la JVM recién creada (se añade a la lista; un pid repetido se sustituye).
    pub fn orphan_save(&self, instance: &Instance, pid: u32) {
        let game_dir = self.instances.game_dir(&instance.id).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let info = json!({
            "pid": pid,
            "gameDir": game_dir,
            "startedAt": now_ms(),
            "instanceId": instance.id,
            "version": instance.mc_version,
            "savedAt": now_ms(),
        });
        let _guard = ORPHAN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = self.orphan_entries();
        entries.retain(|e| e["pid"].as_u64() != Some(u64::from(pid)));
        entries.push(info);
        self.orphan_write(&entries);
    }

    /// Borra solo la entrada de ese pid (el juego de esa sesión terminó); las demás se conservan.
    pub fn orphan_remove(&self, pid: u32) {
        let _guard = ORPHAN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = self.orphan_entries();
        let before = entries.len();
        entries.retain(|e| e["pid"].as_u64() != Some(u64::from(pid)));
        if entries.len() != before {
            self.orphan_write(&entries);
        }
    }

    /// Borra todo el registro.
    pub fn orphan_clear(&self) {
        let _guard = ORPHAN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::fs::remove_file(self.orphan_file());
    }

    fn orphan_check(info: &Value) -> OrphanCheck {
        let Some(pid) = info["pid"].as_u64().filter(|p| *p > 0 && *p <= u64::from(u32::MAX)) else {
            return OrphanCheck { alive: false, validated: false, reason: "no-pid" };
        };
        Self::judge_orphan(info, process_info(pid as u32))
    }


    /// Decide si el registro sigue siendo una JVM viva de este juego. `queried` es la consulta al SO:
    /// `None` = no se pudo consultar; `Some(None)` = el pid no existe; `Some(Some((cmd, inicio)))` = proceso.
    /// Solo se da por viva y validada si la línea de comandos contiene la carpeta de juego y la hora de
    /// inicio encaja. Un pid reutilizado por otro programa se descarta (no bloquea lanzar de nuevo).
    fn judge_orphan(info: &Value, queried: Option<Option<(String, u64)>>) -> OrphanCheck {
        let alive = |reason| OrphanCheck { alive: true, validated: false, reason };
        let Some(queried) = queried else {
            return alive("unknown-no-info");
        };
        let Some((command_line, started)) = queried else {
            return OrphanCheck { alive: false, validated: false, reason: "not-running" };
        };
        let game_dir = info["gameDir"].as_str().unwrap_or("");
        let Some(recorded) = info["startedAt"].as_u64() else {
            return alive("legacy-record");
        };
        if game_dir.is_empty() {
            return alive("legacy-record");
        }
        // Sin línea de comandos (acceso denegado) no se puede decidir: se trata como desconocido.
        if command_line.is_empty() {
            return alive("unknown-no-info");
        }
        if !same_game_dir(&command_line, game_dir) {
            return OrphanCheck { alive: false, validated: false, reason: "pid-reused" };
        }
        if started == 0 || started < recorded.saturating_sub(START_WINDOW_BEFORE_MS) || started > recorded + START_WINDOW_AFTER_MS {
            return OrphanCheck { alive: false, validated: false, reason: "pid-reused" };
        }
        OrphanCheck { alive: true, validated: true, reason: "" }
    }

    /// JVM de sesiones anteriores todavía vivas. `exclude` son los pids de las partidas de esta sesión del
    /// launcher (no son huérfanas y no se tocan). Las entradas ya muertas se borran del registro, y también
    /// las que siguen "vivas" pero no se pueden validar tras `UNVERIFIED_MAX_CHECKS` consultas o 24 h (si el SO
    /// no da información, una entrada fantasma no debe bloquear el lanzamiento para siempre).
    /// Bloquea consultando al SO (hasta unos segundos por entrada).
    pub fn orphan_list(&self, exclude: &[u32]) -> Vec<OrphanStatus> {
        self.orphan_list_with(exclude, process_info)
    }

    /// `orphan_list` con la consulta al SO inyectable (para las pruebas).
    #[allow(clippy::option_option)]
    fn orphan_list_with(&self, exclude: &[u32], query: impl Fn(u32) -> Option<Option<(String, u64)>>) -> Vec<OrphanStatus> {
        let entries: Vec<Value> = self.orphan_entries().into_iter().filter(|e| !exclude.iter().any(|x| e["pid"].as_u64() == Some(u64::from(*x)))).collect();
        let mut out = Vec::new();
        let mut dead = Vec::new();
        let mut unverified = Vec::new();
        for info in entries {
            let pid = info["pid"].as_u64().unwrap_or(0) as u32;
            let check = match info["pid"].as_u64().filter(|p| *p > 0 && *p <= u64::from(u32::MAX)) {
                Some(p) => Self::judge_orphan(&info, query(p as u32)),
                None => OrphanCheck { alive: false, validated: false, reason: "no-pid" },
            };
            if !check.alive {
                dead.push(pid);
                continue;
            }
            if !check.validated {
                let checks = info["unverifiedChecks"].as_u64().unwrap_or(0) + 1;
                if checks >= UNVERIFIED_MAX_CHECKS || Self::orphan_too_old(&info) {
                    dead.push(pid);
                    continue;
                }
                unverified.push((pid, checks));
            }
            out.push(OrphanStatus { instance_id: info["instanceId"].as_str().unwrap_or("").to_string(), pid, validated: check.validated, reason: check.reason.to_string() });
        }
        self.orphan_apply(&dead, &unverified);
        out
    }

    /// ¿El registro es de hace más de `UNVERIFIED_MAX_AGE_MS`? Sin marca de tiempo no se puede decir.
    fn orphan_too_old(info: &Value) -> bool {
        let stamp = info["startedAt"].as_u64().or_else(|| info["savedAt"].as_u64());
        stamp.is_some_and(|t| now_ms().saturating_sub(t) > UNVERIFIED_MAX_AGE_MS)
    }

    /// Primer proceso huérfano registrado (compatibilidad con el formato de un solo registro).
    pub fn orphan_status(&self) -> Option<OrphanStatus> {
        self.orphan_list(&[]).into_iter().next()
    }

    /// Mata los procesos huérfanos (de una instancia o todos, sin los pids de `exclude`) solo si pid, línea de
    /// comandos y hora de inicio coinciden con lo registrado. Devuelve cuántos cerró.
    pub fn orphan_kill_filtered(&self, instance: Option<&str>, exclude: &[u32]) -> KpResult<usize> {
        let targets: Vec<Value> = self
            .orphan_entries()
            .into_iter()
            .filter(|e| !exclude.iter().any(|x| e["pid"].as_u64() == Some(u64::from(*x))))
            .filter(|e| instance.is_none_or(|id| e["instanceId"].as_str() == Some(id)))
            .collect();
        if targets.is_empty() {
            return Err(invalid("No hay proceso huérfano registrado."));
        }
        let mut killed = 0;
        let mut failed = 0;
        for info in targets {
            let check = Self::orphan_check(&info);
            let pid = info["pid"].as_u64().unwrap_or(0) as u32;
            if !check.alive {
                self.orphan_remove(pid);
                continue;
            }
            if !check.validated {
                continue;
            }
            // Un fallo con un objetivo (p. ej. el proceso terminó solo) no detiene a los demás.
            if !kill_process(pid) {
                failed += 1;
                continue;
            }
            self.orphan_remove(pid);
            killed += 1;
        }
        if killed == 0 {
            if failed > 0 {
                return Err(KpError::new(ErrorCode::Io, "No se pudo detener el proceso."));
            }
            return Err(invalid("No se pudo validar el proceso huérfano. No se mata nada por seguridad."));
        }
        Ok(killed)
    }

    /// Mata todos los procesos huérfanos validados.
    pub fn orphan_kill(&self) -> KpResult<()> {
        self.orphan_kill_filtered(None, &[]).map(|_| ())
    }
}

#[cfg(test)]
mod orphan_tests {
    use super::*;

    fn core_tmp() -> (tempfile::TempDir, Core) {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::new(dir.path(), None, 2).expect("core de prueba");
        (dir, core)
    }

    fn inst(id: &str) -> Instance {
        Instance { id: id.into(), name: id.into(), mc_version: "1.21.1".into(), ..Default::default() }
    }

    #[test]
    fn el_registro_antiguo_de_un_solo_juego_se_lee_como_lista() {
        let (_d, core) = core_tmp();
        std::fs::write(core.orphan_file(), br#"{"pid":4242,"gameDir":"C:/x","startedAt":1,"instanceId":"viejo"}"#).unwrap();
        let entries = core.orphan_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["instanceId"], json!("viejo"));
        // Un registro antiguo sin pid válido no cuenta.
        std::fs::write(core.orphan_file(), br#"{"pid":0,"instanceId":"x"}"#).unwrap();
        assert!(core.orphan_entries().is_empty());
        std::fs::write(core.orphan_file(), b"no es json").unwrap();
        assert!(core.orphan_entries().is_empty());
    }

    #[test]
    fn guardar_y_borrar_un_pid_no_toca_los_demas() {
        let (_d, core) = core_tmp();
        core.orphan_save(&inst("a"), 100);
        core.orphan_save(&inst("a"), 101);
        core.orphan_save(&inst("b"), 102);
        // Mismo pid otra vez: se sustituye, no se duplica.
        core.orphan_save(&inst("b"), 102);
        let pids = |c: &Core| c.orphan_entries().iter().map(|e| e["pid"].as_u64().unwrap()).collect::<Vec<_>>();
        assert_eq!(pids(&core), vec![100, 101, 102]);
        core.orphan_remove(101);
        assert_eq!(pids(&core), vec![100, 102]);
        core.orphan_remove(999); // pid desconocido: sin efecto
        assert_eq!(pids(&core), vec![100, 102]);
        // El archivo queda en formato nuevo.
        let raw: Value = serde_json::from_slice(&std::fs::read(core.orphan_file()).unwrap()).unwrap();
        assert_eq!(raw["version"], json!(2));
        core.orphan_remove(100);
        core.orphan_remove(102);
        assert!(!core.orphan_file().exists(), "sin entradas no queda archivo");
    }

    #[test]
    fn guardar_sobre_el_formato_antiguo_lo_convierte_y_conserva_la_entrada() {
        let (_d, core) = core_tmp();
        std::fs::write(core.orphan_file(), br#"{"pid":4242,"gameDir":"C:/x","startedAt":1,"instanceId":"viejo"}"#).unwrap();
        core.orphan_save(&inst("nuevo"), 7);
        let ids: Vec<String> = core.orphan_entries().iter().map(|e| e["instanceId"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, vec!["viejo", "nuevo"]);
    }

    #[test]
    fn la_lista_excluye_los_pids_de_esta_sesion_y_poda_los_muertos() {
        let (_d, core) = core_tmp();
        // pid enorme que no existe: se poda. El excluido ni se consulta ni se borra.
        core.orphan_save(&inst("muerto"), 4_000_000_000);
        core.orphan_save(&inst("propio"), 4_000_000_001);
        let list = core.orphan_list(&[4_000_000_001]);
        assert!(list.is_empty(), "{list:?}");
        let left: Vec<u64> = core.orphan_entries().iter().map(|e| e["pid"].as_u64().unwrap()).collect();
        assert_eq!(left, vec![4_000_000_001]);
    }

    fn record(game_dir: &str, started_at: u64) -> Value {
        json!({ "pid": 4242, "gameDir": game_dir, "startedAt": started_at, "instanceId": "qa" })
    }

    /// Carpeta del juego absoluta en el sistema donde corre el test (en Linux, `C:/...` sería relativa).
    fn abs_game_dir() -> &'static str {
        if cfg!(windows) {
            "C:/Kindyr/instances/qa/minecraft"
        } else {
            "/home/qa/.local/share/com.kindyr.launcher/instances/qa/minecraft"
        }
    }

    #[test]
    fn jvm_con_la_carpeta_y_la_hora_del_registro_se_valida() {
        let dir = abs_game_dir();
        let info = record(dir, 1_000_000);
        let cmd = format!("javaw.exe -Xmx4G --gameDir {dir} net.minecraft.client.main.Main");
        let c = Core::judge_orphan(&info, Some(Some((cmd, 1_000_500))));
        assert!(c.alive && c.validated, "{c:?}");
    }

    #[test]
    fn pid_reutilizado_por_otro_programa_no_bloquea() {
        let info = record("C:/Kindyr/instances/qa/minecraft", 1_000_000);
        let c = Core::judge_orphan(&info, Some(Some(("notepad.exe".into(), 1_000_000))));
        assert!(!c.alive, "{c:?}");
        assert_eq!(c.reason, "pid-reused");
    }

    #[test]
    fn hora_de_inicio_fuera_de_ventana_es_pid_reutilizado() {
        let dir = abs_game_dir();
        let info = record(dir, 1_000_000);
        let cmd = format!("javaw.exe --gameDir {dir}");
        let c = Core::judge_orphan(&info, Some(Some((cmd, 5_000_000))));
        assert!(!c.alive && !c.validated);
    }

    #[test]
    fn sin_consulta_o_sin_linea_de_comandos_queda_vivo_sin_validar() {
        let info = record("C:/x/minecraft", 1_000_000);
        let none = Core::judge_orphan(&info, None);
        assert!(none.alive && !none.validated);
        assert_eq!(none.reason, "unknown-no-info");
        let empty = Core::judge_orphan(&info, Some(Some((String::new(), 1_000_000))));
        assert!(empty.alive && !empty.validated);
    }

    #[test]
    fn pid_inexistente_no_esta_vivo() {
        let c = Core::judge_orphan(&record("C:/x", 1), Some(None));
        assert!(!c.alive);
    }
}

#[cfg(test)]
mod base_deps_tests {
    use super::*;
    use kp_types::{CancelToken, MemorySink};

    #[test]
    fn fabric_pide_fabric_api_y_quilt_solo_qsl() {
        assert_eq!(base_dependencies(&Loader::Fabric), vec![FABRIC_API]);
        assert_eq!(FABRIC_API.project_id, "P7dR8mSH");
        assert_eq!(FABRIC_API.loader, "fabric");
        // Quilt: solo QSL. Fabric API no sirve de respaldo (fabricloader ausente en Quilt).
        assert_eq!(base_dependencies(&Loader::Quilt), vec![QSL]);
        assert_eq!(QSL.project_id, "qvIfYCYJ");
        assert_eq!(QSL.loader, "quilt");
    }

    #[test]
    fn ajustes_de_juego_se_aplican_si_la_instancia_no_fija_resolucion() {
        let global = json!({ "gameWidth": 1280, "gameHeight": 720, "gameFullscreen": true });
        let mut args = vec!["--demo".to_string()];
        let (w, h) = aplicar_ajustes_de_juego(&global, None, None, &mut args);
        assert_eq!((w, h), (Some(1280), Some(720)));
        assert_eq!(args, vec!["--demo".to_string(), "--fullscreen".to_string()]);
        // La instancia gana, y --fullscreen no se repite si ya estaba.
        let mut own = vec!["--fullscreen".to_string()];
        assert_eq!(aplicar_ajustes_de_juego(&global, Some(800), Some(600), &mut own), (Some(800), Some(600)));
        assert_eq!(own, vec!["--fullscreen".to_string()]);
        // Con 0 o sin ajustes, no se toca nada.
        let mut none = Vec::new();
        assert_eq!(aplicar_ajustes_de_juego(&json!({ "gameWidth": 0, "gameHeight": 0 }), None, None, &mut none), (None, None));
        assert!(none.is_empty());
    }

    #[test]
    fn forge_y_neoforge_no_piden_api_aparte() {
        assert!(base_dependencies(&Loader::Forge).is_empty());
        assert!(base_dependencies(&Loader::Neoforge).is_empty());
        assert!(base_dependencies(&Loader::Vanilla).is_empty());
    }

    #[test]
    fn ajuste_desactivado_no_instala_ni_avisa() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::new(dir.path(), None, 2).expect("core de prueba");
        core.settings_set(serde_json::json!({ "autoInstallBaseDeps": false })).unwrap();
        let instance = Instance { id: "x".into(), name: "x".into(), mc_version: "1.21.1".into(), loader: Loader::Fabric, ..Default::default() };
        let sink = MemorySink::default();
        let warnings = futures_block_on(core.install_base_dependencies_with(&instance, &sink, &CancelToken::new(), None));
        assert!(warnings.is_empty());
        assert!(sink.events.lock().unwrap().is_empty(), "no debe emitir nada con el ajuste desactivado");
    }

    /// El override por creación prevalece sobre el ajuste global: con el global desactivado y `Some(false)` no
    /// no emite nada; con el global desactivado y `Some(true)` sí intenta instalar.
    #[test]
    fn override_por_creacion_prevalece_sobre_el_ajuste_global() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::new(dir.path(), None, 2).expect("core de prueba");
        core.settings_set(serde_json::json!({ "autoInstallBaseDeps": false })).unwrap();
        let instance = Instance { id: "x".into(), name: "x".into(), mc_version: "1.21.1".into(), loader: Loader::Fabric, ..Default::default() };
        let sink = MemorySink::default();
        let off = futures_block_on(core.install_base_dependencies_with(&instance, &sink, &CancelToken::new(), Some(false)));
        assert!(off.is_empty());
        assert!(sink.events.lock().unwrap().is_empty(), "con override false no debe emitir nada");
        // Con red instala y emite progreso; sin red avisa. En ambos casos intenta instalar (emite eventos).
        let _on = futures_block_on(core.install_base_dependencies_with(&instance, &sink, &CancelToken::new(), Some(true)));
        assert!(!sink.events.lock().unwrap().is_empty(), "con override true debe intentar instalar");
    }

    /// Ejecuta un future sin depender de runtime async del crate de pruebas.
    fn futures_block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f)
    }
}

#[cfg(test)]
mod loader_order_tests {
    use super::*;

    fn info(v: &str, stable: bool) -> LoaderVersionInfo {
        LoaderVersionInfo { version: v.into(), stable }
    }

    #[test]
    fn ordena_por_version_y_la_ultima_estable_es_la_mas_nueva() {
        // Orden real de Quilt Meta: desordenado, con betas mezcladas.
        let list = vec![
            info("0.24.0", true),
            info("0.20.0-beta.9", false),
            info("0.30.2", true),
            info("0.31.0-beta.4", false),
            info("0.20.0-beta.10", false),
            info("0.20.0", true),
            info("0.3.0.74", true),
        ];
        let out = ascending_with_last_stable(list);
        let versions: Vec<&str> = out.iter().map(|v| v.version.as_str()).collect();
        assert_eq!(versions, ["0.3.0.74", "0.20.0-beta.9", "0.20.0-beta.10", "0.20.0", "0.24.0", "0.30.2", "0.31.0-beta.4"]);
        let default = out.iter().rev().find(|v| v.stable).map(|v| v.version.as_str());
        assert_eq!(default, Some("0.30.2"));
    }

    #[test]
    fn si_ninguna_es_estable_la_mas_nueva_lo_es() {
        let out = ascending_with_last_stable(vec![info("1.0.0-beta.2", false), info("1.0.0-beta.10", false)]);
        assert_eq!(out.last().map(|v| (v.version.as_str(), v.stable)), Some(("1.0.0-beta.10", true)));
    }
}

#[cfg(test)]
mod fix_tests {
    use super::*;

    fn core_tmp() -> (tempfile::TempDir, Core) {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::new(dir.path(), None, 2).expect("core de prueba");
        (dir, core)
    }

    fn inst(id: &str) -> Instance {
        Instance { id: id.into(), name: id.into(), mc_version: "1.21.1".into(), ..Default::default() }
    }

    #[test]
    fn una_entrada_que_no_se_puede_validar_caduca_tras_tres_consultas() {
        let (_d, core) = core_tmp();
        core.orphan_save(&inst("fantasma"), 4242);
        let sin_info = |_pid: u32| None;
        let first = core.orphan_list_with(&[], sin_info);
        assert_eq!(first.len(), 1);
        assert_eq!((first[0].validated, first[0].reason.as_str()), (false, "unknown-no-info"));
        assert_eq!(core.orphan_list_with(&[], sin_info).len(), 1, "2.ª consulta: aún se muestra");
        assert!(core.orphan_list_with(&[], sin_info).is_empty(), "3.ª consulta: se descarta");
        assert!(core.orphan_entries().is_empty(), "y desaparece del registro (no bloquea el lanzamiento)");
    }

    #[test]
    fn una_entrada_sin_validar_de_hace_mas_de_24_horas_se_descarta_de_inmediato() {
        let (_d, core) = core_tmp();
        let viejo = now_ms() - UNVERIFIED_MAX_AGE_MS - 60_000;
        let registro = json!({ "version": 2, "sessions": [{ "pid": 77, "gameDir": "C:/x", "startedAt": viejo, "instanceId": "viejo" }] });
        std::fs::write(core.orphan_file(), serde_json::to_vec(&registro).unwrap()).unwrap();
        assert!(core.orphan_list_with(&[], |_| None).is_empty());
        assert!(core.orphan_entries().is_empty());
    }

    #[test]
    fn una_entrada_validada_no_caduca_nunca() {
        let (_d, core) = core_tmp();
        core.orphan_save(&inst("vivo"), 5151);
        let entry = core.orphan_entries().remove(0);
        let cmd = format!("javaw.exe --gameDir {}", entry["gameDir"].as_str().unwrap());
        let started = entry["startedAt"].as_u64().unwrap();
        for _ in 0..5 {
            let list = core.orphan_list_with(&[], |_| Some(Some((cmd.clone(), started))));
            assert_eq!(list.len(), 1);
            assert!(list[0].validated);
        }
        assert_eq!(core.orphan_entries().len(), 1);
    }

    #[test]
    fn el_registro_de_huerfanos_se_escribe_sin_dejar_temporales() {
        let (d, core) = core_tmp();
        core.orphan_save(&inst("a"), 100);
        core.orphan_save(&inst("b"), 101);
        let tmp: Vec<_> = std::fs::read_dir(d.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
        assert!(tmp.is_empty(), "sobran temporales: {tmp:?}");
        assert_eq!(core.orphan_entries().len(), 2);
    }

    #[test]
    fn opciones_xx_solo_con_su_forma_valida() {
        for ok in ["-XX:+UseG1GC", "-XX:-UseZGC", "-XX:MaxGCPauseMillis=100", "-XX:G1HeapRegionSize=16M", "-Xss1m", "-Dfile.encoding=UTF-8"] {
            assert!(is_allowed_jvm_arg(ok), "debería admitirse: {ok}");
        }
        for bad in [
            "-XX:UseG1GC",               // sin signo ni valor
            "-XX:+MaxGCPauseMillis",     // signo sin valor en una opción numérica
            "-XX:MaxGCPauseMillis=",     // valor vacío
            "-XX:MaxGCPauseMillis",      // sin valor
            "-XX:+UseG1GC=1",            // booleana con valor
            "-XX:-MaxGCPauseMillis=5",   // numérica con signo
            "-XX:=5",
            "-XX:",
        ] {
            assert!(!is_allowed_jvm_arg(bad), "debería rechazarse: {bad}");
        }
    }

    #[test]
    fn nombre_de_mundo_de_quickplay_sin_rutas_ni_puntos_puntos() {
        let ok = |v: &str| game_option_value_ok("--quickPlaySingleplayer", v) == Some(true);
        assert!(ok("Mi mundo"));
        assert!(ok("Mundo_1.2"));
        for bad in ["..", "..\\..\\otro", "../otro", "a/b", "a\\b", "x..y", "C:mundo", ""] {
            assert!(!ok(bad), "debería rechazarse: {bad:?}");
        }
    }

    #[test]
    fn ram_por_defecto_segun_la_memoria_fisica() {
        assert_eq!(memory_default_for(Some(2048)), 2048);
        assert_eq!(memory_default_for(Some(4096)), 2048);
        assert_eq!(memory_default_for(Some(4097)), 3072);
        assert_eq!(memory_default_for(Some(8192)), 3072);
        assert_eq!(memory_default_for(Some(8193)), 4096);
        assert_eq!(memory_default_for(Some(65536)), 4096);
        assert_eq!(memory_default_for(None), 4096);
        let here = default_memory_mb();
        assert!((MIN_MEMORY_MB..=MAX_MEMORY_MB).contains(&here));
        if cfg!(windows) {
            assert!(total_physical_memory_mb().is_some_and(|mb| mb >= 512), "GlobalMemoryStatusEx debe dar la memoria física");
        }
    }
}

#[cfg(test)]
mod proc_linux_tests {
    use super::*;

    #[test]
    fn campo_22_de_proc_stat_aunque_el_nombre_tenga_espacios_y_parentesis() {
        // pid (comm) estado ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt utime stime cutime
        // cstime priority nice threads itrealvalue starttime(22) ...
        let stat = "4242 (java (mc) x) S 1 4242 4242 0 -1 4194560 100 0 0 0 5 3 0 0 20 0 30 0 987654 123456 789 18446744073709551615";
        assert_eq!(parse_proc_stat_start_ticks(stat), Some(987654));
        assert_eq!(parse_proc_stat_start_ticks("sin parentesis"), None);
        assert_eq!(parse_proc_stat_start_ticks("1 (corto) S 1 2"), None);
    }

    #[test]
    fn cmdline_separada_por_nul_se_une_con_espacios() {
        assert_eq!(cmdline_to_string(b"java\0-Xmx2G\0-jar\0/ruta/juego/client.jar\0"), "java -Xmx2G -jar /ruta/juego/client.jar");
        assert_eq!(cmdline_to_string(b""), "");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn process_info_de_este_proceso_por_proc() {
        let (cmd, start) = process_info_proc(std::process::id()).expect("/proc disponible").expect("el proceso existe");
        assert!(!cmd.is_empty());
        let now = now_ms();
        assert!(start <= now + 2000 && now.saturating_sub(start) < 7 * 24 * 3600 * 1000, "hora de inicio razonable: {start} vs {now}");
        // Un pid que no existe devuelve `Some(None)`.
        assert_eq!(process_info_proc(u32::MAX - 1), Some(None));
    }

    #[cfg(unix)]
    #[test]
    fn send_signal_rechaza_pids_peligrosos() {
        assert!(!send_signal(0, 0));
        assert!(!send_signal(1, 0));
        assert!(!send_signal(u32::MAX, 0));
    }
}
