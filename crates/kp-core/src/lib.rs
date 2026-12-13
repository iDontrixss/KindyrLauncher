//! Orquestación del núcleo: une descargas, Java, motor de Minecraft, Fabric e instancias.
//! No depende de ninguna interfaz: lo usan la CLI y la ventana Tauri por igual.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kp_content::curseforge::{CfInstallPlan, CfManifestMod};
use kp_content::update::{
    CfUpdateAvailable, ModpackRecord, ModpackUpdateReport, PackOrigin, UpdateAvailable, UpdateReport,
};
use kp_content::{plan_install, InstallPlan, InstalledMod};
use kp_curseforge::{CfCategory, CfFilter, CfSearchPage, CurseForgeClient};
use kp_download::{Checksum, DownloadItem, Downloader};
use kp_instance::{AdoptMode, AdoptOptions, AdoptionPlan, AdoptionReport, Instance, InstanceStore, Loader};
use kp_java::JavaRuntime;
use kp_minecraft::{GameExit, GamePaths, ResolvedVersion, VersionRef};
use kp_modrinth::{ModrinthClient, SearchFilter, SearchPage, Version, VersionFile};
use kp_skins::{CurrentSkin, SavedSkin, SkinClient, SkinEndpoints, SkinLibrary, SkinModel};
use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult};

pub mod accounts;
mod cf_embedded;
pub mod gpu;
mod ext_settings;
pub use ext_settings::{terms_accepted_in, terms_not_accepted_error, CURRENT_TERMS_VERSION, TERMS_NOT_ACCEPTED_DETAIL};
mod ext_accounts;
pub mod ext_instances;
pub mod ext_external;
mod ext_content;
mod pack_icon;
pub use ext_content::ModsCheck;
pub mod playlog;

pub use kp_auth;
pub use kp_content;
pub use kp_curseforge;
pub use kp_skins;
pub use kp_forge;
pub use kp_instance;
pub use kp_java;
pub use kp_minecraft;
pub use kp_modrinth;
pub use kp_secrets;
pub use kp_types;

/// Cuántos packs descargados (`.mrpack`/zip) se conservan en `store/meta/packs` (los más recientes).
const KEEP_PACKS: usize = 5;
/// Antigüedad mínima de un temporal huérfano de `atomic_write` para barrerlo al iniciar.
const STALE_TMP_AGE: Duration = Duration::from_secs(3600);

/// Ejecuta trabajo síncrono pesado (E/S de disco, `java -version`, extracción de natives) en un hilo bloqueante
/// de tokio para no ocupar los hilos del runtime, que atienden también los comandos de la interfaz.
pub(crate) async fn run_blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> KpResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| KpError::new(ErrorCode::Unknown, "Una tarea interna del launcher se interrumpió.").with_detail(e.to_string()))
}

/// Barre los temporales huérfanos de `atomic_write` (restos de un cierre brusco) de las carpetas donde hay
/// escrituras atómicas: la raíz, `store/meta` y la carpeta de cada instancia. Mejor esfuerzo.
fn sweep_stale_temp_files(root: &Path) {
    use kp_types::atomic::sweep_stale_tmp;
    sweep_stale_tmp(root, STALE_TMP_AGE);
    sweep_stale_tmp(&root.join("store").join("meta"), STALE_TMP_AGE);
    if let Ok(entries) = std::fs::read_dir(root.join("instances")) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                sweep_stale_tmp(&entry.path(), STALE_TMP_AGE);
            }
        }
    }
}

/// Conserva solo los `KEEP_PACKS` packs más recientes de `dir` (con sus `.origin.json`); `protect` (el pack
/// recién descargado) nunca se borra. Mejor esfuerzo.
fn prune_packs(dir: &Path, protect: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut packs: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && !e.file_name().to_string_lossy().ends_with(".origin.json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    packs.sort_by_key(|b| std::cmp::Reverse(b.0));
    for (_, path) in packs.into_iter().skip(KEEP_PACKS) {
        if path == protect {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            let _ = std::fs::remove_file(origin_sidecar(&path));
        }
    }
}

/// Variable de entorno con la clave de la API de CurseForge (si no se llamó a `set_curseforge_key`).
pub const CURSEFORGE_KEY_ENV: &str = "KINDYR_CURSEFORGE_KEY";
/// Concurrencia al resolver y descargar los mods de un modpack de CurseForge.
const CF_PACK_CONCURRENCY: usize = 8;
/// Tope de un `.png` de skin leído de disco (el de kp-skins).
const MAX_SKIN_FILE_BYTES: u64 = kp_skins::MAX_SKIN_BYTES as u64;

/// Archivo `.mrpack` utilizable: extensión correcta y nombre seguro.
fn is_mrpack(file: &VersionFile) -> bool {
    file.filename.to_ascii_lowercase().ends_with(".mrpack") && kp_content::is_safe_filename(&file.filename)
}

/// Resultado de instalar un mod: el plan aplicado y los mods que se han añadido.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInstall {
    pub plan: InstallPlan,
    pub installed: Vec<InstalledMod>,
}

/// Loader de la instancia con el nombre que usa Modrinth. Las instancias vanilla no admiten mods.
fn mod_loader_of(instance: &Instance) -> KpResult<&'static str> {
    match instance.loader {
        Loader::Vanilla => Err(KpError::new(ErrorCode::InstanceInvalid, "la instancia no tiene loader")),
        Loader::Fabric => Ok("fabric"),
        Loader::Quilt => Ok("quilt"),
        Loader::Forge => Ok("forge"),
        Loader::Neoforge => Ok("neoforge"),
    }
}

/// Añade al plan los avisos de rango de los archivos recién instalados (van en `plan.notes`, que ve la UI).
/// Un fallo al leer el manifiesto no bloquea la instalación.
async fn add_range_warnings(plan: &mut Vec<String>, game_dir: &std::path::Path, installed: &[String]) {
    if installed.is_empty() {
        return;
    }
    if let Ok(warnings) = kp_content::presence::range_warnings_async(game_dir, installed).await {
        plan.extend(warnings);
    }
}

/// Resultado de instalar un mod de CurseForge.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CfModInstall {
    pub plan: CfInstallPlan,
    pub installed: Vec<CfManifestMod>,
}

/// Actualizaciones de mods disponibles, por proveedor.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdates {
    pub modrinth: Vec<UpdateAvailable>,
    pub curseforge: Vec<CfUpdateAvailable>,
    /// Avisos no fatales (p. ej. mods de CurseForge omitidos por falta de clave).
    pub warnings: Vec<String>,
}

/// Nombre del loader de la instancia tal como lo escriben los modpacks (incluye "vanilla").
fn loader_name(instance: &Instance) -> &'static str {
    match instance.loader {
        Loader::Vanilla => "vanilla",
        Loader::Fabric => "fabric",
        Loader::Quilt => "quilt",
        Loader::Forge => "forge",
        Loader::Neoforge => "neoforge",
    }
}

