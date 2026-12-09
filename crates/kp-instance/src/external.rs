//! Importación de instancias desde otros launchers (Prism, CurseForge, Modrinth App, SKLauncher y el
//! launcher oficial). Port de `external-launchers/` de Kindyr (Electron).
//!
//! Reglas:
//! - El origen es SOLO lectura. Se leen únicamente los metadatos de cada launcher: de app.db solo se
//!   consultan las tablas de instancias, conjuntos de contenido y ajustes (nunca cuentas ni tokens,
//!   aunque el fichero los contenga).
//! - La copia reserva una carpeta nueva con `InstanceStore::adopt_with` (nunca sobrescribe) y no sigue
//!   enlaces simbólicos. Si algo falla o se cancela, se borra solo esa carpeta nueva.
//! - Sin soporte (igual que el original en macOS): raíces de otras plataformas.
//! - Modrinth App: `app.db` se abre en solo lectura e inmutable (URI `mode=ro&immutable=1`), sin copiarla
//!   y aunque esté bloqueada. Solo si eso falla se copia `app.db` (con `-wal`/`-journal` si existen) a una
//!   carpeta temporal propia, que se borra siempre al terminar. Las copias huérfanas de más de 1 hora se
//!   borran al listar.
//! - Forge y NeoForge se instalan en `kp-core` (`ext_external.rs`), no aquí.
//! - La instancia importada guarda `source: "external:<launcher>"` (igual que el `instance.json` original).
//! - Memoria: la del launcher de origen si la guarda (Prism), o el `maxRamMb` global; 4096 por defecto.
//! - Icono: cada lector ofrece la imagen que el launcher de origen tiene para la instancia (`ExternalEntry::icon`):
//!   Prism (`iconKey` + carpeta `icons/`), CurseForge (`profileImagePath`), Modrinth App (`instances.icon_path`) y el
//!   oficial (`icon` como `data:` URI). SKLauncher no guarda ninguno. Los iconos que trae el propio launcher (el
//!   `grass` de Prism, el `Dirt` del oficial) no son archivos del usuario y no se ofrecen.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use kp_types::{CancelToken, ErrorCode, KpError, KpResult};
use rusqlite::{types::ValueRef, Connection, OpenFlags, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::instance::{derive_store_id, now_ms};
use crate::{Instance, InstanceStore, Loader};

const MAX_JSON_BYTES: u64 = 1024 * 1024;
const MAX_TEXT_BYTES: u64 = 256 * 1024;
const MAX_CFG_BYTES: u64 = 64 * 1024;
const MAX_WALK_ENTRIES: usize = 20_000;
const COPY_BUFFER: usize = 256 * 1024;
/// Límites de memoria (MB) aceptados, igual que en `kp-core`.
pub const MIN_MEMORY_MB: u32 = 512;
pub const MAX_MEMORY_MB: u32 = 32_768;
/// Memoria por defecto de una importación sin dato del origen ni ajuste global (`maxRamMb` del original).
pub const DEFAULT_IMPORT_MEMORY_MB: u32 = 4096;
/// Prefijo de las copias temporales de app.db (identificable, se borran siempre).
const DB_COPY_PREFIX: &str = "kindyr-modrinth-db-";
/// Edad a partir de la cual una copia de app.db se considera huérfana y se borra al listar.
const DB_COPY_MAX_AGE: Duration = Duration::from_secs(60 * 60);
/// Tope de un icono de archivo (el mismo que admite `instance_set_icon` del núcleo).
pub const MAX_ICON_BYTES: u64 = 5 * 1024 * 1024;
/// Extensiones de imagen que admite el icono de una instancia.
const ICON_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
/// Tope del texto de un icono `data:` leído de un JSON (unos 750 KB de imagen): el listado viaja entero a la interfaz.
const MAX_ICON_DATA_CHARS: usize = 1024 * 1024;
const MAX_NAME_CHARS: usize = 64;
const SHARED_NOTE: &str = "Comparte la carpeta .minecraft con otros perfiles.";

/// Launchers soportados, en el mismo orden que el original.
pub const LAUNCHER_IDS: [&str; 5] = ["prism", "curseforge", "modrinth", "sklauncher", "official"];

// ---------------------------------------------------------------- tipos públicos

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedRoot {
    pub root: String,
    pub exists: bool,
    pub source: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherInfo {
    pub launcher_id: &'static str,
    pub label: &'static str,
    pub roots: Vec<DetectedRoot>,
}

/// Imagen que el launcher de origen tiene para una instancia. Va a la interfaz como `{ "file": ruta }` o
/// `{ "dataUri": "data:image/..." }` y vuelve igual en la petición de importar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExternalIcon {
    /// Ruta absoluta de un archivo de imagen del launcher de origen (ya comprobado: archivo real, imagen, hasta 5 MiB).
    File(String),
    /// Imagen incrustada en el JSON del launcher (el oficial guarda así los iconos personalizados).
    DataUri(String),
}

/// Una instancia de otro launcher, con la forma que espera el renderer original.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalEntry {
    pub id: String,
    pub name: String,
    pub game_dir: String,
    pub minecraft_version: Option<String>,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    pub size_bytes: Option<u64>,
    pub size_truncated: bool,
    pub supported: bool,
    pub reason: Option<String>,
    pub shared: bool,
    pub meta: Value,
    /// Icono de la instancia en el launcher de origen, si tiene uno que se pueda importar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<ExternalIcon>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalListing {
    pub root: Option<String>,
    pub instances: Vec<ExternalEntry>,
    pub error: Option<String>,
}

impl ExternalListing {
    /// Listado fallido: `ok` es falso y `error` explica por qué.
    pub fn failed(root: Option<String>, message: impl Into<String>) -> Self {
        Self { root, instances: Vec::new(), error: Some(message.into()) }
    }
}

/// Progreso de la copia, con la forma de `external-import-progress` (sin `importId`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalProgress {
    pub stage: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub current: String,
}

/// Qué partes de la carpeta de juego se copian. Por defecto, todas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportSelection {
    pub mods: bool,
    pub config: bool,
    pub resourcepacks: bool,
    pub shaderpacks: bool,
    pub saves: bool,
    pub options_txt: bool,
    pub servers_dat: bool,
}

impl Default for ImportSelection {
    fn default() -> Self {
        Self {
            mods: true,
            config: true,
            resourcepacks: true,
            shaderpacks: true,
            saves: true,
            options_txt: true,
            servers_dat: true,
        }
    }
}

impl ImportSelection {
    /// Lee una selección `{ mods, config, ..., "options.txt", "servers.dat" }`. Las claves ausentes
    /// conservan el valor por defecto; cualquier valor que no sea `true` cuenta como desactivado.
    pub fn from_json(raw: Option<&Value>) -> Self {
        let mut s = Self::default();
        let Some(obj) = raw.and_then(Value::as_object) else { return s };
        let fields: [(&str, &mut bool); 7] = [
            ("mods", &mut s.mods),
            ("config", &mut s.config),
            ("resourcepacks", &mut s.resourcepacks),
            ("shaderpacks", &mut s.shaderpacks),
            ("saves", &mut s.saves),
            ("options.txt", &mut s.options_txt),
            ("servers.dat", &mut s.servers_dat),
        ];
        for (key, field) in fields {
            if let Some(v) = obj.get(key) {
                *field = v.as_bool() == Some(true);
            }
        }
        s
    }
}

/// Datos validados de la instancia que se crea a partir de la copia.
#[derive(Debug, Clone)]
pub struct ImportSpec {
    pub name: String,
    pub mc_version: String,
    pub loader: Loader,
    pub loader_version: Option<String>,
    pub version_id: String,
    /// Launcher de origen: `external:<launcher>`.
    pub source: Option<String>,
    /// Memoria máxima de la instancia nueva (MB).
    pub memory_mb: u32,
}

#[derive(Debug, Clone)]
pub struct ImportedInstance {
    pub instance: Instance,
    pub copied_bytes: u64,
    /// Lo que no se copió y por qué (enlaces y uniones no seguidos, tipos no soportados). Para mostrarlo en la UI.
    pub skipped: Vec<String>,
}

// ---------------------------------------------------------------- utilidades

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn home_dir() -> Option<PathBuf> {
    env_dir("HOME").or_else(|| env_dir("USERPROFILE"))
}

