//! Actualización de mods y modpacks ya instalados (prototipo Kindyr).
//!
//! Equivalente al flujo de Kindyr (Electron): `main/instance-content.js` y `main/ipc/content.js`.
//! - `check_updates`: por cada mod de Modrinth del manifiesto pide las versiones del proyecto
//!   filtradas por versión de Minecraft (y por loader, solo si es uno real de mods) y toma la más
//!   reciente por `date_published` sin bajar de canal (`newest_in_channel`): quien tiene una release
//!   solo recibe releases; quien tiene una beta, betas y releases; quien tiene una alpha, cualquiera.
//!   Hay update si su id difiere del instalado.
//! - `apply_updates`: descarga el archivo primario verificado con sha1, borra la versión anterior
//!   (nombre activo y variante `.disabled`) y actualiza `kindyr-content.json`. Con la versión del loader
//!   de la instancia (`apply_updates_pinned`) no instala un jar que pide un Fabric/Quilt Loader más nuevo: prueba
//!   la versión anterior más reciente que sí funcione (`install_first_compatible`, `held_back` en el informe) y,
//!   si quien llama puede cambiar el loader, antes de eso lo sube (el núcleo: `mods_apply_updates_auto`).
//! - `update_modpack`: aplica un `.mrpack` nuevo sobre un modpack instalado: quita lo que el pack
//!   anterior escribió y el nuevo ya no trae, añade o reemplaza lo nuevo y conserva mundos,
//!   opciones y archivos del usuario.
//!
//! CurseForge: los mods con `source = "curseforge"` se comprueban/actualizan con `check_cf_updates`
//! y `apply_cf_updates` (mismo manifiesto, archivo más nuevo descargable). La actualización de
//! modpacks de CurseForge queda fuera: `update_modpack` solo entiende `.mrpack`.

use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use kp_curseforge::{CfFile, CurseForgeClient};
use kp_download::{Checksum, DownloadItem, Downloader};
use kp_modrinth::{ModrinthClient, Version};
use kp_types::{CancelToken, ErrorCode, EventSink, KpError, KpResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

use crate::mrpack;
use crate::presence::{self, LoaderPin};
use crate::{is_safe_filename, InstalledMod};

const MODPACK_FILE: &str = "kindyr-modpack.json";
const MODS_DIR: &str = "mods";
const MANIFEST_VERSION: u32 = 1;
const STAGE_MODS: &str = "mods";
const MAX_INDEX_BYTES: u64 = 10 * 1024 * 1024;
const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;

/// Archivos y carpetas del usuario que nunca se sobrescriben ni se borran al actualizar un modpack.
const PROTECTED_FILES: [&str; 6] = [
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "servers.dat",
    "servers.dat_old",
    "usercache.json",
];
const PROTECTED_DIRS: [&str; 4] = ["saves", "screenshots", "logs", "crash-reports"];

// ------------------------------------------------------------------ tipos públicos

/// Origen de un mod instalado. El manifiesto actual solo guarda proyectos de Modrinth.
/// Punto de extensión: cuando el manifiesto guarde el origen, CurseForge se resuelve en `source_of`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ContentSource {
    Modrinth,
    CurseForge,
}

/// Mod instalado con una versión más reciente compatible.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAvailable {
    pub project_id: String,
    pub title: String,
    pub filename: String,
    pub installed_version_id: String,
    pub installed_version_number: String,
    /// Versión que se descargaría (la más reciente compatible).
    pub latest: Version,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFailure {
    pub project_id: String,
    pub title: String,
    pub message: String,
    /// Si no se actualizó porque el jar pide un Fabric/Quilt Loader más nuevo que el de la instancia: el rango que
    /// pide (p. ej. `>=0.19.0`). Con él, el llamador puede subir el loader y reintentar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loader_range: Option<String>,
}

/// El loader de la instancia se subió de versión para poder instalar una actualización.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoaderUpdate {
    /// `fabric` | `quilt`.
    pub loader: String,
    pub from: String,
    pub to: String,
}

/// Resultado de `apply_updates`. Un fallo no detiene a los demás mods (como Kindyr).
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReport {
    pub updated: Vec<String>,
    pub failed: Vec<UpdateFailure>,
    /// Proyectos que quedaron en una versión más nueva que la instalada pero no en la última, porque la última
    /// pide un loader más nuevo que el de la instancia. Están actualizados; no hace falta reintentarlos.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub held_back: Vec<String>,
    /// Loader de la instancia subido para poder instalar mods (solo lo rellena el núcleo).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loader_updated: Option<LoaderUpdate>,
}

/// Cuántas versiones más nuevas que la instalada se prueban, como máximo, antes de rendirse: cada prueba descarga
/// un jar (Modrinth y CurseForge no publican el loader que pide un mod, solo lo dice el jar).
pub const MAX_COMPATIBLE_TRIES: usize = 5;

/// Proyecto y versión Modrinth de donde sale un modpack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackOrigin {
    pub project_id: String,
    pub version_id: String,
}

/// Origen y archivos de un modpack instalado. Vive en `kindyr-modpack.json`, no en
/// `kindyr-content.json`: el manifiesto de mods solo conoce sus propios campos y lo reescribiría
/// sin este dato.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackRecord {
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mc_version: String,
    #[serde(default)]
    pub loader: String,
    /// Rutas relativas (con `/`) que el modpack escribió en la carpeta de juego.
    #[serde(default)]
    pub files: Vec<String>,
    /// Origen del pack: "modrinth" | "curseforge". `None` en registros antiguos (= Modrinth).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Mod de CurseForge instalado con un archivo más reciente compatible.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CfUpdateAvailable {
    pub project_id: String,
    pub title: String,
    pub filename: String,
    pub installed_version_id: String,
    pub installed_version_number: String,
    pub latest_file_id: u64,
    pub latest_version_number: String,
    pub latest_filename: String,
    pub sha1: String,
    pub download_url: String,
    pub file_length: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackUpdateReport {
    pub name: String,
    pub mc_version: String,
    pub loader: String,
    /// Archivos del índice descargados o verificados.
    pub files_indexed: usize,
    /// Archivos de `overrides/` y `client-overrides/` escritos.
    pub overrides_written: usize,
    /// Archivos del pack anterior que el pack nuevo ya no trae y se borraron.
    pub removed: Vec<String>,
    /// Archivos existentes del usuario o protegidos que no se tocaron.
    pub kept_user_files: Vec<String>,
}

// ------------------------------------------------------------------ manifiesto de mods

/// Misma forma que el manifiesto de `lib.rs`; se reescribe completo sin perder campos.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    mods: Vec<InstalledMod>,
    #[serde(default)]
    requires: BTreeMap<String, Vec<String>>,
}