/// Loader a instalar según el nombre y la versión que declara un modpack.
fn loader_choice(loader: &str, version: Option<String>) -> KpResult<LoaderChoice> {
    Ok(match loader {
        "vanilla" => LoaderChoice::Vanilla,
        "fabric" => LoaderChoice::Fabric(version),
        "quilt" => LoaderChoice::Quilt(version),
        "forge" => LoaderChoice::Forge(version),
        "neoforge" => LoaderChoice::NeoForge(version),
        other => return Err(KpError::new(ErrorCode::InvalidMetadata, format!("Loader no soportado: {other}"))),
    })
}

/// Argumentos de JVM extra de una instancia: solo `-X…` y `-D…` (como `splitLaunchArgs` de Kindyr);
/// el resto se descarta. Los `-Xms`/`-Xmx` se ignoran: la memoria sale de los campos de la instancia.
fn extra_jvm_args(raw: &str) -> Vec<String> {
    raw.split_whitespace()
        .filter(|a| (a.starts_with("-X") || a.starts_with("-D")) && !a.starts_with("-Xms") && !a.starts_with("-Xmx"))
        .map(str::to_string)
        .collect()
}

/// Origen de un modpack guardado junto al `.mrpack` descargado (`<archivo>.origin.json`).
fn origin_sidecar(pack: &Path) -> PathBuf {
    let mut name = pack.as_os_str().to_owned();
    name.push(".origin.json");
    PathBuf::from(name)
}

fn read_origin_sidecar(pack: &Path) -> Option<PackOrigin> {
    serde_json::from_slice(&std::fs::read(origin_sidecar(pack)).ok()?).ok()
}

/// Qué loader instalar al crear una instancia.
#[derive(Debug, Clone)]
pub enum LoaderChoice {
    Vanilla,
    /// `None` = la versión estable recomendada.
    Fabric(Option<String>),
    Quilt(Option<String>),
    Forge(Option<String>),
    NeoForge(Option<String>),
}

pub struct Core {
    pub root: PathBuf,
    pub paths: GamePaths,
    pub instances: InstanceStore,
    pub dl: Downloader,
    /// Cliente de la API de Modrinth (búsqueda y dependencias de mods).
    pub modrinth: ModrinthClient,
    /// Carpeta con runtimes de Java gestionados por el launcher (opcional).
    pub managed_java: Option<PathBuf>,
    /// Cuentas de Minecraft (mismo almacén `<root>/accounts.dat` que usa la ventana). Da el token para las skins.
    pub accounts: accounts::AccountManager,
    /// Cliente de skins de Minecraft Services.
    pub skins: SkinClient,
    /// Biblioteca local de skins: `<root>/skins`.
    pub skin_library: SkinLibrary,
    /// Clave de CurseForge puesta con `set_curseforge_key`; nunca se registra ni se serializa.
    curseforge_key: Mutex<Option<String>>,
    /// Cliente de CurseForge ya creado y la clave con la que se hizo: se reutiliza entre llamadas para conservar
    /// sus conexiones abiertas y sus cachés (uno nuevo por llamada repetía el saludo TLS y todas las consultas).
    curseforge_client_cache: Mutex<Option<(String, Arc<CurseForgeClient>)>>,
    /// Valor ofuscado de la clave embebida (`KINDYR_CF_EMBEDDED_K`, fijado por la app); se descifra perezosamente.
    embedded_curseforge_k: Mutex<Option<&'static str>>,
    /// URL base alternativa para las listas y perfiles de Fabric/Quilt (un espejo o un servidor de pruebas). `None` =
    /// los servidores oficiales.
    pub loader_meta_base: Option<String>,
}

fn log(sink: &dyn EventSink, message: impl Into<String>) {
    sink.emit(Event::Log { level: "info".into(), message: message.into() });
}

impl Core {
    /// `root` contiene el almacén compartido (`store/`) y las instancias (`instances/`).
    pub fn new(root: impl Into<PathBuf>, managed_java: Option<PathBuf>, concurrency: usize) -> KpResult<Self> {
        // Siempre absoluta: el juego se lanza con otra carpeta de trabajo y las rutas del classpath deben seguir valiendo.
        let root: PathBuf = root.into();
        let root = std::path::absolute(&root).map_err(|e| KpError::from_io("Ruta de datos inválida", &e))?;
        std::fs::create_dir_all(&root).map_err(|e| KpError::from_io("No se pudo crear la carpeta de datos", &e))?;
        sweep_stale_temp_files(&root);
        // Sin carpeta indicada, los runtimes descargados van a <root>/runtime (se crea solo al descargar).
        let managed_java = Some(managed_java.unwrap_or_else(|| root.join("runtime")));
        Ok(Self {
            paths: GamePaths::new(root.join("store")),
            instances: InstanceStore::new(root.clone()),
            dl: Downloader::new(concurrency)?,
            modrinth: ModrinthClient::new(),
            managed_java,
            accounts: accounts::AccountManager::new(&root, kp_auth::AuthEndpoints::default())?,
            skins: SkinClient::new(SkinEndpoints::default())?,
            skin_library: SkinLibrary::new(root.join("skins")),
            curseforge_key: Mutex::new(None),
            curseforge_client_cache: Mutex::new(None),
            embedded_curseforge_k: Mutex::new(None),
            loader_meta_base: None,
            root,
        })
    }

    /// Fija la clave de la API de CurseForge para esta sesión. Sin llamarla se usa la variable
    /// de entorno `KINDYR_CURSEFORGE_KEY`. Una clave vacía la borra.
    pub fn set_curseforge_key(&self, key: String) {
        let key = key.trim().to_string();
        *self.curseforge_key.lock().unwrap_or_else(|e| e.into_inner()) = (!key.is_empty()).then_some(key);
    }

    /// Fija el valor ofuscado de la clave de CurseForge embebida en el build (base64 + ofuscación de Kindyr).
    /// Cadena vacía = sin clave embebida. No se descifra aquí: solo al necesitar el cliente.
    pub fn set_embedded_curseforge_key_obfuscated(&self, k: &'static str) {
        *self.embedded_curseforge_k.lock().unwrap_or_else(|e| e.into_inner()) = (!k.is_empty()).then_some(k);
    }

    /// Descifra la clave embebida (si la hay). Sin registrar nada; el resultado no se guarda.
    fn embedded_curseforge_key(&self) -> Option<String> {
        let k = *self.embedded_curseforge_k.lock().unwrap_or_else(|e| e.into_inner());
        k.and_then(cf_embedded::decode_obfuscated)
    }

    /// ¿Hay una clave de CurseForge disponible (fijada, en el entorno o embebida)? No crea el cliente TLS.
    pub fn has_curseforge_key(&self) -> bool {
        self.curseforge_key_value().is_some()
    }

    /// Clave de CurseForge en uso. Prioridad: clave del usuario, variable de entorno, clave embebida.
    fn curseforge_key_value(&self) -> Option<String> {
        self.curseforge_key
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .or_else(|| std::env::var(CURSEFORGE_KEY_ENV).ok())
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .or_else(|| self.embedded_curseforge_key())
    }