fn is_dir(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

fn is_file(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_file()).unwrap_or(false)
}

/// Directorio absoluto y existente a partir de texto de la interfaz (se recorta; máx. 1024 bytes).
pub fn valid_dir(text: &str) -> Option<PathBuf> {
    let t = text.trim();
    if t.is_empty() || t.len() > 1024 {
        return None;
    }
    // Rutas de red (UNC) y de dispositivo (doble barra invertida o doble barra normal): no se aceptan.
    if t.starts_with("\\\\") || t.starts_with("//") {
        return None;
    }
    let p = PathBuf::from(t);
    if p.is_absolute() && is_dir(&p) {
        Some(p)
    } else {
        None
    }
}

/// JSON no confiable con tope de tamaño. `None` ante cualquier problema.
fn read_json(path: &Path) -> Option<Value> {
    read_limited(path, MAX_JSON_BYTES).and_then(|text| serde_json::from_str(&text).ok())
}

fn read_text(path: &Path, max: u64) -> Option<String> {
    read_limited(path, max)
}

fn read_limited(path: &Path, max: u64) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > max {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// Nombres de las subcarpetas directas (sin seguir enlaces), ordenados.
fn subdirs(dir: &Path) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Carpetas de caché y registros que no aportan nada a una importación.
fn size_excluded(lower: &str) -> bool {
    matches!(
        lower,
        "logs" | "crash-reports" | "cache" | "caches" | ".cache" | "webcache2" | "gpu-cache" | "gpu_cache"
            | "blob_storage" | "__macosx" | "natives" | ".fabric" | ".mixin.out"
    )
}

/// Nombres que no se copian ni se cuentan. Solo aplican a los hijos directos de la raíz de la carpeta de
/// juego (`walk_size` con `game_root`): nunca dentro de un mundo ni de una subcarpeta de config.
fn always_excluded(lower: &str) -> bool {
    size_excluded(lower) || matches!(lower, "crash_reports" | "temp" | "tmp")
}

/// Tamaño en bytes sin cargar nada en memoria. No sigue enlaces simbólicos ni uniones (lo mismo que
/// `copy_tree`). `game_root`: `root` es la raíz de la carpeta de juego y se aplica `always_excluded` a sus
/// hijos directos. `cap`: tope de entradas recorridas (`None`, sin tope).
/// Devuelve `(bytes, truncado)`.
fn walk_size(root: &Path, game_root: bool, cap: Option<usize>) -> (u64, bool) {
    let mut bytes = 0u64;
    let mut seen = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(current) = stack.pop() {
        let at_root = game_root && current.as_path() == root;
        let Ok(rd) = fs::read_dir(&current) else { continue };
        for entry in rd.flatten() {
            if cap.is_some_and(|c| seen >= c) {
                return (bytes, true);
            }
            if at_root && always_excluded(&entry.file_name().to_string_lossy().to_lowercase()) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
            seen += 1;
            let ft = meta.file_type();
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                bytes += meta.len();
            }
        }
    }
    (bytes, false)
}

/// Loader canónico (`vanilla`, `fabric`, `forge`, `neoforge`, `quilt`) o `None` si no se reconoce.
pub fn normalize_loader(raw: &str) -> Option<&'static str> {
    let v = raw.trim().to_lowercase();
    if v.is_empty() {
        return None;
    }
    if matches!(v.as_str(), "vanilla" | "minecraft" | "none" | "unmodded") {
        return Some("vanilla");
    }
    if v.contains("neoforge") || v == "neoforged" {
        return Some("neoforge");
    }
    if v.contains("quilt") {
        return Some("quilt");
    }
    if v.contains("fabric") {
        return Some("fabric");
    }
    if v.contains("forge") {
        return Some("forge");
    }
    None
}

/// `^\d+\.\d+(\.\d+)?$`
fn is_mc_full(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    (parts.len() == 2 || parts.len() == 3)
        && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Primera coincidencia de `\d+\.\d+(\.\d+)?` dentro del texto.
fn mc_version_like(s: &str) -> Option<String> {
    let b = s.as_bytes();
    for start in 0..b.len() {
        if !b[start].is_ascii_digit() || (start > 0 && b[start - 1].is_ascii_digit()) {
            continue;
        }
        let mut i = start;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'.' {
            continue;
        }
        i += 1;
        let ds = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == ds {
            continue;
        }
        let mut end = i;
        if i < b.len() && b[i] == b'.' {
            let mut k = i + 1;
            while k < b.len() && b[k].is_ascii_digit() {
                k += 1;
            }
            if k > i + 1 {
                end = k;
            }
        }
        return Some(s[start..end].to_string());
    }
    None
}

fn text_of(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) if n.as_f64() != Some(0.0) => Some(n.to_string()),
        Value::Bool(true) => Some("true".into()),
        _ => None,
    }
}

/// Como `String(v || '')` seguido de `trim()`: cadena vacía si el valor no aporta texto.
fn text_or_empty(v: Option<&Value>) -> String {
    text_of(v).unwrap_or_default()
}

fn first_text(values: &[Option<&Value>]) -> Option<String> {
    values.iter().find_map(|v| text_of(*v))
}

// ---------------------------------------------------------------- iconos de origen

/// Icono de archivo del origen: archivo real (ni enlace ni carpeta), en un disco local, de imagen según su extensión
/// y de hasta 5 MiB. La cabecera de la imagen se comprueba cuando el núcleo la aplica a la instancia nueva.
fn icon_file(path: &Path) -> Option<ExternalIcon> {
    let text = path.to_string_lossy();
    if !path.is_absolute() || text.starts_with("\\\\") || text.starts_with("//") {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !ICON_EXTS.contains(&ext.as_str()) {
        return None;
    }
    let meta = fs::symlink_metadata(path).ok()?;
    (meta.is_file() && meta.len() > 0 && meta.len() <= MAX_ICON_BYTES).then(|| ExternalIcon::File(text.into_owned()))
}

/// Imagen incrustada (`data:image/<tipo>;base64,<datos>`) en un JSON del launcher de origen: solo PNG, JPEG, WebP o
/// GIF y de texto acotado. Cualquier otra cosa (un nombre de icono como `Dirt`, otro tipo MIME) no es una imagen.
fn icon_data_uri(raw: &str) -> Option<ExternalIcon> {
    let raw = raw.trim();
    if raw.len() > MAX_ICON_DATA_CHARS {
        return None;
    }
    let (kind, data) = raw.strip_prefix("data:image/")?.split_once(";base64,")?;
    let known = matches!(kind.to_ascii_lowercase().as_str(), "png" | "jpeg" | "jpg" | "webp" | "gif");
    (known && !data.is_empty()).then(|| ExternalIcon::DataUri(raw.to_string()))
}

// ---------------------------------------------------------------- raíces por launcher

pub fn label(launcher: &str) -> Option<&'static str> {
    Some(match launcher {
        "prism" => "Prism Launcher",
        "curseforge" => "CurseForge",
        "modrinth" => "Modrinth App",
        "sklauncher" => "SKLauncher",
        "official" => "Minecraft (oficial)",
        _ => return None,
    })
}