fn read_manifest(game_dir: &Path) -> KpResult<ManifestFile> {
    super::read_manifest_as::<ManifestFile>(game_dir)
}

fn with_manifest<T>(game_dir: &Path, edit: impl FnOnce(&mut ManifestFile) -> KpResult<T>) -> KpResult<T> {
    super::with_manifest_as::<ManifestFile, T>(game_dir, edit)
}

// ------------------------------------------------------------------ utilidades de archivo

fn invalid(message: &str) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, message)
}

fn zip_err(e: impl std::fmt::Display) -> KpError {
    invalid("El modpack no es un ZIP válido o está dañado").with_detail(e.to_string())
}

/// Escritura atómica (temporal único, fsync y `rename`; ver `kp_types::atomic`).
fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> KpResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| KpError::from_io("No se pudo crear la carpeta", &e))?;
    }
    kp_types::atomic::atomic_write(path, bytes).map_err(|e| KpError::from_io("No se pudo guardar el archivo", &e))
}

/// Copia `reader` a `path` en streaming: a un temporal único junto al destino, con `sync_all`, y `rename`.
/// Falla (y borra el temporal) si se leen más de `max` bytes o si lo leído no coincide con `declared` (el
/// tamaño que anuncia la cabecera): una cabecera que miente o una entrada truncada no deja un archivo a medias.
fn write_stream_atomic(path: &Path, reader: &mut impl Read, declared: u64, max: u64) -> KpResult<u64> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| KpError::from_io("No se pudo crear la carpeta", &e))?;
    }
    let mut tmp_name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    tmp_name.push(format!(".kindyr-tmp-{}-{}", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let tmp = path.with_file_name(tmp_name);
    let result = (|| -> KpResult<u64> {
        let mut out = std::fs::File::create(&tmp).map_err(|e| KpError::from_io("No se pudo escribir un override del modpack", &e))?;
        let copied = std::io::copy(&mut reader.take(max + 1), &mut out)
            .map_err(|e| KpError::from_io("No se pudo leer un override del modpack", &e))?;
        if copied > max {
            return Err(invalid("Una entrada del modpack supera el tamaño permitido"));
        }
        if copied != declared {
            return Err(invalid("Una entrada del modpack está truncada o su tamaño no coincide con la cabecera"));
        }
        out.sync_all().map_err(|e| KpError::from_io("No se pudo escribir un override del modpack", &e))?;
        drop(out);
        std::fs::rename(&tmp, path).map_err(|e| KpError::from_io("No se pudo guardar un override del modpack", &e))?;
        Ok(copied)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> KpResult<()> {
    let json = serde_json::to_vec_pretty(value)
        .map_err(|e| KpError::new(ErrorCode::Unknown, "No se pudo serializar").with_detail(e.to_string()))?;
    write_bytes_atomic(path, &json)
}

fn remove_if_exists(path: &Path) -> KpResult<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(KpError::from_io("No se pudo borrar el archivo", &e)),
    }
}

/// Une una ruta relativa (con `/`) a la carpeta de juego.
fn join_rel(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

/// Ruta relativa segura de un índice o de `overrides/`: sin `..`, sin rutas absolutas ni
/// separadores de Windows, sin caracteres prohibidos. Devuelve `None` si no lo es.
pub(crate) fn safe_rel(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.len() > 512 || raw.starts_with('/') || raw.contains('\\') || raw.contains(':') {
        return None;
    }
    for part in raw.split('/') {
        let bad_char = part
            .chars()
            .any(|c| c.is_control() || matches!(c, '*' | '?' | '"' | '<' | '>' | '|'));
        if part.is_empty() || part == "." || part == ".." || part.ends_with('.') || part.ends_with(' ') || bad_char {
            return None;
        }
    }
    Some(raw.to_string())
}

/// Rutas que nunca se tocan al actualizar un modpack: mundos, capturas, logs y opciones del usuario.
pub(crate) fn is_protected(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    if let Some((first, _)) = lower.split_once('/') {
        if PROTECTED_DIRS.contains(&first) {
            return true;
        }
    }
    PROTECTED_FILES.contains(&lower.as_str())
}

fn is_symlink_mode(mode: Option<u32>) -> bool {
    mode.is_some_and(|m| m & 0o170000 == 0o120000)
}

/// SHA-512 en streaming, en minúsculas hexadecimal.
fn file_sha512(path: &Path) -> KpResult<String> {
    let mut f = std::fs::File::open(path).map_err(|e| KpError::from_io("No se pudo leer un archivo del modpack", &e))?;
    let mut hasher = Sha512::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| KpError::from_io("No se pudo leer un archivo del modpack", &e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

// ------------------------------------------------------------------ mods

/// Origen de un mod instalado: `source` del manifiesto; sin campo = Modrinth.
fn source_of(installed: &InstalledMod) -> ContentSource {
    match installed.source.as_deref() {
        Some(crate::curseforge::SOURCE) => ContentSource::CurseForge,
        _ => ContentSource::Modrinth,
    }
}

/// Loader que se pide a Modrinth para mods. Como Kindyr: solo loaders reales; en vanilla no se filtra.
fn loader_filter(loader: &str) -> Option<String> {
    let l = loader.trim().to_ascii_lowercase();
    matches!(l.as_str(), "fabric" | "forge" | "neoforge" | "quilt").then_some(l)
}

/// Estabilidad de un canal de Modrinth: release (0), beta (1), alpha (2). Un canal que no se conoce cuenta como
/// el menos estable, para que nunca entre en una actualización de una versión estable.
pub fn channel_rank(version_type: &str) -> u8 {
    match version_type.trim().to_ascii_lowercase().as_str() {
        "release" => 0,
        "beta" => 1,
        _ => 2,
    }
}

/// La versión con `date_published` más reciente a la que puede pasar un mod ya instalado sin bajar de canal:
/// la instalada marca el tope (release solo acepta releases; beta, betas y releases; alpha, cualquiera). Si la
/// instalada no está en la lista (p. ej. otra versión de Minecraft) no se sabe su canal y solo se ofrecen
/// releases. Sin esto, "Actualizar todo" metía ScalableLux 0.3.0-alpha o Sodium Extra 0.9.6-beta a quien tenía
/// una versión estable. Las fechas de Modrinth son RFC 3339 en UTC con el mismo formato: se comparan como texto.
pub fn newest_in_channel(list: &[Version], installed_id: &str) -> Option<Version> {
    let max_rank = list.iter().find(|v| v.id == installed_id).map(|v| channel_rank(&v.version_type)).unwrap_or(0);
    list.iter()
        .filter(|v| v.primary_file().is_some() && channel_rank(&v.version_type) <= max_rank)
        .fold(None, |best: Option<&Version>, v| match best {
            Some(b) if b.date_published >= v.date_published => Some(b),
            _ => Some(v),
        })
        .cloned()
}

/// Todas las versiones a las que un mod instalado puede pasar sin bajar de canal, de la más reciente a la más antigua
/// y solo las posteriores a la instalada (`newest_in_channel` es la primera). Sirve para quedarse con la última
/// versión que **sí** funciona con el loader de la instancia cuando la más reciente pide uno más nuevo.
/// Si la instalada no está en la lista no se sabe cuáles son más nuevas que ella: solo se ofrece la última.
pub fn candidates_in_channel(list: &[Version], installed_id: &str) -> Vec<Version> {
    let Some(installed) = list.iter().find(|v| v.id == installed_id) else {
        return newest_in_channel(list, installed_id).into_iter().collect();
    };
    let max_rank = channel_rank(&installed.version_type);
    let mut out: Vec<Version> = list
        .iter()
        .filter(|v| v.primary_file().is_some() && channel_rank(&v.version_type) <= max_rank && v.date_published > installed.date_published)
        .cloned()
        .collect();
    out.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    out
}

/// Estabilidad del `releaseType` de CurseForge: 1 = release (0), 2 = beta (1), 3 = alpha o desconocido (2).
fn cf_channel_rank(release_type: u32) -> u8 {
    match release_type {
        1 => 0,
        2 => 1,
        _ => 2,
    }
}

/// `newest_in_channel` para CurseForge: el archivo descargable más reciente que no baja de canal respecto del
/// instalado (`installed_id` = id del archivo). Instalado desconocido: solo releases.
pub fn pick_cf_update<'a>(files: &'a [CfFile], installed_id: &str) -> Option<&'a CfFile> {
    let max_rank = files
        .iter()
        .find(|f| f.id.to_string() == installed_id)
        .map(|f| cf_channel_rank(f.release_type))
        .unwrap_or(0);
    let mut best: Option<&CfFile> = None;
    for f in files.iter().filter(|f| f.downloadable_url().is_ok() && cf_channel_rank(f.release_type) <= max_rank) {
        match best {
            Some(b) if f.date_published <= b.date_published => {}
            _ => best = Some(f),
        }
    }
    best
}

/// `candidates_in_channel` para CurseForge: los archivos descargables posteriores al instalado (`installed_id` = id
/// del archivo), del más reciente al más antiguo, sin bajar de canal. Instalado desconocido: solo el último.
pub fn cf_candidates<'a>(files: &'a [CfFile], installed_id: &str) -> Vec<&'a CfFile> {
    let Some(installed) = files.iter().find(|f| f.id.to_string() == installed_id) else {
        return pick_cf_update(files, installed_id).into_iter().collect();
    };
    let max_rank = cf_channel_rank(installed.release_type);
    let mut out: Vec<&CfFile> = files
        .iter()
        .filter(|f| f.downloadable_url().is_ok() && cf_channel_rank(f.release_type) <= max_rank && f.date_published > installed.date_published)
        .collect();
    out.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    out
}

/// Prefijo del `detail` de un rechazo por loader: lo que sigue es el rango que pide el jar.
const LOADER_RANGE_PREFIX: &str = "loader-range:";

/// Error de una actualización que se rechaza porque el jar pide un loader más nuevo que el de la instancia.
/// `what` es el nombre del mod o del archivo; `issue` viene de `presence::loader_requirement_issue`. El rango queda
/// en el `detail` (`loader_refusal_range`) para que quien actualiza pueda subir el loader o buscar otra versión.
pub(crate) fn loader_refusal(what: &str, issue: &presence::LoaderIssue) -> KpError {
    KpError::new(ErrorCode::InstanceInvalid, format!("No se actualizó {what}: {}.", issue.message))
        .with_detail(format!("{LOADER_RANGE_PREFIX}{}", issue.range))
}

/// El rango de loader que pidió el jar si `e` es un rechazo por loader (ver `loader_refusal`).
pub fn loader_refusal_range(e: &KpError) -> Option<String> {
    e.detail.as_deref()?.strip_prefix(LOADER_RANGE_PREFIX).map(str::to_string)
}

/// Lo que instaló `install_first_compatible`.
#[derive(Debug)]
pub struct Installed<O> {
    /// Posición de la candidata que se instaló (0 = la última versión).
    pub index: usize,
    /// Lo que devolvió el intento que funcionó.
    pub value: O,
    /// El loader de la instancia que se subió por el camino (ver `raise_loader`).
    pub loader_updated: Option<LoaderUpdate>,
}

/// Instala la versión más reciente de un proyecto que funcione con el loader de la instancia.
///
/// Prueba `candidates` (de la más nueva a la más antigua) con `attempt`. Un intento que se rechaza porque el jar pide
/// un loader más nuevo (`loader_refusal_range`) no es un error: si es la última versión se llama a `raise_loader` con
/// el rango que pide (que puede subir el loader de la instancia y devolver cuál) y se reintenta esa misma versión;
/// y si aun así se rechaza, o `raise_loader` devuelve `None`, se pasa a la siguiente más antigua. Cualquier otro
/// error termina. Si todas se rechazan, el error es el de la última versión (la que explica por qué no se llegó a
/// ella) y dice que las demás tampoco sirven.
pub async fn install_first_compatible<'a, T, O, A, AF, R, RF>(
    candidates: &'a [T],
    mut attempt: A,
    mut raise_loader: R,
) -> KpResult<Installed<O>>
where
    A: FnMut(&'a T) -> AF,
    AF: std::future::Future<Output = KpResult<O>>,
    R: FnMut(String) -> RF,
    RF: std::future::Future<Output = KpResult<Option<LoaderUpdate>>>,
{
    let mut first_refusal: Option<KpError> = None;
    let mut loader_updated: Option<LoaderUpdate> = None;
    for (index, candidate) in candidates.iter().enumerate() {
        let mut result = attempt(candidate).await;
        if index == 0 {
            if let Some(range) = result.as_ref().err().and_then(loader_refusal_range) {
                if let Some(update) = raise_loader(range).await? {
                    loader_updated = Some(update);
                    result = attempt(candidate).await;
                }
            }
        }
        match result {
            Ok(value) => return Ok(Installed { index, value, loader_updated }),
            Err(e) if loader_refusal_range(&e).is_some() => {
                first_refusal.get_or_insert(e);
            }
            Err(e) => return Err(e),
        }
    }
    let first = first_refusal.unwrap_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "No hay ninguna versión nueva que probar."));
    Err(refusal_after_tries(first, candidates.len()))
}