    /// Cliente de CurseForge. Prioridad: clave del usuario, variable de entorno, clave embebida. Sin clave: error `Auth`.
    fn curseforge_client(&self) -> KpResult<Arc<CurseForgeClient>> {
        let key = self.curseforge_key_value();
        let Some(key) = key else {
            return Err(KpError::new(
                ErrorCode::Auth,
                format!("Falta la clave de CurseForge: configúrala en el launcher o con la variable {CURSEFORGE_KEY_ENV}."),
            ));
        };
        let mut cached = self.curseforge_client_cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((k, client)) = cached.as_ref() {
            if *k == key {
                return Ok(client.clone());
            }
        }
        let client = Arc::new(CurseForgeClient::new(key.clone())?);
        *cached = Some((key, client.clone()));
        Ok(client)
    }

    pub fn detect_java(&self) -> Vec<JavaRuntime> {
        kp_java::detect(self.managed_java.as_deref())
    }

    pub async fn list_versions(&self) -> KpResult<Vec<VersionRef>> {
        kp_minecraft::list_versions(&self.dl, &self.paths).await
    }

    /// Instala la versión (y Fabric si se pide) y solo al final registra la instancia:
    /// si algo falla o se cancela, no queda una instancia a medias, y lo ya descargado
    /// se reaprovecha en el siguiente intento.
    pub async fn create_instance(
        &self,
        name: &str,
        mc_version: &str,
        loader: LoaderChoice,
        memory_mb: u32,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Instance> {
        self.create_instance_report(name, mc_version, loader, memory_mb, sink, cancel).await.map(|(instance, _)| instance)
    }

    /// Igual que `create_instance`, y además devuelve los avisos de las dependencias base (Fabric API / QSL)
    /// que no se pudieron instalar. La instancia se crea igual aunque falten.
    pub async fn create_instance_report(
        &self,
        name: &str,
        mc_version: &str,
        loader: LoaderChoice,
        memory_mb: u32,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<(Instance, Vec<String>)> {
        self.create_instance_report_opts(name, mc_version, loader, memory_mb, None, sink, cancel).await
    }

    /// Como `create_instance_report`, con `install_base_deps` por creación: `Some(v)` prevalece sobre el ajuste
    /// global `autoInstallBaseDeps`; `None` usa el ajuste global.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_instance_report_opts(
        &self,
        name: &str,
        mc_version: &str,
        loader: LoaderChoice,
        memory_mb: u32,
        install_base_deps: Option<bool>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<(Instance, Vec<String>)> {
        let (kind, loader_version, version_id) = self.install_loader_version(mc_version, &loader, sink, cancel).await?;
        let instance = self.instances.create(name, mc_version, kind, loader_version.as_deref(), &version_id, memory_mb)?;
        log(sink, format!("Instancia creada: {}", instance.id));
        let warnings = self.install_base_dependencies_with(&instance, sink, cancel, install_base_deps).await;
        Ok((instance, warnings))
    }

    /// Crea la instancia de un modpack. Nunca instala Fabric API / QSL aparte: el modpack trae las suyas, con la
    /// versión que sus demás mods necesitan, y una segunda copia dejaría dos jars con el mismo id de mod
    /// (Fabric no arranca con mods duplicados). Da igual el ajuste global `autoInstallBaseDeps`.
    async fn create_pack_instance(
        &self,
        name: &str,
        mc_version: &str,
        loader: LoaderChoice,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Instance> {
        self.create_instance_report_opts(name, mc_version, loader, ext_instances::default_memory_mb(), Some(false), sink, cancel)
            .await
            .map(|(instance, _)| instance)
    }

    /// Descarga el perfil de versión de Fabric o Quilt (el JSON, no el juego ni sus librerías) y devuelve su id.
    /// `requested` = versión del loader; `None` = la estable recomendada. Usa `loader_meta_base` si está fijada.
    pub(crate) async fn install_mod_loader_profile(&self, loader: &str, mc_version: &str, requested: Option<&str>) -> KpResult<String> {
        let (versions_dir, meta_dir) = (self.paths.versions_dir(), self.paths.meta_dir());
        match (loader, &self.loader_meta_base) {
            ("fabric", Some(base)) => kp_instance::install_fabric_profile_from(&self.dl, &versions_dir, &meta_dir, mc_version, requested, base).await,
            ("fabric", None) => kp_instance::install_fabric_profile(&self.dl, &versions_dir, &meta_dir, mc_version, requested).await,
            ("quilt", Some(base)) => kp_instance::install_quilt_profile_from(&self.dl, &versions_dir, &meta_dir, mc_version, requested, base).await,
            ("quilt", None) => kp_instance::install_quilt_profile(&self.dl, &versions_dir, &meta_dir, mc_version, requested).await,
            _ => Err(KpError::new(ErrorCode::InstanceInvalid, "Este loader no tiene perfil que descargar.")),
        }
    }

    /// Instala la versión de Minecraft y el loader pedido (perfil de Fabric/Quilt o instalador de Forge/NeoForge)
    /// sin registrar ninguna instancia. Devuelve `(loader, versión del loader, id de versión)`. Lo usan la creación
    /// de instancias y el cambio de versión de una instancia existente.
    pub(crate) async fn install_loader_version(
        &self,
        mc_version: &str,
        loader: &LoaderChoice,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<(Loader, Option<String>, String)> {
        cancel.check()?;
        let (kind, loader_version, version_id) = match loader {
            LoaderChoice::Vanilla => (Loader::Vanilla, None, mc_version.to_string()),
            LoaderChoice::Fabric(requested) => {
                sink.emit(Event::StageStarted { stage: "fabric".into() });
                let id = self.install_mod_loader_profile("fabric", mc_version, requested.as_deref()).await?;
                sink.emit(Event::StageFinished { stage: "fabric".into() });
                log(sink, format!("Perfil de Fabric instalado: {id}"));
                // El id del perfil tiene la forma fabric-loader-<loader>-<mc>; se guarda la versión pedida o la deducida.
                let deduced = requested.clone().or_else(|| {
                    id.strip_prefix("fabric-loader-").and_then(|rest| rest.strip_suffix(&format!("-{mc_version}"))).map(str::to_string)
                });
                (Loader::Fabric, deduced, id)
            }
            LoaderChoice::Quilt(requested) => {
                sink.emit(Event::StageStarted { stage: "quilt".into() });
                let id = self.install_mod_loader_profile("quilt", mc_version, requested.as_deref()).await?;
                sink.emit(Event::StageFinished { stage: "quilt".into() });
                log(sink, format!("Perfil de Quilt instalado: {id}"));
                let deduced = requested.clone().or_else(|| {
                    id.strip_prefix("quilt-loader-").and_then(|rest| rest.strip_suffix(&format!("-{mc_version}"))).map(str::to_string)
                });
                (Loader::Quilt, deduced, id)
            }
            LoaderChoice::Forge(requested) | LoaderChoice::NeoForge(requested) => {
                let (forge_kind, kind) = match loader {
                    LoaderChoice::Forge(_) => (kp_forge::ForgeKind::Forge, Loader::Forge),
                    _ => (kp_forge::ForgeKind::NeoForge, Loader::Neoforge),
                };
                // El instalador oficial necesita el juego base ya instalado y un Java adecuado para esa versión.
                kp_minecraft::install_version(&self.dl, &self.paths, mc_version, sink, cancel).await?;
                cancel.check()?;
                let vanilla = kp_minecraft::resolve_version(&self.paths, mc_version)?;
                let java = self.ensure_java(&vanilla, sink, cancel).await?;
                // Sin versión pedida: la recomendada (Forge) o la más nueva estable (NeoForge), ver `kp_forge::pick_default_version`.
                let version = match requested {
                    Some(v) => v.clone(),
                    None => kp_forge::default_loader_version(&self.dl, &self.paths.root, forge_kind, mc_version)
                        .await?
                        .ok_or_else(|| KpError::new(ErrorCode::InvalidMetadata, format!("No hay versiones de {forge_kind:?} para Minecraft {mc_version}.")))?,
                };
                log(sink, format!("Instalando {forge_kind:?} {version} con Java {}", java.major));
                let id = kp_forge::install(&self.dl, &self.paths.root, &java.executable, forge_kind, mc_version, Some(&version), sink, cancel).await?;
                (kind, Some(version), id)
            }
        };
        cancel.check()?;
        kp_minecraft::install_version(&self.dl, &self.paths, &version_id, sink, cancel).await?;
        cancel.check()?;
        Ok((kind, loader_version, version_id))
    }

    /// Deja la instancia lista para lanzar. Primero intenta resolver sin red; solo si
    /// falta algo recurre a la instalación (que necesita conexión). Así una instancia
    /// completa se puede lanzar sin internet. Leer los JSON de versión y comprobar los archivos es E/S síncrona:
    /// va a un hilo bloqueante.
    pub async fn prepare(&self, instance_id: &str, sink: &dyn EventSink, cancel: &CancelToken) -> KpResult<ResolvedVersion> {
        let instance = self.instances.get(instance_id)?;
        let (paths, version_id) = (self.paths.clone(), instance.version_id.clone());
        let quick = run_blocking(move || match kp_minecraft::resolve_version(&paths, &version_id) {
            Ok(resolved) if kp_minecraft::missing_files(&paths, &resolved).is_empty() => Some(Ok(resolved)),
            Ok(_) => Some(Err(())),
            Err(_) => None,
        })
        .await?;
        match quick {
            Some(Ok(resolved)) => return Ok(resolved),
            Some(Err(())) => log(sink, "Faltan archivos de la versión; se reparan."),
            None => {}
        }
        kp_minecraft::install_version(&self.dl, &self.paths, &instance.version_id, sink, cancel).await?;
        let (paths, version_id) = (self.paths.clone(), instance.version_id.clone());
        let (resolved, missing) = run_blocking(move || {
            let resolved = kp_minecraft::resolve_version(&paths, &version_id)?;
            let missing = kp_minecraft::missing_files(&paths, &resolved);
            KpResult::Ok((resolved, missing))
        })
        .await??;
        if let Some(first) = missing.first() {
            return Err(KpError::new(ErrorCode::InstanceInvalid, "La instalación quedó incompleta.")
                .with_detail(format!("{} archivos faltan; el primero: {}", missing.len(), first.display())));
        }
        Ok(resolved)
    }

    /// Elige el Java que pide la versión (campo `javaVersion` del metadato de Mojang).
    pub fn select_java(&self, resolved: &ResolvedVersion) -> KpResult<JavaRuntime> {
        // Las versiones sin el campo son anteriores a 1.17 y usan Java 8.
        let required = resolved.java_major.unwrap_or(8);
        kp_java::select(&self.detect_java(), required)
    }

    /// Como `select_java`, en un hilo bloqueante (la detección recorre el PATH y carpetas del sistema y puede
    /// ejecutar `java -version`).
    async fn select_java_blocking(&self, resolved: &ResolvedVersion) -> KpResult<JavaRuntime> {
        let required = resolved.java_major.unwrap_or(8);
        let managed = self.managed_java.clone();
        run_blocking(move || kp_java::select(&kp_java::detect(managed.as_deref()), required)).await?
    }

    /// Como `select_java`, pero si no hay ningún runtime del major requerido lo descarga
    /// (Temurin, verificado) a la carpeta gestionada y lo devuelve.
    pub async fn ensure_java(&self, resolved: &ResolvedVersion, sink: &dyn EventSink, cancel: &CancelToken) -> KpResult<JavaRuntime> {
        match self.select_java_blocking(resolved).await {
            Ok(runtime) => Ok(runtime),
            Err(e) if e.code == ErrorCode::JavaMissing => {
                let major = resolved.java_major.unwrap_or(8);
                let managed = self.managed_java.clone().unwrap_or_else(|| self.root.join("runtime"));
                log(sink, format!("Java {major} no encontrado; se descarga en {}", managed.display()));
                kp_java::ensure_runtime(&self.dl, &managed, major, sink, cancel).await
            }
            Err(e) => Err(e),
        }
    }

    /// Lanza una instancia con una cuenta offline.
    #[allow(clippy::too_many_arguments)]
    pub async fn launch(
        &self,
        instance_id: &str,
        username: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
        stop_when: Option<&str>,
        grace: Duration,
    ) -> KpResult<GameExit> {
        self.launch_as(instance_id, username, None, sink, cancel, stop_when, grace).await
    }

    /// Lanza con una cuenta en línea si se pasa `auth`; si no, con una cuenta offline llamada `username`.
    /// Único camino de lanzamiento: valida RAM, Java y argumentos con `plan_launch` (KL-05/KL-06) y delega en
    /// `launch_planned`, con los valores de la instancia y los ajustes globales (petición vacía).
    #[allow(clippy::too_many_arguments)]
    pub async fn launch_as(
        &self,
        instance_id: &str,
        username: &str,
        auth: Option<&kp_minecraft::OnlineAuth>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
        stop_when: Option<&str>,
        grace: Duration,
    ) -> KpResult<GameExit> {
        let plan = self.plan_launch(instance_id, &ext_instances::LaunchRequest::default())?;
        self.launch_planned(instance_id, username, auth, &plan, sink, cancel, stop_when, grace, None).await
    }

    /// Carpeta de juego de una instancia con loader, para operar sobre sus mods.
    fn mod_context(&self, instance_id: &str) -> KpResult<(Instance, PathBuf, &'static str)> {
        let instance = self.instances.get(instance_id)?;
        let loader = mod_loader_of(&instance)?;
        let game_dir = self.instances.game_dir(instance_id)?;
        Ok((instance, game_dir, loader))
    }

    /// Busca mods compatibles con la versión de Minecraft y el loader de la instancia.
    pub async fn mod_search(&self, query: &str, instance_id: &str, limit: u32) -> KpResult<SearchPage> {
        let (instance, _, loader) = self.mod_context(instance_id)?;
        let filter = SearchFilter {
            project_type: Some("mod".to_string()),
            game_version: Some(instance.mc_version.clone()),
            loader: Some(loader.to_string()),
        };
        self.modrinth.search(&self.dl, query, &filter, limit, 0).await
    }

    /// Calcula qué se instalaría para un proyecto (y sus dependencias). No descarga nada.
    pub async fn mod_plan(&self, instance_id: &str, project: &str) -> KpResult<InstallPlan> {
        let (instance, game_dir, loader) = self.mod_context(instance_id)?;
        plan_install(&self.modrinth, &self.dl, &game_dir, &instance.mc_version, loader, project).await
    }

    /// Plan + descarga del proyecto y sus dependencias obligatorias.
    pub async fn mod_install(
        &self,
        instance_id: &str,
        project: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<ModInstall> {
        cancel.check()?;
        let (instance, game_dir, loader) = self.mod_context(instance_id)?;
        log(sink, format!("Resolviendo dependencias de {project}"));
        // Resolver y reservar va en serie por instancia; las descargas, en paralelo con las de otras instalaciones.
        let done = kp_content::install_gated(
            &self.modrinth,
            &self.dl,
            &game_dir,
            &instance.mc_version,
            loader,
            &[(project.to_string(), None)],
            false,
            true,
            &std::collections::HashSet::new(),
            sink,
            cancel,
        )
        .await?;
        let (mut plan, installed) = (done.plan, done.installed);
        log(sink, format!("{} mod(s) instalados en {}", installed.len(), instance_id));
        let files: Vec<String> = installed.iter().map(|m| m.filename.clone()).collect();
        add_range_warnings(&mut plan.notes, &game_dir, &files).await;
        Ok(ModInstall { plan, installed })
    }

    /// Mods instalados en la instancia según su manifiesto.
    pub fn mods(&self, instance_id: &str) -> KpResult<Vec<InstalledMod>> {
        let (_, game_dir, _) = self.mod_context(instance_id)?;
        kp_content::list_installed(&game_dir)
    }

    /// Quita un mod y, si procede, las dependencias que se instalaron solo por él.
    pub fn mod_remove(&self, instance_id: &str, project_id: &str) -> KpResult<Vec<String>> {
        let (_, game_dir, _) = self.mod_context(instance_id)?;
        kp_content::remove(&game_dir, project_id)
    }

    /// Descarga el `.mrpack` del proyecto de Modrinth a `<root>/store/meta/packs/`.
    /// Si se pasa `version_id`, descarga esa versión concreta (y ignora `mc_version`); si no, toma
    /// la más nueva de la versión de Minecraft indicada (si se pasa), prefiriendo versiones release.
    /// Deja junto al archivo el origen (proyecto y versión) para que `import_mrpack` lo registre.
    pub async fn download_modpack(
        &self,
        project_slug: &str,
        mc_version: Option<&str>,
        version_id: Option<&str>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<PathBuf> {
        Ok(self.fetch_modpack(project_slug, mc_version, version_id, sink, cancel).await?.0)
    }

    /// Como `download_modpack`, pero devuelve también el origen del pack descargado.
    async fn fetch_modpack(
        &self,
        project_slug: &str,
        mc_version: Option<&str>,
        version_id: Option<&str>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<(PathBuf, PackOrigin)> {
        cancel.check()?;
        let pinned = version_id.map(str::trim).filter(|s| !s.is_empty());
        let picked: Version = if let Some(vid) = pinned {
            let v = self.modrinth.version(&self.dl, vid).await?;
            if !v.files.iter().any(is_mrpack) {
                return Err(KpError::new(ErrorCode::InvalidMetadata, "La versión elegida no tiene un .mrpack"));
            }
            v
        } else {
            let versions: Vec<Version> = self.modrinth.versions(&self.dl, project_slug, mc_version, None).await?;
            let mut candidates: Vec<&Version> = versions.iter().filter(|v| v.files.iter().any(is_mrpack)).collect();
            // sort_by_key es estable: dentro de cada grupo se mantiene el orden de la API (más nueva primero).
            candidates.sort_by_key(|v| v.version_type != "release");
            let Some(first) = candidates.first() else {
                return Err(KpError::new(
                    ErrorCode::InvalidMetadata,
                    format!("'{project_slug}' no tiene ningún .mrpack para {}", mc_version.unwrap_or("ninguna versión de Minecraft")),
                ));
            };
            (*first).clone()
        };
        let version = &picked;
        let Some(file) = version.files.iter().find(|f| f.primary && is_mrpack(f)).or_else(|| version.files.iter().find(|f| is_mrpack(f))) else {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "La versión elegida no tiene un .mrpack"));
        };
        if !kp_content::mrpack::is_allowed_download_url(&file.url) {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "La URL del modpack no es de un dominio permitido")
                .with_detail(file.url.clone()));
        }
        let sha1 = file.sha1.to_ascii_lowercase();
        let dest = self.paths.meta_dir().join("packs").join(&file.filename);
        let item = DownloadItem {
            url: file.url.clone(),
            dest: dest.clone(),
            checksum: (!sha1.is_empty()).then_some(Checksum::Sha1(sha1)),
            size: (file.size > 0).then_some(file.size),
        };
        self.dl.fetch_one(&item, "modpack", sink, cancel).await?;
        log(sink, format!("Modpack descargado: {}", dest.display()));
        let origin = PackOrigin { project_id: version.project_id.clone(), version_id: version.id.clone() };
        // El sidecar es best effort: sin él la instalación funciona, solo que sin origen para actualizar.
        if let Ok(json) = serde_json::to_vec(&origin) {
            let _ = kp_types::atomic::atomic_write(&origin_sidecar(&dest), &json);
        }
        prune_packs(&self.paths.meta_dir().join("packs"), &dest);
        Ok((dest, origin))
    }

    /// Importa un `.mrpack` como instancia nueva: crea la instancia con el loader y la versión del
    /// pack, instala sus archivos y overrides, y si esa instalación falla borra la instancia.
    pub async fn import_mrpack(
        &self,
        path: &Path,
        name: Option<&str>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Instance> {
        cancel.check()?;
        let info = kp_content::mrpack::inspect(path)?;
        let name: String = name.map(str::to_string).unwrap_or_else(|| info.name.clone()).chars().take(64).collect();
        let choice = loader_choice(&info.loader, info.loader_version.clone())?;
        log(
            sink,
            format!("Modpack '{}': Minecraft {} con {}, {} archivos", info.name, info.mc_version, info.loader, info.files),
        );
        let instance = self.create_pack_instance(&name, &info.mc_version, choice, sink, cancel).await?;
        let game_dir = self.instances.game_dir(&instance.id)?;
        match kp_content::mrpack::install_into(&self.dl, path, &game_dir, sink, cancel).await {
            Ok(_) => {
                log(sink, format!("Modpack instalado en {}", instance.id));
                // Registro del pack (origen + archivos) para poder actualizarlo después. Es opcional:
                // si falla, la instancia sigue siendo válida.
                let origin = read_origin_sidecar(path);
                match kp_content::update::modpack_record_from_pack(path, origin.as_ref()) {
                    Ok(record) => {
                        if let Err(e) = kp_content::update::write_modpack_record(&game_dir, &record) {
                            log(sink, format!("No se pudo guardar el registro del modpack: {}", e.message));
                        }
                    }
                    Err(e) => log(sink, format!("No se pudo preparar el registro del modpack: {}", e.message)),
                }
                // La foto del modpack es lo último y es opcional (sin red o sin proyecto reconocido la instancia queda
                // con el icono por defecto). Un pack bajado desde Descubrir trae su proyecto en el origen; uno que el
                // usuario subió a mano se reconoce por su hash en Modrinth.
                let project = match &origin {
                    Some(o) => Some(o.project_id.clone()),
                    None => self.modrinth_project_of_pack(path).await,
                };
                let instance = match project {
                    Some(project) => self.with_modrinth_icon(instance, &project, sink, cancel).await,
                    None => instance,
                };
                Ok(instance)
            }
            Err(e) => {
                let _ = self.instances.delete(&instance.id);
                Err(e)
            }
        }
    }

    // ------------------------------------------------------------------ CurseForge

    /// Busca mods de CurseForge compatibles con la versión de Minecraft y el loader de la instancia.
    pub async fn cf_search(&self, query: &str, instance_id: &str, limit: u32) -> KpResult<CfSearchPage> {
        let (instance, _, loader) = self.mod_context(instance_id)?;
        let filter = CfFilter {
            class: Some("mod".to_string()),
            game_version: Some(instance.mc_version.clone()),
            loader: Some(loader.to_string()),
            ..CfFilter::default()
        };
        self.curseforge_client()?.search_page(query, &filter, limit, 0).await
    }

    /// Búsqueda libre en CurseForge (cualquier clase, p. ej. `modpack`), con varias categorías
    /// opcionales y desplazamiento. No necesita instancia.
    pub async fn cf_search_with(
        &self,
        query: &str,
        filter: &CfFilter,
        category_ids: &[u32],
        limit: u32,
        offset: u32,
    ) -> KpResult<CfSearchPage> {
        self.curseforge_client()?.search_categories(query, filter, category_ids, limit, offset).await
    }

    /// Categorías oficiales de Minecraft en CurseForge.
    pub async fn cf_categories(&self) -> KpResult<Vec<CfCategory>> {
        self.curseforge_client()?.categories().await
    }

    /// Plan + descarga de un mod de CurseForge y sus dependencias obligatorias.
    pub async fn cf_install(
        &self,
        instance_id: &str,
        mod_id: u64,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<CfModInstall> {
        cancel.check()?;
        let (instance, game_dir, loader) = self.mod_context(instance_id)?;
        let client = self.curseforge_client()?;
        log(sink, format!("Resolviendo dependencias de CurseForge {mod_id}"));
        let done = kp_content::curseforge::install_gated(&client, &self.dl, &game_dir, &instance.mc_version, loader, mod_id, sink, cancel).await?;
        let (mut plan, installed) = (done.plan, done.installed);
        log(sink, format!("{} mod(s) de CurseForge instalados en {}", installed.len(), instance_id));
        let files: Vec<String> = installed.iter().map(|m| m.filename.clone()).collect();
        add_range_warnings(&mut plan.notes, &game_dir, &files).await;
        Ok(CfModInstall { plan, installed })
    }

    /// Quita un mod de CurseForge (y las dependencias que solo él necesitaba).
    pub fn cf_remove(&self, instance_id: &str, project_id: &str) -> KpResult<Vec<String>> {
        let (_, game_dir, _) = self.mod_context(instance_id)?;
        kp_content::curseforge::remove(&game_dir, project_id)
    }

    /// Descarga un modpack de CurseForge (`file_id` o, si es `None`, el archivo más nuevo descargable)
    /// y lo instala como instancia nueva. Guarda el origen (`PackOrigin`) en el registro del modpack.
    pub async fn cf_install_modpack(
        &self,
        mod_id: u64,
        file_id: Option<u64>,
        name: Option<&str>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Instance> {
        cancel.check()?;
        let client = self.curseforge_client()?;
        let file = match file_id {
            Some(id) => client.file(mod_id, id).await?,
            None => {
                let files = client.files(mod_id, None, None).await?;
                kp_curseforge::pick_primary_file(&files)?.clone()
            }
        };
        let url = file.downloadable_url()?.to_string();
        let sha1 = file
            .sha1
            .clone()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| KpError::new(ErrorCode::InvalidMetadata, "CurseForge no trae un hash verificable; no se descarga por seguridad."))?;
        if !url.starts_with("https://") || !kp_content::is_safe_filename(&file.file_name) {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "Archivo de modpack no válido en la respuesta de CurseForge"));
        }
        let dest = self.paths.meta_dir().join("packs").join(format!("cf-{mod_id}-{}-{}", file.id, file.file_name));
        let item = DownloadItem {
            url,
            dest: dest.clone(),
            checksum: Some(Checksum::Sha1(sha1.to_ascii_lowercase())),
            size: (file.file_length > 0).then_some(file.file_length),
        };
        self.dl.fetch_one(&item, "modpack", sink, cancel).await?;
        log(sink, format!("Modpack de CurseForge descargado: {}", dest.display()));
        prune_packs(&self.paths.meta_dir().join("packs"), &dest);
        let origin = PackOrigin { project_id: mod_id.to_string(), version_id: file.id.to_string() };
        self.cf_import_modpack(&dest, name, Some(origin), sink, cancel).await
    }

    /// Instala un modpack de CurseForge ya descargado (zip) como instancia nueva: crea la instancia,
    /// instala el loader del manifest y luego los mods y overrides. Si falla, borra la instancia.
    pub async fn cf_import_modpack(
        &self,
        path: &Path,
        name: Option<&str>,
        origin: Option<PackOrigin>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Instance> {
        cancel.check()?;
        let client = self.curseforge_client()?;
        let info = kp_content::curseforge::inspect(path)?;
        let name: String = name.map(str::to_string).unwrap_or_else(|| info.name.clone()).chars().take(64).collect();
        let choice = loader_choice(&info.loader, info.loader_version.clone())?;
        log(
            sink,
            format!("Modpack '{}': Minecraft {} con {}, {} archivos", info.name, info.mc_version, info.loader, info.files),
        );
        let instance = self.create_pack_instance(&name, &info.mc_version, choice, sink, cancel).await?;
        let game_dir = self.instances.game_dir(&instance.id)?;
        match kp_content::curseforge::install_into(client.clone(), &self.dl, path, &game_dir, CF_PACK_CONCURRENCY, sink, cancel).await {
            Ok(report) => {
                for w in &report.warnings {
                    log(sink, format!("Aviso del modpack: {w}"));
                }
                log(sink, format!("Modpack de CurseForge instalado en {}", instance.id));
                let record = ModpackRecord {
                    project_id: origin.as_ref().map(|o| o.project_id.clone()),
                    version_id: origin.as_ref().map(|o| o.version_id.clone()),
                    name: info.name.clone(),
                    mc_version: info.mc_version.clone(),
                    loader: info.loader.clone(),
                    files: Vec::new(),
                    source: Some(kp_content::curseforge::SOURCE.to_string()),
                };
                if let Err(e) = kp_content::update::write_modpack_record(&game_dir, &record) {
                    log(sink, format!("No se pudo guardar el registro del modpack: {}", e.message));
                }
                // El logo del proyecto: solo se conoce el proyecto si el modpack vino de Descubrir (el zip de
                // CurseForge no dice de qué proyecto es y el cliente de CurseForge no reconoce archivos por hash).
                let instance = match origin.as_ref().and_then(|o| o.project_id.parse::<u64>().ok()) {
                    Some(mod_id) => self.with_curseforge_icon(instance, &client, mod_id, sink, cancel).await,
                    None => instance,
                };
                Ok(instance)
            }
            Err(e) => {
                let _ = self.instances.delete(&instance.id);
                Err(e)
            }
        }
    }

    // ------------------------------------------------------------------ actualizaciones

    /// Mods de la instancia con versión más nueva: Modrinth siempre; CurseForge solo si la instancia
    /// tiene mods de CurseForge y hay clave (si no, se anota en `warnings`).
    pub async fn mods_check_updates(&self, instance_id: &str) -> KpResult<ModUpdates> {
        let (instance, game_dir, loader) = self.mod_context(instance_id)?;
        let mut out = ModUpdates::default();
        out.modrinth = kp_content::update::check_updates(&self.modrinth, &self.dl, &game_dir, &instance.mc_version, loader).await?;
        if self.has_curseforge_mods(&game_dir)? {
            match self.curseforge_client() {
                Ok(client) => {
                    out.curseforge = kp_content::update::check_cf_updates(&client, &game_dir, &instance.mc_version, loader).await?;
                }
                Err(e) => out.warnings.push(format!("Mods de CurseForge omitidos: {}", e.message)),
            }
        }
        Ok(out)
    }

    /// Aplica las actualizaciones de mods. `only` = ids de proyecto; `None` = todas. Un fallo no
    /// detiene a los demás (queda en `failed`); los mods de CurseForge sin clave se omiten.
    /// No cambia el loader de la instancia: ver `mods_apply_updates_auto`.
    pub async fn mods_apply_updates(
        &self,
        instance_id: &str,
        only: Option<&[String]>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<UpdateReport> {
        self.mods_apply_updates_auto(instance_id, only, false, sink, cancel).await
    }

    /// `mods_apply_updates` resolviendo los mods que piden un Fabric/Quilt Loader más nuevo que el de la instancia
    /// (Modrinth y CurseForge no publican ese requisito: solo lo dice el jar, que se comprueba tras descargarlo):
    ///
    /// 1. Primera pasada: la última versión de cada mod. Los que piden un loader más nuevo no se instalan y quedan
    ///    anotados con el rango que piden.
    /// 2. Con `allow_loader_change`, se sube el loader (misma versión de Minecraft) a la versión estable más nueva
    ///    que cumpla todo eso sin romper los mods que ya cargan (`raise_loader_for`). Es lo que da a cada mod su
    ///    última versión.
    /// 3. Segunda pasada solo con los rechazados: si el loader ya alcanza se instalan; si no (no se puede cambiar el
    ///    loader, es Forge/NeoForge, ninguna versión estable llega…) se instala la versión más reciente de cada mod
    ///    que sí funciona con el loader (`held_back`). Solo si ninguna sirve queda en `failed`, con el motivo.
    ///
    /// `allow_loader_change` es `false` cuando el juego está abierto o la instancia se está preparando.
    pub async fn mods_apply_updates_auto(
        &self,
        instance_id: &str,
        only: Option<&[String]>,
        allow_loader_change: bool,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<UpdateReport> {
        cancel.check()?;
        let mut report = self.apply_updates_pass(instance_id, only, false, sink, cancel).await?;
        let mut ranges: Vec<String> = report.failed.iter().filter_map(|f| f.loader_range.clone()).collect();
        if ranges.is_empty() {
            return Ok(report);
        }
        ranges.sort();
        ranges.dedup();
        let blocked: Vec<String> = report.failed.iter().filter(|f| f.loader_range.is_some()).map(|f| f.project_id.clone()).collect();
        let loader_updated = if allow_loader_change { self.raise_loader_for(instance_id, &ranges, sink, cancel).await? } else { None };
        let second = self.apply_updates_pass(instance_id, Some(&blocked), true, sink, cancel).await?;
        report.failed.retain(|f| f.loader_range.is_none());
        report.updated.extend(second.updated);
        report.failed.extend(second.failed);
        report.held_back.extend(second.held_back);
        report.loader_updated = loader_updated;
        Ok(report)
    }

    /// Una pasada de actualización de mods de Modrinth y CurseForge con el loader que tiene la instancia ahora.
    /// Con `fallbacks`, un mod cuya última versión pide un loader más nuevo prueba las anteriores.
    async fn apply_updates_pass(
        &self,
        instance_id: &str,
        only: Option<&[String]>,
        fallbacks: bool,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<UpdateReport> {
        let (instance, game_dir, loader) = self.mod_context(instance_id)?;
        // La versión del loader de la instancia: un mod que pide uno más nuevo no se instala.
        let loader_version = instance.loader_version.as_deref();
        let mut report = kp_content::update::apply_updates_policy(
            &self.modrinth,
            &self.dl,
            &game_dir,
            &instance.mc_version,
            loader,
            loader_version,
            only,
            fallbacks,
            sink,
            cancel,
        )
        .await?;
        if self.has_curseforge_mods(&game_dir)? {
            match self.curseforge_client() {
                Ok(client) => {
                    let cf = kp_content::update::apply_cf_updates_policy(
                        &client,
                        &self.dl,
                        &game_dir,
                        &instance.mc_version,
                        loader,
                        loader_version,
                        only,
                        fallbacks,
                        sink,
                        cancel,
                    )
                    .await?;
                    report.updated.extend(cf.updated);
                    report.failed.extend(cf.failed);
                    report.held_back.extend(cf.held_back);
                }
                Err(e) => log(sink, format!("Mods de CurseForge omitidos: {}", e.message)),
            }
        }
        Ok(report)
    }

    /// Actualiza el modpack de Modrinth de una instancia a su versión más nueva para la misma
    /// versión de Minecraft y el mismo loader. `None` = ya está en la última. Conserva mundos,
    /// opciones y archivos del usuario. Los modpacks de CurseForge no se actualizan todavía.
    pub async fn modpack_update(
        &self,
        instance_id: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Option<ModpackUpdateReport>> {
        cancel.check()?;
        let instance = self.instances.get(instance_id)?;
        let game_dir = self.instances.game_dir(instance_id)?;
        let record = kp_content::update::read_modpack_record(&game_dir)?
            .ok_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "La instancia no es un modpack con origen conocido."))?;
        if record.source.as_deref() == Some(kp_content::curseforge::SOURCE) {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "Actualizar modpacks de CurseForge no está soportado todavía."));
        }
        let project = record
            .project_id
            .clone()
            .ok_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "El modpack no registra su proyecto de Modrinth."))?;
        let (path, origin) = self.fetch_modpack(&project, Some(&instance.mc_version), None, sink, cancel).await?;
        if record.version_id.as_deref() == Some(origin.version_id.as_str()) {
            log(sink, "El modpack ya está en su última versión.");
            return Ok(None);
        }
        let info = kp_content::mrpack::inspect(&path)?;
        if info.mc_version != instance.mc_version || info.loader != loader_name(&instance) {
            return Err(KpError::new(
                ErrorCode::InstanceInvalid,
                "La versión nueva del modpack cambia de Minecraft o de loader; instálala como instancia nueva.",
            )
            .with_detail(format!("{} con {}", info.mc_version, info.loader)));
        }
        let report = kp_content::update::update_modpack(&game_dir, &path, Some(&origin), &self.dl, sink, cancel).await?;
        Ok(Some(report))
    }

    fn has_curseforge_mods(&self, game_dir: &Path) -> KpResult<bool> {
        Ok(kp_content::list_installed(game_dir)?
            .iter()
            .any(|m| m.source.as_deref() == Some(kp_content::curseforge::SOURCE)))
    }

    // ------------------------------------------------------------------ skins

    /// Cuenta activa con token válido (renovado si caducó) o error `Auth`. El token no sale de aquí.
    async fn active_account(&self) -> KpResult<kp_auth::MinecraftAccount> {
        self.accounts
            .fresh_active()
            .await?
            .ok_or_else(|| KpError::new(ErrorCode::Auth, "Inicia sesión con una cuenta de Minecraft para gestionar la skin."))
    }

    /// Skin activa de la cuenta activa.
    pub async fn skin_current(&self) -> KpResult<CurrentSkin> {
        let account = self.active_account().await?;
        self.skins.current_skin(&account.access_token).await
    }

    /// Sube un PNG de disco como skin de la cuenta activa.
    pub async fn skin_upload(&self, path: &Path, model: SkinModel) -> KpResult<()> {
        let meta = std::fs::metadata(path).map_err(|e| KpError::from_io("No se pudo leer la skin", &e))?;
        if !meta.is_file() || meta.len() > MAX_SKIN_FILE_BYTES {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "La skin no es un archivo PNG válido o supera los 5 MB."));
        }
        let png = std::fs::read(path).map_err(|e| KpError::from_io("No se pudo leer la skin", &e))?;
        let account = self.active_account().await?;
        self.skins.upload_skin(&account.access_token, &png, model).await
    }