/// Raíces candidatas según plataforma (solo Windows y Linux, como el original).
fn candidate_roots(launcher: &str) -> Vec<PathBuf> {
    let win = cfg!(windows);
    let linux = cfg!(target_os = "linux");
    let appdata = env_dir("APPDATA");
    let home = home_dir();
    // Carpeta de datos de Linux: `$XDG_DATA_HOME` (si es absoluta) o `~/.local/share`.
    let data_home = env_dir("XDG_DATA_HOME").filter(|d| d.is_absolute()).or_else(|| home.as_ref().map(|h| h.join(".local").join("share")));
    let mut out = Vec::new();
    match launcher {
        "prism" => {
            if win {
                out.extend(appdata.map(|a| a.join("PrismLauncher")));
            } else if linux {
                out.extend(data_home.map(|d| d.join("PrismLauncher")));
                if let Some(h) = &home {
                    // Flatpak (y la carpeta de datos de $XDG_DATA_HOME por defecto, si no estaba ya).
                    let flatpak = h.join(".var").join("app").join("org.prismlauncher.PrismLauncher").join("data").join("PrismLauncher");
                    if !out.contains(&flatpak) {
                        out.push(flatpak);
                    }
                    let legacy = h.join(".local").join("share").join("PrismLauncher");
                    if !out.contains(&legacy) {
                        out.push(legacy);
                    }
                }
            }
        }
        "curseforge" => {
            if win {
                if let Some(h) = &home {
                    out.push(h.join("curseforge").join("minecraft").join("Instances"));
                    out.push(h.join("Documents").join("Curse").join("Minecraft").join("Instances"));
                }
            } else if linux {
                out.extend(home.map(|h| h.join("curseforge").join("minecraft").join("Instances")));
            }
        }
        "modrinth" => {
            if win {
                out.extend(appdata.map(|a| a.join("ModrinthApp")));
            } else if linux {
                out.extend(data_home.map(|d| d.join("ModrinthApp")));
                if let Some(h) = &home {
                    // Modrinth App empaquetada con Flatpak y carpeta clásica de `~/.local/share`.
                    for extra in [
                        h.join(".var").join("app").join("com.modrinth.ModrinthApp").join("data").join("ModrinthApp"),
                        h.join(".local").join("share").join("ModrinthApp"),
                    ] {
                        if !out.contains(&extra) {
                            out.push(extra);
                        }
                    }
                }
            }
        }
        "sklauncher" => {
            if win {
                out.extend(appdata.map(|a| a.join(".sklauncher")));
            } else if linux {
                out.extend(home.map(|h| h.join(".sklauncher")));
            }
        }
        "official" => {
            if win {
                out.extend(appdata.map(|a| a.join(".minecraft")));
            } else if linux {
                if let Some(h) = &home {
                    out.push(h.join(".minecraft"));
                    // Minecraft oficial instalado con Flatpak.
                    out.push(h.join(".var").join("app").join("com.mojang.Minecraft").join(".minecraft"));
                }
            }
        }
        _ => {}
    }
    out
}

pub fn detect_roots(launcher: &str) -> Vec<DetectedRoot> {
    candidate_roots(launcher)
        .into_iter()
        .map(|root| DetectedRoot { exists: is_dir(&root), root: root.to_string_lossy().into_owned(), source: "default" })
        .collect()
}

pub fn detect_all() -> Vec<LauncherInfo> {
    LAUNCHER_IDS
        .iter()
        .copied()
        .map(|id| LauncherInfo {
            launcher_id: id,
            label: label(id).unwrap_or(id),
            roots: detect_roots(id),
        })
        .collect()
}

// ---------------------------------------------------------------- listado

#[derive(Default)]
struct Parts {
    mc: Option<String>,
    loader: Option<String>,
    lv: Option<String>,
}

/// Mensajes de "no compatible" propios de cada launcher.
struct Msgs {
    no_mc: String,
    no_loader: String,
    no_version: String,
}

impl Msgs {
    fn only(no_mc: impl Into<String>) -> Self {
        Self { no_mc: no_mc.into(), no_loader: String::new(), no_version: String::new() }
    }
}

/// Monta una entrada midiendo la carpeta de juego sin caché.
fn build_entry(id: &str, name: String, game_dir: &Path, parts: Parts, shared: bool, msgs: &Msgs, meta: Value) -> ExternalEntry {
    build_entry_sized(id, name, game_dir, parts, shared, msgs, meta, &mut |dir| walk_size(dir, true, Some(MAX_WALK_ENTRIES)))
}

/// Monta una entrada. Sin versión de Minecraft o sin loader la entrada queda no compatible, conservando
/// lo que sí se conoce (como el original). Con todo, se calcula el tamaño de la carpeta de juego con
/// `size_of` (que permite reutilizar mediciones de carpetas compartidas).
#[allow(clippy::too_many_arguments)]
fn build_entry_sized(
    id: &str,
    name: String,
    game_dir: &Path,
    parts: Parts,
    shared: bool,
    msgs: &Msgs,
    meta: Value,
    size_of: &mut dyn FnMut(&Path) -> (u64, bool),
) -> ExternalEntry {
    let mut e = ExternalEntry {
        id: id.to_string(),
        name,
        game_dir: game_dir.to_string_lossy().into_owned(),
        minecraft_version: None,
        loader: None,
        loader_version: None,
        size_bytes: None,
        size_truncated: false,
        supported: false,
        reason: None,
        shared,
        meta,
        icon: None,
    };
    let Some(mc) = parts.mc.clone() else {
        e.loader = parts.loader;
        e.loader_version = parts.lv;
        e.reason = Some(msgs.no_mc.clone());
        return e;
    };
    e.minecraft_version = Some(mc);
    let Some(loader) = parts.loader.clone() else {
        e.loader_version = parts.lv;
        e.reason = Some(msgs.no_loader.clone());
        return e;
    };
    let vanilla = loader == "vanilla";
    let (bytes, truncated) = size_of(game_dir);
    e.size_bytes = Some(bytes);
    e.size_truncated = truncated;
    e.supported = vanilla || parts.lv.is_some();
    e.loader_version = if vanilla { Some(String::new()) } else { parts.lv.clone() };
    e.loader = Some(loader);
    e.reason = if e.supported {
        if shared { Some(SHARED_NOTE.to_string()) } else { None }
    } else {
        Some(msgs.no_version.clone())
    };
    e
}

fn no_meta_msgs(reason: &str) -> Msgs {
    Msgs::only(reason)
}

fn ok_listing(root: &Path, instances: Vec<ExternalEntry>) -> ExternalListing {
    ExternalListing { root: Some(root.to_string_lossy().into_owned()), instances, error: None }
}

fn fail_listing(root: &Path, message: impl Into<String>) -> ExternalListing {
    ExternalListing::failed(Some(root.to_string_lossy().into_owned()), message)
}

/// Lista las instancias de un launcher a partir de su raíz (ya validada).
pub fn list_instances(launcher: &str, root: &Path) -> ExternalListing {
    match launcher {
        "prism" => prism_list(root),
        "curseforge" => curseforge_list(root),
        "modrinth" => modrinth_list(root),
        "sklauncher" => sklauncher_list(root),
        "official" => official_list(root),
        _ => ExternalListing::failed(None, "Launcher no válido."),
    }
}

// ---- Prism Launcher

const PRISM_LOADER_UIDS: [(&str, &str); 4] = [
    ("net.fabricmc.fabric-loader", "fabric"),
    ("org.quiltmc.quilt-loader", "quilt"),
    ("net.neoforged", "neoforge"),
    ("net.minecraftforge", "forge"),
];

/// `InstanceDir` de prismlauncher.cfg, si está definido.
fn prism_override(cfg: Option<&str>, root: &Path) -> Option<PathBuf> {
    cfg_path(cfg, "InstanceDir", root)
}

/// Carpeta de iconos de Prism: `IconsDir` de prismlauncher.cfg, si está definido, o `icons/` en la raíz.
fn prism_icons_dir(cfg: Option<&str>, root: &Path) -> PathBuf {
    cfg_path(cfg, "IconsDir", root).unwrap_or_else(|| root.join("icons"))
}

/// Ruta que prismlauncher.cfg guarda en `key` (relativa a la raíz de Prism, o absoluta), si está definida.
fn cfg_path(cfg: Option<&str>, key: &str, root: &Path) -> Option<PathBuf> {
    let text = cfg?;
    let line = text.lines().map(str::trim).find(|l| {
        l.strip_prefix(key).map(|r| r.trim_start().starts_with('=')).unwrap_or(false)
    })?;
    let raw = line.split_once('=')?.1.trim();
    let raw = raw.strip_prefix('"').unwrap_or(raw);
    let raw = raw.strip_suffix('"').unwrap_or(raw);
    if raw.is_empty() {
        return None;
    }
    let p = PathBuf::from(raw);
    Some(if p.is_absolute() { p } else { root.join(p) })
}

