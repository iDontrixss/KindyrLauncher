//! Núcleo de Minecraft del prototipo: manifiesto, instalación, resolución de versiones
//! (incluida la herencia de Fabric), línea de comandos de lanzamiento y ejecución del proceso.

mod assets;
mod install;
mod launch;
mod model;
mod natives;
mod policy;
mod resolve;

pub use natives::NativeSpec;

use std::path::PathBuf;
use std::time::Duration;

use kp_download::Downloader;
use kp_types::{CancelToken, EventSink, KpResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct GamePaths {
    pub root: PathBuf,
}

impl GamePaths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    pub fn versions_dir(&self) -> PathBuf {
        self.root.join("versions")
    }
    pub fn libraries_dir(&self) -> PathBuf {
        self.root.join("libraries")
    }
    pub fn assets_dir(&self) -> PathBuf {
        self.root.join("assets")
    }
    pub fn meta_dir(&self) -> PathBuf {
        self.root.join("meta")
    }
    pub fn version_json(&self, id: &str) -> PathBuf {
        self.versions_dir().join(id).join(format!("{id}.json"))
    }
    pub fn version_jar(&self, id: &str) -> PathBuf {
        self.versions_dir().join(id).join(format!("{id}.jar"))
    }
    pub fn natives_dir(&self, id: &str) -> PathBuf {
        self.root.join("natives").join(id)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionRef {
    pub id: String,
    pub kind: String,
    pub url: String,
    pub sha1: String,
    pub release_time: String,
}

#[derive(Deserialize)]
struct Manifest {
    versions: Vec<ManifestEntry>,
}
#[derive(Deserialize)]
struct ManifestEntry {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    url: String,
    #[serde(default)]
    sha1: String,
    #[serde(rename = "releaseTime", default)]
    release_time: String,
}

/// Lista de versiones de Mojang (caché en `meta/version_manifest_v2.json`; funciona sin red si hay caché).
pub async fn list_versions(dl: &Downloader, paths: &GamePaths) -> KpResult<Vec<VersionRef>> {
    list_versions_from(dl, paths, install::MANIFEST_URL).await
}

pub async fn list_versions_from(
    dl: &Downloader,
    paths: &GamePaths,
    manifest_url: &str,
) -> KpResult<Vec<VersionRef>> {
    let cache = paths.meta_dir().join("version_manifest_v2.json");
    let m: Manifest = dl.fetch_json(manifest_url, Some(&cache)).await?;
    Ok(m
        .versions
        .into_iter()
        .map(|e| VersionRef { id: e.id, kind: e.kind, url: e.url, sha1: e.sha1, release_time: e.release_time })
        .collect())
}

/// Manifiesto guardado en `meta/version_manifest_v2.json` (sin red); `None` si no hay caché o no se puede leer.
pub(crate) fn cached_manifest(paths: &GamePaths) -> Option<Vec<VersionRef>> {
    let bytes = std::fs::read(paths.meta_dir().join("version_manifest_v2.json")).ok()?;
    let m: Manifest = serde_json::from_slice(&bytes).ok()?;
    Some(
        m.versions
            .into_iter()
            .map(|e| VersionRef { id: e.id, kind: e.kind, url: e.url, sha1: e.sha1, release_time: e.release_time })
            .collect(),
    )
}

/// Instala todo lo necesario para `id` (idempotente y reanudable).
/// Etapas: "version-json", "client", "libraries", "asset-index" (el índice, pequeño), "assets" (los objetos), "log-config".
pub async fn install_version(
    dl: &Downloader,
    paths: &GamePaths,
    id: &str,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<()> {
    install::install_version_from(dl, paths, id, sink, cancel, install::MANIFEST_URL, install::RESOURCES_BASE).await
}

/// Variante con endpoints inyectables (pruebas con servidor local).
pub use install::install_version_from;

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedVersion {
    pub id: String,
    /// Id de la versión que aporta el client.jar.
    pub jar_id: String,
    pub main_class: String,
    pub java_major: Option<u32>,
    pub asset_index: String,
    /// Librerías en orden y, al final, el client.jar.
    pub classpath: Vec<PathBuf>,
    /// Jars de natives del formato antiguo (fuera del classpath); se extraen a `natives_dir(id)`.
    pub natives: Vec<NativeSpec>,
    pub jvm_args: Vec<String>,
    /// Aún con `${placeholders}`.
    pub game_args: Vec<String>,
    /// (argumento con `${path}`, archivo de configuración)
    pub log_config: Option<(String, PathBuf)>,
    /// Valor de `type` (release, snapshot, ...) para `${version_type}`.
    pub version_type: String,
}

/// Resuelve SIN RED leyendo los JSON de disco (sigue `inheritsFrom`, con detección de ciclos).
pub fn resolve_version(paths: &GamePaths, id: &str) -> KpResult<ResolvedVersion> {
    resolve::resolve_version(paths, id)
}

/// Como `resolve_version`, pero con los natives y las librerías de la arquitectura `arch` (`x86_64`, `aarch64`
/// o `x86`): la del Java que se va a usar (`JavaRuntime.arch`), no la del launcher.
pub fn resolve_version_for_arch(paths: &GamePaths, id: &str, arch: &str) -> KpResult<ResolvedVersion> {
    resolve::resolve_version_for_arch(paths, id, arch)
}

#[derive(Debug, Clone)]
pub struct LaunchOptions {
    pub java: PathBuf,
    pub game_dir: PathBuf,
    pub username: String,
    pub min_memory_mb: u32,
    pub max_memory_mb: u32,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Cuenta en línea para lanzar (Minecraft/Microsoft). `Debug` oculta el token.
#[derive(Clone)]
pub struct OnlineAuth {
    /// UUID sin guiones, tal como lo da la API de perfiles.
    pub uuid: String,
    pub access_token: String,
    pub xuid: String,
    pub client_id: String,
}

impl std::fmt::Debug for OnlineAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnlineAuth").field("uuid", &self.uuid).field("access_token", &"<oculto>").finish()
    }
}

/// Como `build_command`, con una cuenta en línea opcional.
pub fn build_command_with_auth(
    paths: &GamePaths,
    resolved: &ResolvedVersion,
    opts: &LaunchOptions,
    auth: Option<&OnlineAuth>,
) -> KpResult<LaunchCommand> {
    launch::build_command_with_auth(paths, resolved, opts, auth)
}

/// Línea de comandos del juego. Los `args` incluyen `--accessToken <token>` con cuenta en línea: por eso no
/// implementa `Serialize` y su `Debug` oculta el valor del token.
#[derive(Clone)]
pub struct LaunchCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Cambios de entorno propios de este lanzamiento (`None` = quitar la variable).
    pub env: Vec<(String, Option<String>)>,
}

impl LaunchCommand {
    /// Copia de `args` apta para registrar: el valor tras `--accessToken` (o en `--accessToken=...`) se oculta.
    pub fn redacted_args(&self) -> Vec<String> {
        let mut hide_next = false;
        self.args
            .iter()
            .map(|a| {
                if std::mem::take(&mut hide_next) {
                    "<oculto>".to_string()
                } else if a == "--accessToken" {
                    hide_next = true;
                    a.clone()
                } else if a.starts_with("--accessToken=") {
                    "--accessToken=<oculto>".to_string()
                } else {
                    a.clone()
                }
            })
            .collect()
    }
}

impl std::fmt::Debug for LaunchCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaunchCommand")
            .field("program", &self.program)
            .field("args", &self.redacted_args())
            .field("cwd", &self.cwd)
            .finish()
    }
}