    /// Aplica como skin de la cuenta activa una imagen de una URL permitida (mc-heads).
    pub async fn skin_upload_url(&self, source: &str, model: SkinModel) -> KpResult<()> {
        let account = self.active_account().await?;
        self.skins.upload_skin_from_url(&account.access_token, source, model).await
    }

    /// Skins guardadas en la biblioteca local, las más recientes primero.
    pub fn skin_library_list(&self) -> KpResult<Vec<SavedSkin>> {
        self.skin_library.list()
    }

    /// Guarda un PNG (validado) en la biblioteca local.
    pub fn skin_library_add(&self, name: &str, png: &[u8]) -> KpResult<SavedSkin> {
        self.skin_library.add(name, png)
    }

    /// Borra una skin de la biblioteca (`file_name` simple, el de `SavedSkin`).
    pub fn skin_library_remove(&self, file_name: &str) -> KpResult<()> {
        self.skin_library.remove(file_name)
    }

    /// Lee y revalida el PNG de una skin guardada.
    pub fn skin_library_read(&self, file_name: &str) -> KpResult<Vec<u8>> {
        self.skin_library.read(file_name)
    }

    // ------------------------------------------------------------------ adopción del launcher Electron

    /// Qué se adoptaría de `<legacy_root>/instances.json`. Solo lee.
    pub fn legacy_plan(&self, legacy_root: &Path) -> KpResult<AdoptionPlan> {
        kp_instance::plan_adoption(legacy_root, &self.instances)
    }