/// `key=value` de instance.cfg (líneas con # o ; se ignoran).
fn parse_ini(text: Option<&str>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.unwrap_or("").lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            out.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

#[derive(Default)]
struct PrismPack {
    mc: Option<String>,
    loader: Option<String>,
    lv: Option<String>,
}

fn prism_pack(json: Option<Value>) -> PrismPack {
    let mut out = PrismPack::default();
    let Some(json) = json else { return out };
    let comps = json.get("components").and_then(Value::as_array).cloned().unwrap_or_default();
    for c in &comps {
        let uid = text_or_empty(c.get("uid"));
        let version = text_of(c.get("version"));
        if out.mc.is_none() && uid == "net.minecraft" {
            out.mc = version.as_deref().and_then(mc_version_like);
        }
        if out.loader.is_none() {
            for (prefix, canonical) in PRISM_LOADER_UIDS {
                if uid == prefix || uid.starts_with(&format!("{prefix}.")) {
                    out.loader = Some(canonical.to_string());
                    out.lv = version.clone();
                    break;
                }
            }
        }
    }
    out
}

/// Carpeta de juego: `minecraft/`, si no `.minecraft/`, si no la propia instancia (con marca).
fn prism_game_dir(instance: &Path) -> (PathBuf, bool) {
    let plain = instance.join("minecraft");
    if is_dir(&plain) {
        return (plain, false);
    }
    let hidden = instance.join(".minecraft");
    if is_dir(&hidden) {
        return (hidden, false);
    }
    (instance.to_path_buf(), true)
}

/// Icono personalizado de una instancia de Prism: `iconKey` es el nombre, sin extensión, de un archivo de `icons/`.
/// Los iconos que trae el propio Prism (`grass`, `bee`...) no están en esa carpeta y no se ofrecen.
fn prism_icon(cfg: &HashMap<String, String>, icons_dir: &Path) -> Option<ExternalIcon> {
    let key = cfg.get("iconKey")?.trim();
    // Solo un nombre de archivo: `instance.cfg` lo puede editar cualquiera y la clave no debe salir de `icons/`.
    if key.is_empty() || key == "." || key == ".." || key.contains(['/', '\\', ':', '\0']) {
        return None;
    }
    ICON_EXTS.iter().find_map(|ext| icon_file(&icons_dir.join(format!("{key}.{ext}"))))
}

fn prism_entry(instance: &Path, dir_name: &str, icons_dir: &Path) -> ExternalEntry {
    let cfg = parse_ini(read_text(&instance.join("instance.cfg"), MAX_TEXT_BYTES).as_deref());
    let pack = prism_pack(read_json(&instance.join("mmc-pack.json")));
    let cfg_name = cfg.get("name").or_else(|| cfg.get("Name")).filter(|s| !s.is_empty()).cloned();
    let name = cfg_name.clone().unwrap_or_else(|| dir_name.to_string());
    let has_meta = cfg_name.is_some() || pack.mc.is_some() || pack.loader.is_some();
    let (game_dir, fallback) = prism_game_dir(instance);
    let meta = json!({ "source": "prism", "dir": instance.to_string_lossy(), "gameDirFallback": fallback });
    let icon = prism_icon(&cfg, icons_dir);
    if !has_meta {
        let msgs = no_meta_msgs("Sin metadatos legibles (instance.cfg / mmc-pack.json ausentes).");
        let mut e = build_entry(dir_name, name, &game_dir, Parts::default(), false, &msgs, meta);
        e.icon = icon;
        return e;
    }
    let msgs = Msgs {
        no_mc: "Versión de Minecraft indeterminada en mmc-pack.json.".into(),
        no_loader: "Loader indeterminado en mmc-pack.json (no se elige a ciegas).".into(),
        no_version: "Loader conocido pero sin versión en mmc-pack.json.".into(),
    };
    let parts = Parts { mc: pack.mc, loader: pack.loader, lv: pack.lv };
    let mut e = build_entry(dir_name, name, &game_dir, parts, false, &msgs, meta);
    e.icon = icon;
    e
}

fn prism_list(root: &Path) -> ExternalListing {
    if !is_dir(root) {
        return fail_listing(root, "Raíz de Prism Launcher no encontrada.");
    }
    let cfg = read_text(&root.join("prismlauncher.cfg"), MAX_CFG_BYTES);
    let instances_dir = prism_override(cfg.as_deref(), root).unwrap_or_else(|| root.join("instances"));
    if !is_dir(&instances_dir) {
        return fail_listing(root, format!("Carpeta de instancias no encontrada: {}", instances_dir.display()));
    }
    let icons_dir = prism_icons_dir(cfg.as_deref(), root);
    // Las carpetas ocultas (`.tmp/<id>/` de creaciones a medias) no se listan.
    let instances = subdirs(&instances_dir)
        .into_iter()
        .filter(|n| !n.starts_with('.'))
        .map(|n| prism_entry(&instances_dir.join(&n), &n, &icons_dir))
        .collect();
    ok_listing(root, instances)
}

// ---- CurseForge

/// Valores de `minecraftinstance.json` (claves verificadas en la app real).
struct CfMeta {
    name: Option<String>,
    parts: Parts,
    /// `profileImagePath`: imagen que el usuario eligió para la instancia en la app de CurseForge.
    icon: Option<String>,
}

fn parse_minecraft_instance(json: Option<&Value>) -> CfMeta {
    let Some(j) = json.filter(|v| v.is_object()) else {
        return CfMeta { name: None, parts: Parts::default(), icon: None };
    };
    let name = first_text(&[j.get("name"), j.get("instanceName"), j.get("title")]);
    let icon = text_of(j.get("profileImagePath"));
    let base_mod = j.get("baseModLoader");
    let version_raw = first_text(&[
        j.get("gameVersion"),
        j.get("minecraftVersion"),
        j.get("gameVersionString"),
        j.get("version"),
        base_mod.and_then(|b| b.get("minecraftVersion")),
    ]);
    let mc = version_raw.as_deref().and_then(mc_version_like);
    if j.get("isVanilla").and_then(Value::as_bool) == Some(true) {
        return CfMeta {
            name,
            parts: Parts { mc, loader: Some("vanilla".into()), lv: Some(String::new()) },
            icon,
        };
    }
    let loader_raw = first_text(&[
        j.get("modLoader"),
        j.get("loader"),
        j.get("loaderType"),
        j.get("modloader"),
        base_mod.and_then(|b| b.get("name")),
    ]);
    let lv_raw = first_text(&[
        j.get("modLoaderVersion"),
        j.get("loaderVersion"),
        base_mod.and_then(|b| b.get("version")),
        base_mod.and_then(|b| b.get("forgeVersion")),
    ])
    .or_else(|| loader_raw.as_deref().and_then(embedded_loader_version));
    CfMeta {
        name,
        parts: Parts {
            mc,
            loader: loader_raw.as_deref().and_then(normalize_loader).map(str::to_string),
            lv: lv_raw,
        },
        icon,
    }
}

/// Imagen de la instancia de CurseForge: `profileImagePath` es una ruta absoluta o relativa a la carpeta de la
/// instancia (nunca con `..`).
fn cf_icon(dir: &Path, raw: &str) -> Option<ExternalIcon> {
    let path = PathBuf::from(raw.trim());
    if path.is_absolute() {
        return icon_file(&path);
    }
    if path.components().any(|c| !matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)) {
        return None;
    }
    icon_file(&dir.join(path))
}

/// Versión embebida al final del nombre del loader (p. ej. `forge-47.4.16`). Solo si el prefijo es un
/// loader conocido.
fn embedded_loader_version(raw: &str) -> Option<String> {
    let b = raw.as_bytes();
    let in_class = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-' | b'+');
    let q = b.iter().rposition(|&c| !in_class(c)).map(|i| i + 1).unwrap_or(0);
    let p = (q..b.len()).find(|&i| b[i].is_ascii_digit())?;
    let prefix = raw[..p].to_ascii_lowercase();
    let trimmed = prefix.trim_end_matches(['-', '_']);
    let known = ["forge", "fabric", "quilt", "neoforge", "loader", "minecraft"];
    if known.iter().any(|k| trimmed.ends_with(*k)) {
        Some(raw[p..].to_string())
    } else {
        None
    }
}

fn cf_entry(root: &Path, dir_name: &str) -> ExternalEntry {
    let dir = root.join(dir_name);
    let meta = json!({ "source": "curseforge", "dir": dir.to_string_lossy() });
    let msgs = Msgs {
        no_mc: "Versión de Minecraft indeterminada en minecraftinstance.json.".into(),
        no_loader: "Loader indeterminado en minecraftinstance.json (no se elige a ciegas).".into(),
        no_version: "Loader conocido pero sin versión en minecraftinstance.json.".into(),
    };
    let meta_path = dir.join("minecraftinstance.json");
    if !is_file(&meta_path) {
        let msgs = Msgs::only("Sin minecraftinstance.json en la carpeta.");
        return build_entry(dir_name, dir_name.to_string(), &dir, Parts::default(), false, &msgs, meta);
    }
    let parsed = parse_minecraft_instance(read_json(&meta_path).as_ref());
    let name = parsed.name.unwrap_or_else(|| dir_name.to_string());
    let mut e = build_entry(dir_name, name, &dir, parsed.parts, false, &msgs, meta);
    e.icon = parsed.icon.as_deref().and_then(|raw| cf_icon(&dir, raw));
    e
}