/// Línea de comandos para una cuenta OFFLINE.
pub fn build_command(
    paths: &GamePaths,
    resolved: &ResolvedVersion,
    opts: &LaunchOptions,
) -> KpResult<LaunchCommand> {
    launch::build_command(paths, resolved, opts)
}

/// UUID v3 (MD5) de `OfflinePlayer:<nombre>`.
pub fn offline_uuid(username: &str) -> String {
    launch::offline_uuid(username)
}

/// Extrae los natives del formato antiguo a `natives_dir(resolved.id)` (idempotente: no hace nada si
/// ya están completos). Devuelve `true` si extrajo algo.
///
/// Si `natives/<id>` está en uso (un juego abierto con las DLL cargadas) se extrae en `natives/<id>-<huella>`;
/// la línea de comandos de `build_command*` ya usa el directorio correcto.
pub fn ensure_natives(paths: &GamePaths, resolved: &ResolvedVersion) -> KpResult<bool> {
    natives::ensure_extracted(&paths.natives_dir(&resolved.id), &resolved.natives)
}

/// Rutas que faltan en disco (vacío = listo para lanzar).
/// Incluye los jars de natives y su extracción (marcador `.kp-natives` del directorio de natives).
pub fn missing_files(paths: &GamePaths, resolved: &ResolvedVersion) -> Vec<PathBuf> {
    launch::missing_files(paths, resolved)
}

#[derive(Debug, Clone, Serialize)]
pub struct GameExit {
    pub code: Option<i32>,
    pub lines: u64,
    pub killed: bool,
}

/// Lanza el proceso y reenvía su salida como `Event::GameOutput`; al terminar emite `Event::GameExited`.
pub async fn launch(
    cmd: &LaunchCommand,
    sink: &dyn EventSink,
    cancel: &CancelToken,
    stop_when: Option<&str>,
    grace: Duration,
) -> KpResult<GameExit> {
    launch::launch(cmd, sink, cancel, stop_when, grace).await
}

/// Como `launch`, pero llama a `on_spawn` con el PID del proceso nada más crearlo.
pub async fn launch_notify(
    cmd: &LaunchCommand,
    sink: &dyn EventSink,
    cancel: &CancelToken,
    stop_when: Option<&str>,
    grace: Duration,
    on_spawn: Option<&(dyn Fn(u32) + Send + Sync)>,
) -> KpResult<GameExit> {
    launch::launch_notify(cmd, sink, cancel, stop_when, grace, on_spawn).await
}