    /// Adopta todas las instancias del launcher Electron (en sitio, copiando o moviendo según `mode`).
    pub fn legacy_adopt(&self, legacy_root: &Path, mode: AdoptMode) -> KpResult<AdoptionReport> {
        let report = kp_instance::adopt(legacy_root, &self.instances, &AdoptOptions { mode, ..AdoptOptions::default() })?;
        // El `javaHome` de un `instances.json` heredado no pasó nunca por el diálogo de aprobación
        // (KL-05): si no resuelve a un runtime de confianza, se descarta en vez de quedar ejecutable
        // sin aviso (H1 del pentest de 2026-11-14). Solo se toca lo recién adoptado en este llamado,
        // nunca instancias ya adoptadas antes (podrían tener un Java que el usuario aprobó después).
        for adopted in &report.adopted {
            if let Ok(instance) = self.instances.get(&adopted.new_id) {
                let has_java_home = instance.java_home.as_deref().is_some_and(|h| !h.trim().is_empty());
                if has_java_home && self.instance_java(&instance).is_none() {
                    let _ = self.instances.update(&adopted.new_id, |i| {
                        i.java_home = None;
                        Ok(())
                    });
                }
            }
        }
        Ok(report)
    }

    /// Java elegido en la instancia (`java_home`: carpeta JAVA_HOME o ejecutable dentro de `bin/`).
    /// `None` si no hay, no es válido, o no es un binario de confianza (gestionado o aprobado por el
    /// usuario en un diálogo nativo — KL-05). Antes de este fix bastaba con que `bin\java.exe`
    /// respondiera `-version` (H1 del pentest de 2026-11-14): cualquier carpeta pasaba.
    fn instance_java(&self, instance: &Instance) -> Option<JavaRuntime> {
        // La confianza se comprueba antes de inspeccionar (que puede ejecutar `java -version`).
        ext_instances::instance_java_in(instance.java_home.as_deref(), &self.trust_ctx())
    }
}