/// El rechazo de la versión más reciente (`first`) cuando se probaron `tried` versiones en total y ninguna sirvió:
/// añade que las demás tampoco son compatibles, para que quede claro que no hay nada más nuevo que instalar.
fn refusal_after_tries(mut first: KpError, tried: usize) -> KpError {
    match tried {
        0 | 1 => {}
        2 => first.message = format!("{} La versión intermedia tampoco es compatible.", first.message),
        n => first.message = format!("{} Las {} versiones intermedias tampoco son compatibles.", first.message, n - 1),
    }
    first
}

/// `raise_loader` de quien no puede (ni quiere) cambiar el loader: nunca lo sube.
async fn no_loader_change(_range: String) -> KpResult<Option<LoaderUpdate>> {
    Ok(None)
}

/// `LoaderPin` de una instancia, o `None` si no se conoce la versión del loader (entonces no se comprueba).
fn pin_of<'a>(loader: &'a str, loader_version: Option<&'a str>) -> Option<LoaderPin<'a>> {
    loader_version.map(str::trim).filter(|v| !v.is_empty()).map(|version| LoaderPin { loader, version })
}

/// Mods del manifiesto con una versión más reciente compatible con `mc_version` y `loader`.
/// Un proyecto retirado (404) se omite; otros errores de red se devuelven.
pub async fn check_updates(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
) -> KpResult<Vec<UpdateAvailable>> {
    let all = check_updates_all(client, dl, game_dir, mc_version, loader, false).await?;
    Ok(all.into_iter().filter_map(|candidates| candidates.into_iter().next()).collect())
}