fn curseforge_list(root: &Path) -> ExternalListing {
    if !is_dir(root) {
        return fail_listing(root, "Carpeta de instancias de CurseForge no encontrada.");
    }
    let instances = subdirs(root).iter().map(|n| cf_entry(root, n)).collect();
    ok_listing(root, instances)
}

// ---- Modrinth App

/// Filas de `instances` de app.db (`id`, `name`, `path`, `icon_path`), ya como texto.
struct DbInstance {
    id: String,
    name: String,
    path: String,
    /// Ruta de la imagen en la caché de iconos de la app; vacía si no hay (o si la app es antigua y no tiene la columna).
    icon_path: String,
}

/// Filas de `instance_content_sets` de app.db (versión de MC, loader y versión del loader).
struct DbContentSet {
    instance_id: String,
    game_version: String,
    loader: String,
    loader_version: String,
}

struct ModrinthDb {
    instances: Vec<DbInstance>,
    sets: Vec<DbContentSet>,
    /// `settings.custom_dir`: si existe, los perfiles viven ahí en vez de en la raíz.
    custom_dir: Option<PathBuf>,
}

/// Carpeta temporal con una copia de app.db. Se borra al soltarla, pase lo que pase.
struct StagedCopy(PathBuf);

impl Drop for StagedCopy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Texto de una celda (ignora NULL y blobs). Los números se convierten a texto.
fn sql_text(v: ValueRef<'_>) -> Option<String> {
    match v {
        ValueRef::Text(t) => Some(String::from_utf8_lossy(t).trim().to_string()),
        ValueRef::Integer(i) => Some(i.to_string()),
        ValueRef::Real(f) => Some(f.to_string()),
        _ => None,
    }
}

fn col(row: &Row<'_>, idx: usize) -> String {
    row.get_ref(idx).ok().and_then(sql_text).unwrap_or_default()
}

/// URI `file:` de SQLite para `path` (Windows o Unix). Las barras se normalizan a `/` y los caracteres que
/// tienen sentido en una URI (`%`, `?`, `#`, espacios, no ASCII...) se codifican en `%XX`, para que la ruta
/// llegue a SQLite intacta. La unidad (`C:`) se mantiene tal cual.
fn sqlite_ro_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut enc = String::with_capacity(raw.len() + 32);
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => enc.push(b as char),
            _ => enc.push_str(&format!("%{b:02X}")),
        }
    }
    let scheme = if enc.starts_with('/') { "file://" } else { "file:///" };
    format!("{scheme}{enc}?mode=ro&immutable=1")
}

/// Abre app.db en SOLO LECTURA e INMUTABLE: SQLite no toma bloqueos ni crea `-wal`/`-shm`, y funciona aunque
/// Modrinth App tenga la base abierta. No se copia nada.
fn open_read_only(path: &Path) -> rusqlite::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(sqlite_ro_uri(path), flags)
}

/// Abre una copia propia (ya en una carpeta temporal) en solo lectura. Sin `immutable`: la copia puede traer
/// un `-wal` que hay que leer.
fn open_copy_read_only(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
}

/// Solo SELECT sobre las tablas que necesita el listado (nunca credenciales ni skins).
fn query_app_db(conn: &Connection) -> rusqlite::Result<ModrinthDb> {
    let mut instances = Vec::new();
    {
        let mut st = conn.prepare("SELECT id, name, path FROM instances")?;
        let mut rows = st.query([])?;
        while let Some(row) = rows.next()? {
            instances.push(DbInstance { id: col(row, 0), name: col(row, 1), path: col(row, 2), icon_path: String::new() });
        }
    }
    // `icon_path` no existe en las versiones antiguas de la app: se pide aparte y, si falla, solo faltan los iconos
    // (el listado no puede romperse por eso).
    let icon_paths: HashMap<String, String> = conn
        .prepare("SELECT id, icon_path FROM instances")
        .and_then(|mut st| {
            let mut rows = st.query([])?;
            let mut map = HashMap::new();
            while let Some(row) = rows.next()? {
                map.insert(col(row, 0), col(row, 1));
            }
            Ok(map)
        })
        .unwrap_or_default();
    for instance in &mut instances {
        if let Some(icon_path) = icon_paths.get(&instance.id) {
            instance.icon_path = icon_path.clone();
        }
    }
    let mut sets = Vec::new();
    {
        let mut st = conn.prepare("SELECT instance_id, game_version, loader, loader_version FROM instance_content_sets")?;
        let mut rows = st.query([])?;
        while let Some(row) = rows.next()? {
            sets.push(DbContentSet {
                instance_id: col(row, 0),
                game_version: col(row, 1),
                loader: col(row, 2),
                loader_version: col(row, 3),
            });
        }
    }
    // La tabla `settings` es opcional: si falla, se listan los perfiles en la raíz.
    let custom_dir = conn
        .query_row("SELECT custom_dir FROM settings LIMIT 1", [], |r| r.get_ref(0).map(sql_text))
        .ok()
        .flatten()
        .map(PathBuf::from);
    Ok(ModrinthDb { instances, sets, custom_dir })
}

/// Último recurso: copia app.db a una carpeta temporal propia (nunca sobrescribe). Solo se copian `-wal` y
/// `-journal` si existen (datos aún no volcados a app.db); `-shm` se reconstruye y no se copia.
fn stage_copy(app_db: &Path) -> std::io::Result<StagedCopy> {
    if !is_file(app_db) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "app.db no es un fichero."));
    }
    let dir = std::env::temp_dir().join(format!("{DB_COPY_PREFIX}{}-{}", now_ms(), std::process::id()));
    fs::create_dir(&dir)?;
    // El guard borra la carpeta al salir, también si la copia falla a mitad.
    let guard = StagedCopy(dir.clone());
    fs::copy(app_db, dir.join("app.db"))?;
    for suffix in ["-wal", "-journal"] {
        let companion = PathBuf::from(format!("{}{suffix}", app_db.display()));
        if is_real_file(&companion) {
            let _ = fs::copy(&companion, dir.join(format!("app.db{suffix}")));
        }
    }
    Ok(guard)
}