#[cfg(test)]
mod fix_tests {
    use super::*;

    #[test]
    fn la_poda_de_packs_conserva_los_mas_recientes_con_su_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let now = std::time::SystemTime::now();
        for n in 0..8u64 {
            let pack = dir.path().join(format!("pack-{n}.mrpack"));
            let f = std::fs::File::create(&pack).unwrap();
            f.set_modified(now - Duration::from_secs(1000 - n * 100)).unwrap(); // pack-7 el más nuevo
            std::fs::write(origin_sidecar(&pack), b"{}").unwrap();
        }
        let newest = dir.path().join("pack-7.mrpack");
        prune_packs(dir.path(), &newest);
        let mut left: Vec<String> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        let expected: Vec<String> = (3..8).flat_map(|n| [format!("pack-{n}.mrpack"), format!("pack-{n}.mrpack.origin.json")]).collect();
        assert_eq!(left, expected);
    }

    #[test]
    fn has_curseforge_key_no_necesita_construir_el_cliente() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::new(dir.path(), None, 1).unwrap();
        core.set_curseforge_key("clave-de-prueba".into());
        assert!(core.has_curseforge_key());
    }

    #[tokio::test]
    async fn run_blocking_devuelve_el_resultado() {
        assert_eq!(run_blocking(|| 2 + 2).await.unwrap(), 4);
    }
}