/// `check_updates` con todas las versiones candidatas de cada mod (la última primero, hasta
/// `MAX_COMPATIBLE_TRIES`) cuando `fallbacks` es `true`; con `false`, solo la última.
async fn check_updates_all(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    fallbacks: bool,
) -> KpResult<Vec<Vec<UpdateAvailable>>> {
    let manifest = read_manifest(game_dir)?;
    let loader = loader_filter(loader);
    let mut out = Vec::new();
    for m in &manifest.mods {
        if !m.is_mod() || source_of(m) != ContentSource::Modrinth {
            continue;
        }
        let list = match client.versions(dl, &m.project_id, Some(mc_version), loader.as_deref()).await {
            Ok(list) => list,
            Err(e) if e.code == ErrorCode::InvalidMetadata => continue,
            Err(e) => return Err(e),
        };
        let mut candidates = candidates_in_channel(&list, &m.version_id);
        candidates.truncate(if fallbacks { MAX_COMPATIBLE_TRIES } else { 1 });
        if candidates.is_empty() {
            continue;
        }
        out.push(
            candidates
                .into_iter()
                .map(|latest| UpdateAvailable {
                    project_id: m.project_id.clone(),
                    title: m.title.clone(),
                    filename: m.filename.clone(),
                    installed_version_id: m.version_id.clone(),
                    installed_version_number: m.version_number.clone(),
                    latest,
                })
                .collect(),
        );
    }
    Ok(out)
}

/// Aplica las actualizaciones de `check_updates`. `only` = ids de proyecto a actualizar;
/// `None` = todas. Cada mod se aplica por separado: si uno falla, se anota en `failed` y se sigue.
/// Una cancelación detiene el proceso y devuelve el error. No comprueba el loader de la instancia
/// (ver `apply_updates_pinned`).
pub async fn apply_updates(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    only: Option<&[String]>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<UpdateReport> {
    apply_updates_pinned(client, dl, game_dir, mc_version, loader, None, only, sink, cancel).await
}

/// Como `apply_updates`, pero con la versión del loader de la instancia (`loader_version`): un jar nuevo que
/// pide un Fabric/Quilt Loader más nuevo no se instala y se prueba la versión anterior más reciente que sí
/// funcione (`held_back` la anota). Si ninguna funciona queda en `failed` con el motivo, el mod anterior sigue
/// donde estaba y los jars descargados se borran. Modrinth no publica ese requisito: solo está dentro del jar,
/// por eso se comprueba tras descargar. Sin `loader_version` no se comprueba nada.
#[allow(clippy::too_many_arguments)]
pub async fn apply_updates_pinned(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    loader_version: Option<&str>,
    only: Option<&[String]>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<UpdateReport> {
    apply_updates_policy(client, dl, game_dir, mc_version, loader, loader_version, only, true, sink, cancel).await
}

/// `apply_updates_pinned` con `fallbacks` a elección: con `false` solo se intenta la última versión de cada mod y un
/// rechazo por loader queda en `failed` con su `loader_range`, para que el llamador suba el loader antes de
/// reintentar (el núcleo lo hace así: primero el loader, y solo si no basta, una versión más antigua del mod).
#[allow(clippy::too_many_arguments)]
pub async fn apply_updates_policy(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    loader_version: Option<&str>,
    only: Option<&[String]>,
    fallbacks: bool,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<UpdateReport> {
    let pin = pin_of(loader, loader_version);
    let available = check_updates_all(client, dl, game_dir, mc_version, loader, fallbacks).await?;
    let mut report = UpdateReport::default();
    for candidates in available {
        let first = &candidates[0];
        if let Some(selected) = only {
            if !selected.iter().any(|p| p == &first.project_id) {
                continue;
            }
        }
        cancel.check()?;
        match install_first_compatible(&candidates, |u| apply_one(dl, game_dir, u, pin, sink, cancel), no_loader_change).await.map(|i| i.index) {
            Ok(index) => {
                report.updated.push(first.project_id.clone());
                if index > 0 {
                    report.held_back.push(first.project_id.clone());
                }
            }
            Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
            Err(e) => report.failed.push(UpdateFailure {
                project_id: first.project_id.clone(),
                title: first.title.clone(),
                message: e.message.clone(),
                loader_range: loader_refusal_range(&e),
            }),
        }
    }
    Ok(report)
}

async fn apply_one(
    dl: &Downloader,
    game_dir: &Path,
    u: &UpdateAvailable,
    pin: Option<LoaderPin<'_>>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<()> {
    let manifest = read_manifest(game_dir)?;
    // Comprobación previa: no se descarga nada si el mod ya no está (se vuelve a comprobar bajo candado).
    manifest
        .mods
        .iter()
        .position(|m| m.project_id == u.project_id)
        .ok_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "El mod ya no está en el manifiesto"))?;

    let file = u
        .latest
        .primary_file()
        .ok_or_else(|| invalid("La versión no tiene archivos descargables").with_detail(u.title.clone()))?;
    if !is_safe_filename(&file.filename) {
        return Err(invalid("Nombre de archivo no válido en la respuesta de Modrinth").with_detail(file.filename.clone()));
    }
    if !crate::is_secure_download_url(&file.url) {
        return Err(invalid("URL de descarga no HTTPS").with_detail(file.url.clone()));
    }
    // Sin hash no hay verificación: no se instala (como Kindyr, que exige hash del proveedor).
    let sha1 = file.sha1.to_ascii_lowercase();
    if sha1.is_empty() {
        return Err(invalid("La versión no trae sha1; no se instala sin verificación"));
    }

    let mods_dir = game_dir.join(MODS_DIR);
    std::fs::create_dir_all(&mods_dir).map_err(|e| KpError::from_io("No se pudo crear la carpeta mods", &e))?;
    let dest = mods_dir.join(&file.filename);
    // Si el archivo nuevo no existía, esta operación lo crea: si luego falla el manifiesto, solo ese se borra.
    let created = !dest.exists();
    let item = DownloadItem {
        url: file.url.clone(),
        dest: dest.clone(),
        checksum: Some(Checksum::Sha1(sha1.clone())),
        size: (file.size > 0).then_some(file.size),
    };
    // Si falla o se cancela, el archivo anterior no se toca y el manifiesto queda igual.
    dl.fetch_one(&item, STAGE_MODS, sink, cancel).await?;
    // El jar nuevo pide un loader más nuevo que el de la instancia: no se instala, ni se deja suelto en mods/.
    if let Some(issue) = pin.and_then(|p| presence::jar_loader_issue(&dest, p)) {
        if created {
            let _ = std::fs::remove_file(&dest);
        }
        return Err(loader_refusal(&u.title, &issue));
    }

    // Orden seguro (H1-06): jar nuevo verificado -> manifiesto -> borrar el anterior. Se vuelve a leer bajo
    // candado: el manifiesto pudo cambiar durante la descarga.
    let committed = with_manifest(game_dir, |m| {
        let idx = m
            .mods
            .iter()
            .position(|x| x.project_id == u.project_id)
            .ok_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "El mod ya no está en el manifiesto"))?;
        let old = m.mods[idx].clone();
        m.version = MANIFEST_VERSION;
        m.mods[idx] = InstalledMod {
            version_id: u.latest.id.clone(),
            version_number: u.latest.version_number.clone(),
            filename: file.filename.clone(),
            sha1,
            ..old.clone()
        };
        Ok(old.filename)
    });
    let old_filename = match committed {
        Ok(name) => name,
        Err(e) => {
            // Sin registro no queda un jar suelto dentro de mods/ que Minecraft cargaría.
            if created {
                let _ = std::fs::remove_file(&dest);
            }
            return Err(e);
        }
    };
    // Como Kindyr: se quita la versión anterior, activa o desactivada (`.disabled`). Si no se puede borrar
    // (en uso), se desactiva o se avisa, pero la actualización ya está hecha y no se devuelve error.
    crate::retire_old_files(&mods_dir, &old_filename, &file.filename, sink);
    Ok(())
}