/// Borra las copias de app.db de más de una hora que hayan quedado de un cierre forzado (el `Drop` no corre
/// si el proceso muere). Solo carpetas reales con el prefijo; nunca se siguen enlaces.
fn sweep_stale_copies() {
    let Ok(rd) = fs::read_dir(std::env::temp_dir()) else { return };
    for entry in rd.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(DB_COPY_PREFIX) {
            continue;
        }
        let path = entry.path();
        if !is_real_dir(&path) {
            continue;
        }
        let stale = fs::symlink_metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > DB_COPY_MAX_AGE);
        if stale {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// Lee app.db en solo lectura inmutable. Solo si eso falla, usa una copia temporal de app.db.
fn read_modrinth_db(app_db: &Path) -> Result<ModrinthDb, String> {
    sweep_stale_copies();
    let direct = open_read_only(app_db).and_then(|c| query_app_db(&c));
    if let Ok(db) = direct {
        return Ok(db);
    }
    let staged = stage_copy(app_db).map_err(|e| format!("No se pudo leer app.db: {e}"))?;
    let conn = open_copy_read_only(&staged.0.join("app.db")).map_err(|e| format!("No se pudo leer app.db: {e}"))?;
    query_app_db(&conn).map_err(|e| format!("No se pudo leer app.db: {e}"))
    // `conn` se cierra y después `staged` borra la carpeta, al salir.
}

/// Perfiles sin metadatos: se listan por carpeta, como no compatibles.
fn modrinth_folders_only(profiles: &Path, reason: &str) -> Vec<ExternalEntry> {
    subdirs(profiles)
        .into_iter()
        .map(|name| {
            let dir = profiles.join(&name);
            let meta = json!({ "source": "modrinth", "dbId": Value::Null });
            build_entry(&name, name.clone(), &dir, Parts::default(), false, &Msgs::only(reason), meta)
        })
        .collect()
}

/// Una fila de `instances` con su conjunto de contenido (el primero de cada instancia, como el original).
fn modrinth_entry(row: &DbInstance, sets: &[DbContentSet], profiles_dir: &Path) -> ExternalEntry {
    let id = row.id.trim().to_string();
    let profile = row.path.trim().to_string();
    let name = if !row.name.trim().is_empty() {
        row.name.trim().to_string()
    } else if !profile.is_empty() {
        profile.clone()
    } else {
        id.clone()
    };
    let key = if !id.is_empty() {
        id.clone()
    } else if !profile.is_empty() {
        profile.clone()
    } else {
        name.clone()
    };
    let game_dir = if profile.is_empty() { profiles_dir.to_path_buf() } else { profiles_dir.join(&profile) };
    let db_id = if id.is_empty() { Value::Null } else { Value::String(id.clone()) };
    let meta = json!({ "source": "modrinth", "dbId": db_id });
    if id.is_empty() || profile.is_empty() || !is_dir(&game_dir) {
        let reason = if profile.is_empty() {
            "Fila de app.db sin carpeta de perfil (path).".to_string()
        } else {
            format!("Carpeta de perfil no encontrada: {profile}")
        };
        return build_entry(&key, name, &game_dir, Parts::default(), false, &Msgs::only(reason), meta);
    }
    let set = sets.iter().find(|s| s.instance_id == id);
    let msgs = Msgs {
        no_mc: "Sin game_version en instance_content_sets de app.db.".into(),
        no_loader: "Loader indeterminado en instance_content_sets (no se elige a ciegas).".into(),
        no_version: "Loader conocido pero sin versión en app.db.".into(),
    };
    let parts = Parts {
        mc: set.map(|s| s.game_version.clone()).filter(|v| !v.is_empty()),
        loader: set.and_then(|s| normalize_loader(&s.loader)).map(str::to_string),
        lv: set.map(|s| s.loader_version.clone()).filter(|v| !v.is_empty()),
    };
    let mut e = build_entry(&key, name, &game_dir, parts, false, &msgs, meta);
    let icon_path = row.icon_path.trim();
    e.icon = if icon_path.is_empty() { None } else { icon_file(Path::new(icon_path)) };
    e
}

/// Lista los perfiles de Modrinth App: metadatos de `app.db` y carpetas en `profiles/`.
fn modrinth_list(root: &Path) -> ExternalListing {
    if !is_dir(root) {
        return fail_listing(root, "Carpeta de Modrinth App no encontrada.");
    }
    let app_db = root.join("app.db");
    let profiles = root.join("profiles");
    let has_db = app_db.exists();
    if !is_dir(&profiles) && !has_db {
        return fail_listing(root, "Sin profiles/ ni app.db en la carpeta indicada.");
    }
    if !has_db {
        return ok_listing(root, modrinth_folders_only(&profiles, "Sin app.db: no hay metadatos de versión/loader."));
    }
    let db = match read_modrinth_db(&app_db) {
        Ok(db) => db,
        Err(reason) => return ok_listing(root, modrinth_folders_only(&profiles, &reason)),
    };
    let base = db.custom_dir.filter(|d| is_dir(d)).unwrap_or_else(|| root.to_path_buf());
    let dir = base.join("profiles");
    let instances = db.instances.iter().map(|row| modrinth_entry(row, &db.sets, &dir)).collect();
    ok_listing(root, instances)
}

/// Memoria (MB) que guarda el launcher de origen para la instancia, si la guarda. Hoy solo Prism
/// (`MaxMemAlloc` de instance.cfg, con `OverrideMemory=true`). Los demás no la exponen.
pub fn source_memory_mb(launcher: &str, game_dir: &Path) -> Option<u32> {
    if launcher != "prism" {
        return None;
    }
    let is_mc_subdir = matches!(game_dir.file_name().map(|n| n.to_string_lossy().to_lowercase()).as_deref(), Some("minecraft") | Some(".minecraft"));
    let instance = if is_mc_subdir { game_dir.parent()? } else { game_dir };
    let cfg = parse_ini(read_text(&instance.join("instance.cfg"), MAX_CFG_BYTES).as_deref());
    if cfg.get("OverrideMemory").map(String::as_str) != Some("true") {
        return None;
    }
    let mb: u32 = cfg.get("MaxMemAlloc")?.parse().ok()?;
    (MIN_MEMORY_MB..=MAX_MEMORY_MB).contains(&mb).then_some(mb)
}

/// Bytes libres para el usuario en el volumen de `dir`. `None` si no se puede saber.
#[cfg(windows)]
pub fn free_space_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn GetDiskFreeSpaceExW(dir_name: *const u16, free_to_caller: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut free: u64 = 0;
    // SAFETY: `wide` es una cadena UTF-16 terminada en cero y `free` vive durante la llamada.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

/// Espacio libre para un usuario sin privilegios (`f_bavail * f_frsize`) con `statvfs`. `None` si la carpeta no
/// existe o la llamada falla (la comprobación se omite).
#[cfg(unix)]
pub fn free_space_bytes(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: `path` es una cadena C válida y `stat` es memoria propia que `statvfs` rellena por completo si
    // devuelve 0.
    let stat = unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut stat) != 0 {
            return None;
        }
        stat
    };
    (stat.f_bavail as u64).checked_mul(stat.f_frsize as u64)
}

/// En otras plataformas no se mide el espacio libre (la comprobación se omite, como en el original sin `statfs`).
#[cfg(not(any(windows, unix)))]
pub fn free_space_bytes(_dir: &Path) -> Option<u64> {
    None
}

// ---- SKLauncher

/// versionId tipo `1.21.1-neoforge-21.1.247`: rescata MC, loader y versión del loader.
fn parse_sk_version_id(raw0: &str) -> (Option<String>, Option<&'static str>, Option<String>) {
    let raw = raw0.trim();
    let mc = mc_version_like(raw);
    let loader = normalize_loader(raw);
    let mut lv = None;
    if let Some(l) = loader.filter(|l| *l != "vanilla") {
        let lower = raw.to_ascii_lowercase();
        let tail = match lower.rfind(l) {
            Some(i) => raw[i + l.len()..].trim_start_matches(|c: char| c == '-' || c == '_' || c.is_whitespace()),
            None => "",
        };
        let cleaned = match &mc {
            Some(m) if tail.starts_with(m.as_str()) => {
                let rest = &tail[m.len()..];
                rest.strip_prefix(|c: char| c == '-' || c == '_').unwrap_or(rest)
            }
            _ => tail,
        };
        let t = tail.trim();
        let c = cleaned.trim();
        let cand = if !t.is_empty() { t } else { c };
        lv = if cand.is_empty() || Some(cand) == mc.as_deref() { None } else { Some(cand.to_string()) };
    }
    (mc, loader, lv)
}

fn sk_entry(item: &Value, root: &Path) -> ExternalEntry {
    let id = text_or_empty(item.get("id"));
    let name_raw = text_or_empty(item.get("name"));
    let name = if !name_raw.is_empty() {
        name_raw
    } else if !id.is_empty() {
        id.clone()
    } else {
        "(sin nombre)".to_string()
    };
    let key = if id.is_empty() { name.clone() } else { id.clone() };
    let mc_raw = text_or_empty(item.get("minecraftVersion"));
    let placeholder = matches!(mc_raw.to_ascii_lowercase().as_str(), "latest-release" | "latest-snapshot" | "latest" | "snapshot");
    let game_type = normalize_loader(&text_or_empty(item.get("gameType")));
    let version = parse_sk_version_id(&text_or_empty(item.get("versionId")));
    let mc = if placeholder { None } else { mc_version_like(&mc_raw).or(version.0) };
    let loader = game_type.or(version.1).map(str::to_string);
    let lv_field = text_or_empty(item.get("loaderVersion"));
    let lv = if lv_field.is_empty() { version.2 } else { Some(lv_field) };
    let dir_field = text_or_empty(item.get("directory"));
    let game_dir = if !dir_field.is_empty() && is_dir(Path::new(&dir_field)) {
        PathBuf::from(dir_field)
    } else {
        root.join("instances").join(&key)
    };
    let meta = json!({ "source": "sklauncher", "skId": if id.is_empty() { Value::Null } else { Value::String(id.clone()) } });
    if !is_dir(&game_dir) {
        let msgs = Msgs::only(format!("Carpeta de instancia no encontrada: {key}"));
        return build_entry(&key, name, &game_dir, Parts::default(), false, &msgs, meta);
    }
    let msgs = Msgs {
        no_mc: format!("Versión de Minecraft indeterminada ({}).", if mc_raw.is_empty() { "ausente" } else { &mc_raw }),
        no_loader: "Loader indeterminado en instances.json (no se elige a ciegas).".into(),
        no_version: "Loader conocido pero sin versión en instances.json.".into(),
    };
    build_entry(&key, name, &game_dir, Parts { mc, loader, lv }, false, &msgs, meta)
}

fn sklauncher_list(root: &Path) -> ExternalListing {
    if !is_dir(root) {
        return fail_listing(root, "Carpeta de SKLauncher no encontrada.");
    }
    let Some(json) = read_json(&root.join("instances.json")) else {
        return fail_listing(root, "instances.json ausente o ilegible.");
    };
    let list = json.get("instances").and_then(Value::as_array).cloned().unwrap_or_default();
    let instances = list.iter().map(|item| sk_entry(item, root)).collect();
    ok_listing(root, instances)
}

// ---- Minecraft oficial (launcher_profiles.json)

/// `lastVersionId` -> (MC, loader, versión del loader). Lo que no encaja con certeza queda sin valor.
fn parse_last_version_id(raw0: &str) -> (Option<String>, Option<&'static str>, Option<String>) {
    let none = (None, None, None);
    let raw = raw0.trim();
    if raw.is_empty() {
        return none;
    }
    let lower = raw.to_ascii_lowercase();
    if matches!(lower.as_str(), "latest-release" | "latest-snapshot" | "latest" | "snapshot") {
        return none;
    }
    for (prefix, loader) in [("fabric-loader-", "fabric"), ("quilt-loader-", "quilt")] {
        if let Some(rest) = lower.strip_prefix(prefix).map(|_| &raw[prefix.len()..]) {
            if let Some((lv, mc)) = split_loader_mc(rest) {
                return (Some(mc), Some(loader), Some(lv));
            }
        }
    }
    // `<mc>-forge[-]<versión>` (la forma `forge<mc>-<versión>` lleva el MC repetido al principio).
    for (p, _) in lower.match_indices("-forge") {
        let pre = &raw[..p];
        // Inicio de la racha de dígitos y puntos: tras el carácter que la corta, sumando su longitud en bytes
        // (puede ser multibyte, p. ej. `é1.20-forge-47.1.0`).
        let run_start = match pre.rfind(|c: char| !(c.is_ascii_digit() || c == '.')) {
            Some(i) => i + pre[i..].chars().next().map_or(1, char::len_utf8),
            None => 0,
        };
        let cand = &pre[run_start..];
        if !is_mc_full(cand) {
            continue;
        }
        let after = &raw[p + "-forge".len()..];
        let after = after.strip_prefix('-').unwrap_or(after);
        if after.is_empty() {
            continue;
        }
        let mut tail = after.trim();
        if let Some(r) = tail.strip_prefix(cand) {
            tail = r.strip_prefix(|c: char| c == '-' || c == '_').unwrap_or(r);
        }
        let tail = tail.trim();
        return (Some(cand.to_string()), Some("forge"), if tail.is_empty() { None } else { Some(tail.to_string()) });
    }
    if let Some(rest) = lower.strip_prefix("neoforge-").map(|_| &raw["neoforge-".len()..]) {
        if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'+')) {
            return (None, Some("neoforge"), Some(rest.to_string()));
        }
    }
    if is_mc_full(raw) && normalize_loader(raw).is_none() {
        return (Some(raw.to_string()), Some("vanilla"), Some(String::new()));
    }
    (None, normalize_loader(raw), None)
}

/// `<loader>-<mc>` al final: separa la versión del loader del MC (el último guion que deja un MC válido).
fn split_loader_mc(rest: &str) -> Option<(String, String)> {
    for (i, _) in rest.rmatch_indices('-') {
        let lv = &rest[..i];
        let mc = &rest[i + 1..];
        let class_ok = lv.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'+'));
        if !lv.is_empty() && class_ok && is_mc_full(mc) {
            return Some((lv.to_string(), mc.to_string()));
        }
    }
    None
}

fn official_list(root: &Path) -> ExternalListing {
    if !is_dir(root) {
        return fail_listing(root, "Carpeta .minecraft no encontrada.");
    }
    let Some(json) = read_json(&root.join("launcher_profiles.json")) else {
        return fail_listing(root, "launcher_profiles.json ausente o ilegible.");
    };
    let profiles = json.get("profiles").and_then(Value::as_object).cloned().unwrap_or_default();
    // Los perfiles sin gameDir comparten la raíz: cada carpeta se mide una sola vez.
    let mut sizes: HashMap<PathBuf, (u64, bool)> = HashMap::new();
    let instances = profiles
        .iter()
        .map(|(profile_id, profile)| {
            let name = match text_of(profile.get("name")) {
                Some(n) => n,
                None => format!("Perfil {}", profile_id.chars().take(8).collect::<String>()),
            };
            let dir_raw = text_or_empty(profile.get("gameDir"));
            let game_dir = if dir_raw.is_empty() { root.to_path_buf() } else { PathBuf::from(&dir_raw) };
            let shared = dir_raw.is_empty() || game_dir.as_path() == root;
            let last = text_or_empty(profile.get("lastVersionId"));
            let (mc, loader, lv) = parse_last_version_id(&last);
            let meta = json!({ "source": "official", "profileId": profile_id });
            if !is_dir(&game_dir) {
                let reason = format!("Carpeta del perfil no encontrada: {}", if dir_raw.is_empty() { "(raíz)" } else { &dir_raw });
                return build_entry(profile_id, name, &game_dir, Parts::default(), false, &Msgs::only(reason), meta);
            }
            let msgs = Msgs {
                no_mc: format!("Versión de Minecraft indeterminada (lastVersionId: {}).", if last.is_empty() { "ausente" } else { &last }),
                no_loader: "Loader indeterminado (no se elige a ciegas).".into(),
                no_version: "Loader conocido pero sin versión en launcher_profiles.json.".into(),
            };
            let parts = Parts { mc, loader: loader.map(str::to_string), lv };
            let mut e = build_entry_sized(profile_id, name, &game_dir, parts, shared, &msgs, meta, &mut |dir| {
                *sizes.entry(dir.to_path_buf()).or_insert_with(|| walk_size(dir, true, Some(MAX_WALK_ENTRIES)))
            });
            // Un icono personalizado es una imagen `data:`; los que trae el launcher (`Dirt`, `Grass`) son solo nombres.
            e.icon = profile.get("icon").and_then(Value::as_str).and_then(icon_data_uri);
            e
        })
        .collect();
    ok_listing(root, instances)
}

// ---------------------------------------------------------------- copia

const SELECTABLE_DIRS: [&str; 5] = ["mods", "config", "resourcepacks", "shaderpacks", "saves"];
const SELECTABLE_FILES: [&str; 2] = ["options.txt", "servers.dat"];

/// Elementos a copiar: (origen, nombre relativo, es carpeta).
type PlanItem = (PathBuf, String, bool);

fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

fn is_real_file(p: &Path) -> bool {
    fs::symlink_metadata(p).map(|m| m.is_file()).unwrap_or(false)
}

/// Nota de lo omitido por ser un enlace simbólico o una unión (no se siguen).
fn link_note(rel: &str) -> String {
    format!("{rel} (enlace o unión, no seguido)")
}

fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

/// Solo lo seleccionado que exista en el origen (sin enlaces simbólicos ni uniones). Lo seleccionado que es
/// un enlace se anota en `skipped`.
fn plan(game_dir: &Path, sel: &ImportSelection, skipped: &mut Vec<String>) -> Vec<PlanItem> {
    let dirs = [sel.mods, sel.config, sel.resourcepacks, sel.shaderpacks, sel.saves];
    let files = [sel.options_txt, sel.servers_dat];
    let mut items = Vec::new();
    for (name, on) in SELECTABLE_DIRS.iter().zip(dirs) {
        let p = game_dir.join(name);
        if !on {
            continue;
        }
        if is_real_dir(&p) {
            items.push((p, name.to_string(), true));
        } else if is_link(&p) {
            skipped.push(link_note(name));
        }
    }
    for (name, on) in SELECTABLE_FILES.iter().zip(files) {
        let p = game_dir.join(name);
        if !on {
            continue;
        }
        if is_real_file(&p) {
            items.push((p, name.to_string(), false));
        } else if is_link(&p) {
            skipped.push(link_note(name));
        }
    }
    items
}