// ------------------------------------------------------------------ mods de CurseForge

/// Mods de CurseForge del manifiesto con un archivo más nuevo (descargable, con sha1) para
/// `mc_version` y `loader`. Un mod retirado o sin archivo compatible se omite.
pub async fn check_cf_updates(
    client: &CurseForgeClient,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
) -> KpResult<Vec<CfUpdateAvailable>> {
    let all = check_cf_updates_all(client, game_dir, mc_version, loader, false).await?;
    Ok(all.into_iter().filter_map(|candidates| candidates.into_iter().next()).collect())
}

/// `check_cf_updates` con todos los archivos candidatos de cada mod (el último primero, hasta `MAX_COMPATIBLE_TRIES`)
/// cuando `fallbacks` es `true`; con `false`, solo el último. Un archivo sin URL, sin sha1 o con nombre inseguro no
/// es candidato.
async fn check_cf_updates_all(
    client: &CurseForgeClient,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    fallbacks: bool,
) -> KpResult<Vec<Vec<CfUpdateAvailable>>> {
    let manifest = read_manifest(game_dir)?;
    let loader = loader_filter(loader);
    let mut out = Vec::new();
    for m in &manifest.mods {
        if !m.is_mod() || source_of(m) != ContentSource::CurseForge {
            continue;
        }
        let Ok(mod_id) = m.project_id.parse::<u64>() else { continue };
        let files = match client.files(mod_id, Some(mc_version), loader.as_deref()).await {
            Ok(list) => list,
            Err(e) if e.code == ErrorCode::InvalidMetadata => continue,
            Err(e) => return Err(e),
        };
        let mut candidates: Vec<CfUpdateAvailable> = Vec::new();
        for (i, file) in cf_candidates(&files, &m.version_id).into_iter().enumerate() {
            let (Some(url), Some(sha1), true) =
                (file.downloadable_url().ok(), file.sha1.as_ref().filter(|s| !s.is_empty()), is_safe_filename(&file.file_name))
            else {
                // Si el archivo más nuevo no se puede instalar, el mod se omite (no se salta a uno más viejo sin avisar).
                if i == 0 {
                    break;
                }
                continue;
            };
            let version_number = if file.display_name.is_empty() { file.file_name.clone() } else { file.display_name.clone() };
            candidates.push(CfUpdateAvailable {
                project_id: m.project_id.clone(),
                title: m.title.clone(),
                filename: m.filename.clone(),
                installed_version_id: m.version_id.clone(),
                installed_version_number: m.version_number.clone(),
                latest_file_id: file.id,
                latest_version_number: version_number,
                latest_filename: file.file_name.clone(),
                sha1: sha1.to_ascii_lowercase(),
                download_url: url.to_string(),
                file_length: file.file_length,
            });
            if candidates.len() >= if fallbacks { MAX_COMPATIBLE_TRIES } else { 1 } {
                break;
            }
        }
        if !candidates.is_empty() {
            out.push(candidates);
        }
    }
    Ok(out)
}