/// Bytes a copiar. Recorre sin tope de entradas (solo metadatos), así el total nunca se subestima.
fn plan_total(items: &[PlanItem]) -> u64 {
    items
        .iter()
        .map(|(src, _, is_dir)| {
            if *is_dir {
                walk_size(src, false, None).0
            } else {
                fs::metadata(src).map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

fn io_err(context: &str, e: std::io::Error) -> KpError {
    KpError::from_io(context, &e)
}

fn copy_file(src: &Path, dst: &Path, cancel: &CancelToken) -> KpResult<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| io_err("No se pudo crear la carpeta de destino", e))?;
    }
    let mut input = fs::File::open(src).map_err(|e| io_err("No se pudo leer el origen", e))?;
    let mut output = fs::File::create(dst).map_err(|e| io_err("No se pudo escribir la copia", e))?;
    let mut buf = vec![0u8; COPY_BUFFER];
    loop {
        cancel.check()?;
        let n = input.read(&mut buf).map_err(|e| io_err("No se pudo leer el origen", e))?;
        if n == 0 {
            break;
        }
        output.write_all(&buf[..n]).map_err(|e| io_err("No se pudo escribir la copia", e))?;
    }
    output.flush().map_err(|e| io_err("No se pudo escribir la copia", e))?;
    Ok(())
}

/// Copia recursiva sin enlaces simbólicos ni uniones. Lo omitido (enlaces, tipos no soportados) se anota en
/// `skipped` con su ruta relativa a la carpeta de juego: `label` es el nombre de la carpeta seleccionada.
/// No excluye nombres: el criterio de caché/logs solo aplica a la raíz de la carpeta de juego (`walk_size`),
/// así el total planificado coincide con lo copiado. `on_file` recibe cada fichero copiado.
fn copy_tree(
    src: &Path,
    dst: &Path,
    label: &str,
    cancel: &CancelToken,
    skipped: &mut Vec<String>,
    on_file: &mut dyn FnMut(&Path, u64) -> KpResult<()>,
) -> KpResult<()> {
    let mut stack = vec![(src.to_path_buf(), dst.to_path_buf(), label.to_string())];
    while let Some((s, d, rel)) = stack.pop() {
        cancel.check()?;
        fs::create_dir_all(&d).map_err(|e| io_err("No se pudo crear la carpeta de destino", e))?;
        let rd = fs::read_dir(&s).map_err(|e| io_err("No se pudo leer el origen", e))?;
        for entry in rd {
            let entry = entry.map_err(|e| io_err("No se pudo leer el origen", e))?;
            cancel.check()?;
            let name = entry.file_name();
            let child = format!("{rel}/{}", name.to_string_lossy());
            let sp = entry.path();
            let dp = d.join(&name);
            let meta = fs::symlink_metadata(&sp).map_err(|e| io_err("No se pudo leer el origen", e))?;
            if meta.file_type().is_symlink() {
                skipped.push(link_note(&child));
            } else if meta.is_dir() {
                stack.push((sp, dp, child));
            } else if meta.is_file() {
                copy_file(&sp, &dp, cancel)?;
                on_file(&sp, meta.len())?;
            } else {
                skipped.push(format!("{child} (tipo no soportado)"));
            }
        }
    }
    Ok(())
}

/// Nombre visible único. El nombre se trunca a `MAX_NAME_CHARS` ANTES de comprobar si está libre, y la
/// comprobación ignora mayúsculas (como el sistema de ficheros de Windows). Si está ocupado, sufijo
/// " (2)", " (3)"... recortando el nombre base para que el conjunto siga dentro del límite. Nunca sobrescribe.
fn unique_name(existing: &[String], base: &str) -> String {
    let clean = base.trim();
    let clean = if clean.is_empty() { "Instancia" } else { clean };
    let taken: Vec<String> = existing.iter().map(|n| n.to_lowercase()).collect();
    let is_taken = |cand: &str| {
        let low = cand.to_lowercase();
        taken.iter().any(|t| *t == low)
    };
    let first: String = clean.chars().take(MAX_NAME_CHARS).collect();
    let first = first.trim_end().to_string();
    if !is_taken(&first) {
        return first;
    }
    let mut n = 2u32;
    loop {
        let suffix = format!(" ({n})");
        let room = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
        let stem: String = clean.chars().take(room).collect();
        let cand = format!("{}{suffix}", stem.trim_end());
        if !is_taken(&cand) {
            return cand;
        }
        n += 1;
    }
}

/// Copia la carpeta de juego de otro launcher a una instancia nueva del store.
/// `progress` recibe las mismas etapas que el original (`copying` y `done`).
pub fn import_copy(
    store: &InstanceStore,
    spec: &ImportSpec,
    game_dir: &Path,
    selection: &ImportSelection,
    progress: &dyn Fn(ExternalProgress),
    cancel: &CancelToken,
) -> KpResult<ImportedInstance> {
    cancel.check()?;
    let invalid = |msg: &str| KpError::new(ErrorCode::InstanceInvalid, msg);
    if !game_dir.is_absolute() || !is_real_dir(game_dir) {
        return Err(invalid("Carpeta de origen no encontrada."));
    }
    let mut skipped: Vec<String> = Vec::new();
    let items = plan(game_dir, selection, &mut skipped);
    if items.is_empty() {
        return Err(invalid("El origen no contiene nada importable (mods, config, saves, options.txt...)."));
    }
    let total = plan_total(&items);
    // Comprobación de espacio antes de copiar (si el sistema lo informa).
    if let Some(free) = free_space_bytes(store.root()) {
        if free < total {
            return Err(KpError::new(ErrorCode::Disk, format!("Espacio libre insuficiente (necesario ~{total} bytes).")));
        }
    }
    let existing: Vec<String> = store.list()?.into_iter().map(|i| i.name).collect();
    let name = unique_name(&existing, &spec.name);
    let preferred = derive_store_id(&name);

    progress(ExternalProgress { stage: "copying".into(), done_bytes: 0, total_bytes: total, current: String::new() });

    let mut copied: u64 = 0;
    let build = |id: &str| Instance {
        id: id.to_string(),
        name: name.clone(),
        mc_version: spec.mc_version.clone(),
        loader: spec.loader,
        loader_version: spec.loader_version.clone(),
        version_id: spec.version_id.clone(),
        created_at: now_ms(),
        memory_mb: spec.memory_mb.clamp(MIN_MEMORY_MB, MAX_MEMORY_MB),
        kind: Some("modpack".into()),
        version_type: Some("release".into()),
        source: spec.source.clone(),
        updated_at: Some(now_ms()),
        ..Default::default()
    };
    let finish = |dir: &Path| -> KpResult<()> {
        let mc_root = dir.join("minecraft");
        for (src, rel, is_dir_item) in &items {
            let dst = mc_root.join(rel);
            if *is_dir_item {
                copy_tree(src, &dst, rel, cancel, &mut skipped, &mut |path, bytes| {
                    copied += bytes;
                    progress(ExternalProgress {
                        stage: "copying".into(),
                        done_bytes: copied,
                        total_bytes: total,
                        current: path.to_string_lossy().into_owned(),
                    });
                    Ok(())
                })?;
            } else {
                cancel.check()?;
                copy_file(src, &dst, cancel)?;
                let bytes = fs::metadata(src).map(|m| m.len()).unwrap_or(0);
                copied += bytes;
                progress(ExternalProgress {
                    stage: "copying".into(),
                    done_bytes: copied,
                    total_bytes: total,
                    current: src.to_string_lossy().into_owned(),
                });
            }
        }
        Ok(())
    };
    let instance = store.adopt_with(&preferred, build, finish)?;
    progress(ExternalProgress { stage: "done".into(), done_bytes: total, total_bytes: total, current: String::new() });
    Ok(ImportedInstance { instance, copied_bytes: copied, skipped })
}