/// Aplica las actualizaciones de `check_cf_updates` con la misma semántica que `apply_updates`.
#[allow(clippy::too_many_arguments)]
pub async fn apply_cf_updates(
    client: &CurseForgeClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    only: Option<&[String]>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<UpdateReport> {
    apply_cf_updates_pinned(client, dl, game_dir, mc_version, loader, None, only, sink, cancel).await
}

/// Como `apply_cf_updates`, con la versión del loader de la instancia (ver `apply_updates_pinned`).
#[allow(clippy::too_many_arguments)]
pub async fn apply_cf_updates_pinned(
    client: &CurseForgeClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    loader_version: Option<&str>,
    only: Option<&[String]>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<UpdateReport> {
    apply_cf_updates_policy(client, dl, game_dir, mc_version, loader, loader_version, only, true, sink, cancel).await
}

/// `apply_cf_updates_pinned` con `fallbacks` a elección (ver `apply_updates_policy`).
#[allow(clippy::too_many_arguments)]
pub async fn apply_cf_updates_policy(
    client: &CurseForgeClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    loader_version: Option<&str>,
    only: Option<&[String]>,
    fallbacks: bool,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<UpdateReport> {
    let pin = pin_of(loader, loader_version);
    let available = check_cf_updates_all(client, game_dir, mc_version, loader, fallbacks).await?;
    let mut report = UpdateReport::default();
    for candidates in available {
        let first = &candidates[0];
        if let Some(selected) = only {
            if !selected.iter().any(|p| p == &first.project_id) {
                continue;
            }
        }
        cancel.check()?;
        match install_first_compatible(&candidates, |u| apply_cf_one(dl, game_dir, u, pin, sink, cancel), no_loader_change).await.map(|i| i.index) {
            Ok(index) => {
                report.updated.push(first.project_id.clone());
                if index > 0 {
                    report.held_back.push(first.project_id.clone());
                }
            }
            Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
            Err(e) => report.failed.push(UpdateFailure {
                project_id: first.project_id.clone(),
                title: first.title.clone(),
                message: e.message.clone(),
                loader_range: loader_refusal_range(&e),
            }),
        }
    }
    Ok(report)
}

async fn apply_cf_one(
    dl: &Downloader,
    game_dir: &Path,
    u: &CfUpdateAvailable,
    pin: Option<LoaderPin<'_>>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<()> {
    let manifest = read_manifest(game_dir)?;
    manifest
        .mods
        .iter()
        .position(|m| m.project_id == u.project_id)
        .ok_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "El mod ya no está en el manifiesto"))?;
    if !is_safe_filename(&u.latest_filename) {
        return Err(invalid("Nombre de archivo no válido en la respuesta de CurseForge").with_detail(u.latest_filename.clone()));
    }
    if !crate::is_secure_download_url(&u.download_url) {
        return Err(invalid("URL de descarga no HTTPS").with_detail(u.download_url.clone()));
    }
    let mods_dir = game_dir.join(MODS_DIR);
    std::fs::create_dir_all(&mods_dir).map_err(|e| KpError::from_io("No se pudo crear la carpeta mods", &e))?;
    let dest = mods_dir.join(&u.latest_filename);
    let created = !dest.exists();
    let item = DownloadItem {
        url: u.download_url.clone(),
        dest: dest.clone(),
        checksum: Some(Checksum::Sha1(u.sha1.clone())),
        size: (u.file_length > 0).then_some(u.file_length),
    };
    dl.fetch_one(&item, STAGE_MODS, sink, cancel).await?;
    if let Some(issue) = pin.and_then(|p| presence::jar_loader_issue(&dest, p)) {
        if created {
            let _ = std::fs::remove_file(&dest);
        }
        return Err(loader_refusal(&u.title, &issue));
    }
    // Mismo orden seguro que `apply_one` (H1-06): jar nuevo -> manifiesto -> borrar el anterior.
    let committed = with_manifest(game_dir, |m| {
        let idx = m
            .mods
            .iter()
            .position(|x| x.project_id == u.project_id)
            .ok_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "El mod ya no está en el manifiesto"))?;
        let old = m.mods[idx].clone();
        m.version = MANIFEST_VERSION;
        m.mods[idx] = InstalledMod {
            version_id: u.latest_file_id.to_string(),
            version_number: u.latest_version_number.clone(),
            filename: u.latest_filename.clone(),
            sha1: u.sha1.clone(),
            ..old.clone()
        };
        Ok(old.filename)
    });
    let old_filename = match committed {
        Ok(name) => name,
        Err(e) => {
            if created {
                let _ = std::fs::remove_file(&dest);
            }
            return Err(e);
        }
    };
    crate::retire_old_files(&mods_dir, &old_filename, &u.latest_filename, sink);
    Ok(())
}

// ------------------------------------------------------------------ modpacks

/// Registro de un `.mrpack` recién instalado: sus archivos (índice para cliente más overrides,
/// sin rutas protegidas) para que una actualización posterior sepa qué escribió el pack.
pub fn modpack_record_from_pack(pack: &Path, origin: Option<&PackOrigin>) -> KpResult<ModpackRecord> {
    let info = mrpack::inspect(pack)?;
    let index = read_index(pack)?;
    let mut files: HashSet<String> = HashSet::new();
    for f in index.files {
        if f.env.as_ref().and_then(|e| e.client.as_deref()) == Some("unsupported") {
            continue;
        }
        if let Some(rel) = safe_rel(&f.path) {
            if !is_protected(&rel) {
                files.insert(rel);
            }
        }
    }
    let file = std::fs::File::open(pack).map_err(|e| KpError::from_io("No se pudo abrir el modpack", &e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(zip_err)?;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(zip_err)?;
        if entry.is_dir() || is_symlink_mode(entry.unix_mode()) {
            continue;
        }
        let name = String::from_utf8_lossy(entry.name_raw()).into_owned();
        for prefix in ["overrides/", "client-overrides/"] {
            if let Some(raw) = name.strip_prefix(prefix) {
                if let Some(rel) = safe_rel(raw) {
                    if !is_protected(&rel) {
                        files.insert(rel);
                    }
                }
            }
        }
    }
    let mut files: Vec<String> = files.into_iter().collect();
    files.sort();
    Ok(ModpackRecord {
        project_id: origin.map(|o| o.project_id.clone()),
        version_id: origin.map(|o| o.version_id.clone()),
        name: info.name,
        mc_version: info.mc_version,
        loader: info.loader,
        files,
        source: Some("modrinth".to_string()),
    })
}

/// Lee el origen y los archivos de un modpack instalado. `None` si no hay registro
/// (instalación anterior a este registro): en ese caso una actualización no borra nada.
pub fn read_modpack_record(game_dir: &Path) -> KpResult<Option<ModpackRecord>> {
    let path = game_dir.join(MODPACK_FILE);
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<ModpackRecord>(&bytes)
            .map(|mut record| {
                // Rutas no seguras (`..`, absolutas, `:`) se descartan al leer (H1-12).
                record.files.retain(|f| safe_rel(f).is_some());
                Some(record)
            })
            .map_err(|e| {
                KpError::new(ErrorCode::InvalidMetadata, "El registro del modpack es inválido")
                    .with_detail(format!("{}: {e}", path.display()))
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(KpError::from_io("No se pudo leer el registro del modpack", &e)),
    }
}

/// Guarda el registro del modpack (escritura atómica).
pub fn write_modpack_record(game_dir: &Path, record: &ModpackRecord) -> KpResult<()> {
    write_json_atomic(&game_dir.join(MODPACK_FILE), record)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexJson {
    #[serde(default)]
    files: Vec<IndexFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexFile {
    path: String,
    #[serde(default)]
    hashes: IndexHashes,
    #[serde(default)]
    env: Option<IndexEnv>,
    #[serde(default)]
    downloads: Vec<String>,
    #[serde(default)]
    file_size: u64,
}

#[derive(Deserialize, Default)]
struct IndexHashes {
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    sha512: Option<String>,
}

#[derive(Deserialize)]
struct IndexEnv {
    #[serde(default)]
    client: Option<String>,
}

fn read_index(pack: &Path) -> KpResult<IndexJson> {
    let file = std::fs::File::open(pack).map_err(|e| KpError::from_io("No se pudo abrir el modpack", &e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(zip_err)?;
    let entry = zip
        .by_name("modrinth.index.json")
        .map_err(|_| invalid("Archivo .mrpack inválido: falta modrinth.index.json"))?;
    let mut bytes = Vec::new();
    entry
        .take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| KpError::from_io("No se pudo leer modrinth.index.json", &e))?;
    if bytes.len() as u64 > MAX_INDEX_BYTES {
        return Err(invalid("modrinth.index.json supera el tamaño permitido"));
    }
    serde_json::from_slice(&bytes).map_err(|e| invalid("modrinth.index.json es inválido").with_detail(e.to_string()))
}

/// Archivo del índice ya validado y listo para descargar.
struct PackJob {
    rel: String,
    dest: PathBuf,
    url: String,
    sha1: Option<String>,
    sha512: Option<String>,
    size: u64,
}

/// Overrides de `overrides/` y luego `client-overrides/` (que gana). Devuelve (escritos, conservados).
/// Un archivo existente que el pack anterior no escribió es del usuario y no se sobrescribe.
fn extract_overrides(
    pack: &Path,
    game_dir: &Path,
    previous: &HashSet<String>,
    cancel: &CancelToken,
) -> KpResult<(Vec<String>, Vec<String>)> {
    let file = std::fs::File::open(pack).map_err(|e| KpError::from_io("No se pudo abrir el modpack", &e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(zip_err)?;
    let mut written: Vec<String> = Vec::new();
    let mut written_set: HashSet<String> = HashSet::new();
    let mut kept: Vec<String> = Vec::new();
    for prefix in ["overrides/", "client-overrides/"] {
        for i in 0..zip.len() {
            cancel.check()?;
            let mut entry = zip.by_index(i).map_err(zip_err)?;
            if entry.is_dir() {
                continue;
            }
            let name = String::from_utf8_lossy(entry.name_raw()).into_owned();
            let Some(raw) = name.strip_prefix(prefix) else { continue };
            if is_symlink_mode(entry.unix_mode()) {
                return Err(invalid("El modpack contiene un enlace no permitido").with_detail(name.clone()));
            }
            let rel = safe_rel(raw).ok_or_else(|| invalid("Ruta no válida en overrides").with_detail(name.clone()))?;
            if is_protected(&rel) {
                kept.push(rel);
                continue;
            }
            let target = join_rel(game_dir, &rel);
            let managed = previous.contains(&rel) || written_set.contains(&rel);
            if target.exists() && !managed {
                kept.push(rel);
                continue;
            }
            if entry.size() > MAX_ENTRY_BYTES {
                return Err(invalid("Una entrada del modpack supera el tamaño permitido").with_detail(name.clone()));
            }
            // Copia en streaming (sin cargar la entrada entera en RAM) a un temporal y `rename` (H1-04).
            let declared = entry.size();
            write_stream_atomic(&target, &mut entry, declared, MAX_ENTRY_BYTES)
                .map_err(|e| e.with_detail(name.clone()))?;
            if written_set.insert(rel.clone()) {
                written.push(rel);
            }
        }
    }
    Ok((written, kept))
}

/// Actualiza un modpack instalado con un `.mrpack` nuevo:
/// 1. Valida el pack nuevo (`mrpack::inspect`) y lee su índice.
/// 2. Descarga los archivos del índice para el cliente, verificados (sha1, o sha512 si no hay sha1).
/// 3. Extrae `overrides/` y `client-overrides/` sin pisar archivos del usuario.
/// 4. Borra lo que el pack anterior escribió y el nuevo ya no trae. Nunca toca mundos (`saves/`),
///    capturas, logs ni `options.txt`/`servers.dat`, ni archivos que el usuario añadió.
/// 5. Guarda el registro del modpack con los archivos nuevos.
///
/// `origin` es el proyecto y versión Modrinth del pack nuevo; `None` conserva el proyecto y deja la
/// versión sin dato. Si algo falla antes del paso 4, lo ya descargado no se revierte y el registro
/// anterior sigue vigente. Sin registro previo no se borra nada.
pub async fn update_modpack(
    game_dir: &Path,
    new_pack: &Path,
    origin: Option<&PackOrigin>,
    dl: &Downloader,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<ModpackUpdateReport> {
    cancel.check()?;
    let info = mrpack::inspect(new_pack)?;
    let index = read_index(new_pack)?;
    let previous = read_modpack_record(game_dir)?.unwrap_or_default();
    let previous_files: HashSet<String> = previous.files.iter().cloned().collect();
    std::fs::create_dir_all(game_dir).map_err(|e| KpError::from_io("No se pudo crear la carpeta del juego", &e))?;

    // 1) Índice del cliente.
    let mut jobs: Vec<PackJob> = Vec::new();
    let mut kept: Vec<String> = Vec::new();
    for f in index.files {
        if f.env.as_ref().and_then(|e| e.client.as_deref()) == Some("unsupported") {
            continue;
        }
        let rel = safe_rel(&f.path).ok_or_else(|| invalid("Ruta no válida en el modpack").with_detail(f.path.clone()))?;
        if is_protected(&rel) {
            kept.push(rel);
            continue;
        }
        let sha1 = f.hashes.sha1.map(|s| s.to_ascii_lowercase()).filter(|s| !s.is_empty());
        let sha512 = f.hashes.sha512.map(|s| s.to_ascii_lowercase()).filter(|s| !s.is_empty());
        if sha1.is_none() && sha512.is_none() {
            return Err(invalid("Archivo del modpack sin hash verificable").with_detail(rel));
        }
        let url = f
            .downloads
            .iter()
            .find(|u| mrpack::is_allowed_download_url(u))
            .cloned()
            .ok_or_else(|| invalid("Archivo del modpack sin URL HTTPS de un dominio permitido").with_detail(rel.clone()))?;
        jobs.push(PackJob {
            dest: join_rel(game_dir, &rel),
            rel,
            url,
            sha1,
            sha512,
            size: f.file_size,
        });
    }
    for job in &jobs {
        if let Some(parent) = job.dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| KpError::from_io("No se pudo crear una carpeta del modpack", &e))?;
        }
    }
    let batch: Vec<DownloadItem> = jobs
        .iter()
        .filter_map(|j| {
            j.sha1.as_ref().map(|sha1| DownloadItem {
                url: j.url.clone(),
                dest: j.dest.clone(),
                checksum: Some(Checksum::Sha1(sha1.clone())),
                size: (j.size > 0).then_some(j.size),
            })
        })
        .collect();
    if !batch.is_empty() {
        dl.fetch_all(batch, mrpack::STAGE_FILES, sink, cancel).await?;
    }
    // Con sha1 y sha512 en el índice, sha512 también se comprueba (el más fuerte; S5-13). Fuera del hilo async.
    let strong: Vec<(PathBuf, String, String)> = jobs
        .iter()
        .filter(|j| j.sha1.is_some())
        .filter_map(|j| j.sha512.as_ref().map(|e| (j.dest.clone(), e.clone(), j.rel.clone())))
        .collect();
    let bad = tokio::task::spawn_blocking(move || -> KpResult<Option<(PathBuf, String)>> {
        for (dest, expected, rel) in strong {
            if file_sha512(&dest)? != expected {
                return Ok(Some((dest, rel)));
            }
        }
        Ok(None)
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, "La verificación sha512 falló").with_detail(e.to_string()))??;
    if let Some((dest, rel)) = bad {
        remove_if_exists(&dest)?;
        return Err(KpError::new(ErrorCode::HashMismatch, "El hash sha512 del archivo no coincide").with_detail(rel));
    }
    // Sin sha1 no hay verificación en la descarga: se comprueba sha512 después (como mrpack.rs).
    for job in jobs.iter().filter(|j| j.sha1.is_none()) {
        let expected = job.sha512.clone().unwrap_or_default();
        if job.dest.is_file() && file_sha512(&job.dest)? == expected {
            continue;
        }
        remove_if_exists(&job.dest)?;
        let item = DownloadItem {
            url: job.url.clone(),
            dest: job.dest.clone(),
            checksum: None,
            size: (job.size > 0).then_some(job.size),
        };
        dl.fetch_one(&item, mrpack::STAGE_FILES, sink, cancel).await?;
        if file_sha512(&job.dest)? != expected {
            remove_if_exists(&job.dest)?;
            return Err(KpError::new(ErrorCode::HashMismatch, "El hash sha512 del archivo no coincide")
                .with_detail(job.rel.clone()));
        }
    }

    // 2) Overrides. Se hace en un hilo bloqueante porque es E/S de zip síncrona.
    cancel.check()?;
    sink.emit(kp_types::Event::StageStarted { stage: mrpack::STAGE_OVERRIDES.to_string() });
    let pack_owned = new_pack.to_path_buf();
    let game_owned = game_dir.to_path_buf();
    let previous_owned = previous_files.clone();
    let cancel_owned = cancel.clone();
    let (overrides_written, overrides_kept) = tokio::task::spawn_blocking(move || {
        extract_overrides(&pack_owned, &game_owned, &previous_owned, &cancel_owned)
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, "La extracción de overrides falló").with_detail(e.to_string()))??;
    sink.emit(kp_types::Event::StageFinished { stage: mrpack::STAGE_OVERRIDES.to_string() });
    kept.extend(overrides_kept);

    // 3) Archivos que el pack nuevo posee; lo que el anterior tenía y ya no está se borra.
    let owned: HashSet<String> = jobs
        .iter()
        .map(|j| j.rel.clone())
        .chain(overrides_written.iter().cloned())
        .collect();
    let mut removed: Vec<String> = Vec::new();
    for rel in &previous.files {
        // El registro vive en disco y se deserializa sin validar: se revalida cada ruta antes de borrar (H1-12).
        if owned.contains(rel) || is_protected(rel) || safe_rel(rel).is_none() {
            continue;
        }
        let path = join_rel(game_dir, rel);
        if path.is_file() {
            remove_if_exists(&path)?;
            removed.push(rel.clone());
        }
    }

    // 4) Registro nuevo.
    let mut files: Vec<String> = owned.into_iter().collect();
    files.sort();
    let record = ModpackRecord {
        project_id: origin.map(|o| o.project_id.clone()).or(previous.project_id.clone()),
        version_id: origin.map(|o| o.version_id.clone()),
        name: info.name.clone(),
        mc_version: info.mc_version.clone(),
        loader: info.loader.clone(),
        files,
        source: Some("modrinth".to_string()),
    };
    write_modpack_record(game_dir, &record)?;

    Ok(ModpackUpdateReport {
        name: info.name,
        mc_version: info.mc_version,
        loader: info.loader,
        files_indexed: jobs.len(),
        overrides_written: overrides_written.len(),
        removed,
        kept_user_files: kept,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    #[test]
    fn stream_atomic_copia_y_deja_sin_temporales() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("config/a.toml");
        let data = vec![9u8; 200_000];
        let n = write_stream_atomic(&target, &mut Cursor::new(data.clone()), data.len() as u64, 1 << 20).unwrap();
        assert_eq!(n, data.len() as u64);
        assert_eq!(std::fs::read(&target).unwrap(), data);
        let left: Vec<_> = std::fs::read_dir(dir.path().join("config")).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "solo el archivo final, sin temporales");
    }

    #[test]
    fn stream_atomic_detecta_cabecera_que_miente_y_no_pisa_el_destino() {
        // H1-04: si la cabecera declara menos de lo real (o más), antes se escribía un archivo truncado sin error.
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a.bin");
        std::fs::write(&target, b"original").unwrap();
        // Más datos que el máximo permitido.
        let e = write_stream_atomic(&target, &mut Cursor::new(vec![1u8; 100]), 100, 10).err().unwrap();
        assert_eq!(e.code, ErrorCode::InvalidMetadata);
        // Datos que no coinciden con el tamaño declarado.
        let e = write_stream_atomic(&target, &mut Cursor::new(vec![1u8; 50]), 80, 1000).err().unwrap();
        assert_eq!(e.code, ErrorCode::InvalidMetadata);
        assert_eq!(std::fs::read(&target).unwrap(), b"original", "el destino queda intacto");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "sin temporales");
    }

    #[test]
    fn extract_overrides_streaming_escribe_y_respeta_lo_del_usuario() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("p.mrpack");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&pack).unwrap());
        for (name, data) in [("overrides/config/nuevo.txt", &b"nuevo"[..]), ("overrides/config/usuario.txt", &b"del-pack"[..])] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        let game = dir.path().join("game");
        std::fs::create_dir_all(game.join("config")).unwrap();
        std::fs::write(game.join("config/usuario.txt"), b"mio").unwrap();
        let (written, kept) = extract_overrides(&pack, &game, &HashSet::new(), &CancelToken::new()).unwrap();
        assert_eq!(written, vec!["config/nuevo.txt".to_string()]);
        assert_eq!(kept, vec!["config/usuario.txt".to_string()]);
        assert_eq!(std::fs::read(game.join("config/nuevo.txt")).unwrap(), b"nuevo");
        assert_eq!(std::fs::read(game.join("config/usuario.txt")).unwrap(), b"mio");
    }
}
