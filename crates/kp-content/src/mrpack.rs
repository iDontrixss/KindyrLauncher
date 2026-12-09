//! Modpacks de Modrinth (`.mrpack`) para el prototipo Kindyr.
//!
//! Portado de la lógica del launcher de Electron (mismo proyecto, GPL-3.0-or-later):
//! lectura de `modrinth.index.json`, validación de rutas y de hosts, verificación de hash y
//! extracción de `overrides/` y `client-overrides/` con límites de entradas y de bytes.
//! Falla cerrado: cualquier entrada no válida rechaza el paquete entero.

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use kp_download::{Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, ErrorCode, EventSink, KpError, KpResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use url::Url;
use zip::ZipArchive;

const INDEX_FILE: &str = "modrinth.index.json";
const OVERRIDES_PREFIX: &str = "overrides/";
const CLIENT_OVERRIDES_PREFIX: &str = "client-overrides/";
/// Etapas de eventos: descarga de los archivos del índice y extracción de overrides.
pub const STAGE_FILES: &str = "pack-files";
pub const STAGE_OVERRIDES: &str = "pack-overrides";
const MAX_INDEX_BYTES: u64 = 10 * 1024 * 1024;
/// Hosts que la especificación de .mrpack permite para las descargas.
const DEFAULT_HOSTS: [&str; 4] = ["cdn.modrinth.com", "github.com", "raw.githubusercontent.com", "gitlab.com"];

/// Límites de extracción. Los tests los bajan; los valores por defecto son los de producción.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub max_entries: usize,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_entries: 20_000, max_entry_bytes: 512 << 20, max_total_bytes: 4 << 30 }
    }
}

/// Política de descarga. Producción: hosts de la especificación, solo https. Los tests usan un servidor local.
#[derive(Debug, Clone)]
pub(crate) struct Policy {
    pub hosts: Vec<String>,
    pub https_only: bool,
    pub limits: Limits,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            hosts: DEFAULT_HOSTS.iter().map(|h| h.to_string()).collect(),
            https_only: true,
            limits: Limits::default(),
        }
    }
}

/// Resumen de un modpack, obtenido sin extraer nada.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackInfo {
    pub name: String,
    pub version_id: String,
    pub mc_version: String,
    /// vanilla | fabric | quilt | forge | neoforge
    pub loader: String,
    pub loader_version: Option<String>,
    /// Archivos que se descargan para el cliente (se omiten los `env.client == "unsupported"`).
    pub files: usize,
    pub total_bytes: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    format_version: u32,
    #[serde(default)]
    game: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version_id: String,
    #[serde(default)]
    files: Vec<IndexFile>,
    #[serde(default)]
    dependencies: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexFile {
    path: String,
    #[serde(default)]
    hashes: Hashes,
    #[serde(default)]
    env: Option<Env>,
    #[serde(default)]
    downloads: Vec<String>,
    #[serde(default)]
    file_size: u64,
}

#[derive(Deserialize, Default)]
struct Hashes {
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    sha512: Option<String>,
}

#[derive(Deserialize)]
struct Env {
    #[serde(default)]
    client: Option<String>,
}

/// Archivo del índice ya validado.
struct PackFile {
    rel: String,
    sha1: Option<String>,
    sha512: Option<String>,
    url: String,
    size: u64,
}

struct ParsedPack {
    info: PackInfo,
    files: Vec<PackFile>,
}

fn invalid(msg: impl Into<String>) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, msg)
}

fn zip_err(e: impl std::fmt::Display) -> KpError {
    invalid("El .mrpack no es un ZIP válido o está dañado").with_detail(e.to_string())
}

/// Nombre tal cual viene en el ZIP, para mensajes de error (sin validar).
fn raw_name(entry: &zip::read::ZipFile<'_, impl Read>) -> String {
    String::from_utf8_lossy(entry.name_raw()).into_owned()
}

fn is_symlink_mode(mode: Option<u32>) -> bool {
    mode.is_some_and(|m| m & 0o170000 == 0o120000)
}

fn is_reserved_device(part: &str) -> bool {
    let base = part.split('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        base.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
            | "com1" | "com2" | "com3" | "com4" | "com5" | "com6" | "com7" | "com8" | "com9"
            | "lpt1" | "lpt2" | "lpt3" | "lpt4" | "lpt5" | "lpt6" | "lpt7" | "lpt8" | "lpt9"
    )
}

/// Ruta relativa segura dentro del juego: sin absolutas, sin `..`, sin `\`, sin dispositivos de Windows.
pub(crate) fn normalize_pack_path(value: &str) -> KpResult<String> {
    let bad = || invalid(format!("Ruta insegura en el modpack: {value:?}"));
    if value.is_empty()
        || value.starts_with('/')
        || value.chars().any(|c| c == '\0' || c == '\\' || c.is_control())
    {
        return Err(bad());
    }
    // Letra de unidad (C:) o flujo alternativo de NTFS (archivo:flujo).
    if value.as_bytes().get(1).copied() == Some(b':') || value.contains(':') {
        return Err(bad());
    }
    let mut parts = Vec::new();
    for part in value.split('/') {
        if part.is_empty() || part == ".." || is_reserved_device(part) {
            return Err(bad());
        }
        // Windows quita los puntos y espacios finales (`a.jar.` = `a.jar`) y no admite estos caracteres (S5-16).
        if part != "." && (part.ends_with('.') || part.ends_with(' ') || part.contains(['<', '>', '"', '|', '?', '*'])) {
            return Err(bad());
        }
        if part != "." {
            parts.push(part);
        }
    }
    if parts.is_empty() {
        return Err(bad());
    }
    Ok(parts.join("/"))
}

/// URL de descarga permitida: https (en producción), sin credenciales, de un host de la lista.
fn check_url(raw: &str, policy: &Policy) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let scheme_ok = if policy.https_only { url.scheme() == "https" } else { matches!(url.scheme(), "http" | "https") };
    if !scheme_ok || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    if policy.https_only && url.port().is_some() {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    if !policy.hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
        return None;
    }
    Some(url.to_string())
}

/// ¿Puede el launcher descargar desde esta URL según la especificación de .mrpack?
pub fn is_allowed_download_url(url: &str) -> bool {
    check_url(url, &Policy::default()).is_some()
}

/// ¿Es `url` https, sin credenciales ni puerto, y de uno de `hosts`? Misma comprobación que las descargas de un
/// modpack, para lo que no entra en la especificación (por ejemplo, el icono de un proyecto de Modrinth o CurseForge).
pub fn is_https_url_on_hosts(url: &str, hosts: &[&str]) -> bool {
    let policy = Policy { hosts: hosts.iter().map(|h| h.to_string()).collect(), https_only: true, limits: Limits::default() };
    check_url(url, &policy).is_some()
}

fn dep<'a>(deps: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    deps.get(key).map(|v| v.trim()).filter(|v| !v.is_empty())
}

fn validate_token(value: &str, max: usize, what: &str) -> KpResult<()> {
    let ok = !value.is_empty()
        && value.len() <= max
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'));
    if ok {
        Ok(())
    } else {
        Err(invalid(format!("{what} no válida en el modpack")).with_detail(value.to_string()))
    }
}

/// El instalador de Forge quiere solo el número de versión (`47.2.0`), sin el prefijo de Minecraft.
fn forge_version(mc: &str, raw: &str) -> String {
    raw.strip_prefix(&format!("{mc}-")).unwrap_or(raw).to_string()
}

/// Loader y su versión según `dependencies`. Orden de prioridad: fabric, quilt, neoforge, forge.
pub fn loader_from_dependencies(deps: &BTreeMap<String, String>) -> KpResult<(String, Option<String>)> {
    let mc = dep(deps, "minecraft").unwrap_or("");
    let (loader, version) = if let Some(v) = dep(deps, "fabric-loader") {
        ("fabric", v.to_string())
    } else if let Some(v) = dep(deps, "quilt-loader") {
        ("quilt", v.to_string())
    } else if let Some(v) = dep(deps, "neoforge") {
        ("neoforge", v.to_string())
    } else if let Some(v) = dep(deps, "forge") {
        ("forge", forge_version(mc, v))
    } else {
        return Ok(("vanilla".to_string(), None));
    };
    validate_token(&version, 64, "versión del loader")?;
    Ok((loader.to_string(), Some(version)))
}

const SHA1_EMPTY: &str = "da39a3ee5e6b4b0d3255bfef95601890afd80709";
const SHA512_EMPTY: &str =
    "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e";

/// ¿Los hashes declarados son los del contenido vacío? (el único caso en que `fileSize: 0` es legítimo).
fn is_empty_file_hash(sha1: Option<&str>, sha512: Option<&str>) -> bool {
    sha1.is_some_and(|h| h == SHA1_EMPTY) || sha512.is_some_and(|h| h == SHA512_EMPTY)
}

/// Hash opcional en hexadecimal de la longitud indicada; si está presente y no es válido, error.
fn hash_field(value: Option<&str>, len: usize) -> KpResult<Option<String>> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(v) if v.len() == len && v.bytes().all(|b| b.is_ascii_hexdigit()) => Ok(Some(v.to_ascii_lowercase())),
        Some(v) => Err(invalid("Hash con formato inválido en el modpack").with_detail(v.to_string())),
    }
}

fn parse_index(bytes: &[u8], policy: &Policy, fallback_name: &str) -> KpResult<ParsedPack> {
    let index: Index = serde_json::from_slice(bytes)
        .map_err(|e| invalid("modrinth.index.json es inválido").with_detail(e.to_string()))?;
    if index.format_version != 1 {
        return Err(invalid("Versión de formato de .mrpack no soportada").with_detail(index.format_version.to_string()));
    }
    if index.game.as_deref().is_some_and(|g| g != "minecraft") {
        return Err(invalid("El modpack no es de Minecraft"));
    }
    let mc = dep(&index.dependencies, "minecraft")
        .ok_or_else(|| invalid("El modpack no indica la versión de Minecraft"))?
        .to_string();
    validate_token(&mc, 32, "Versión de Minecraft")?;
    let (loader, loader_version) = loader_from_dependencies(&index.dependencies)?;
    if index.files.len() > policy.limits.max_entries {
        return Err(invalid("El índice del modpack tiene demasiados archivos"));
    }

    let mut seen = HashSet::new();
    let mut files = Vec::new();
    let mut total: u64 = 0;
    for f in index.files {
        if f.env.as_ref().and_then(|e| e.client.as_deref()) == Some("unsupported") {
            continue;
        }
        let rel = normalize_pack_path(&f.path)?;
        if !seen.insert(rel.to_ascii_lowercase()) {
            return Err(invalid("Dos archivos del modpack ocupan la misma ruta").with_detail(rel));
        }
        let sha1 = hash_field(f.hashes.sha1.as_deref(), 40)?;
        let sha512 = hash_field(f.hashes.sha512.as_deref(), 128)?;
        if sha1.is_none() && sha512.is_none() {
            return Err(invalid(format!("'{rel}' no tiene hash verificable (sha1/sha512 requerido)")));
        }
        // `fileSize` es obligatorio en la especificación y es el único tope de bytes de la descarga: con 0 no
        // habría límite (S5-14). Solo se admite 0 para el archivo vacío de verdad (por su hash).
        if f.file_size == 0 && !is_empty_file_hash(sha1.as_deref(), sha512.as_deref()) {
            return Err(invalid(format!("'{rel}' no declara fileSize (obligatorio en un .mrpack)")));
        }
        let url = f
            .downloads
            .iter()
            .find_map(|u| check_url(u, policy))
            .ok_or_else(|| invalid(format!("'{rel}' no tiene una URL HTTPS de un dominio permitido")))?;
        total = total
            .checked_add(f.file_size)
            .filter(|t| *t <= policy.limits.max_total_bytes)
            .ok_or_else(|| invalid("El contenido del modpack supera el límite total"))?;
        files.push(PackFile { rel, sha1, sha512, url, size: f.file_size });
    }

    let name = match index.name.trim() {
        "" => fallback_name.to_string(),
        n => n.to_string(),
    };
    let info = PackInfo {
        name,
        version_id: index.version_id,
        mc_version: mc,
        loader,
        loader_version,
        files: files.len(),
        total_bytes: total,
    };
    Ok(ParsedPack { info, files })
}

/// Lee el índice, comprobando el tamaño máximo.
fn read_bounded(reader: impl Read, max: u64) -> KpResult<Vec<u8>> {
    let mut buf = Vec::new();
    reader
        .take(max + 1)
        .read_to_end(&mut buf)
        .map_err(|e| KpError::from_io("No se pudo leer el modpack", &e))?;
    if buf.len() as u64 > max {
        return Err(invalid("El índice del modpack supera el tamaño permitido"));
    }
    Ok(buf)
}

/// Revisa todo el ZIP sin extraer: número de entradas, tamaños declarados, enlaces y rutas de overrides.
fn scan_archive<R: Read + Seek>(zip: &mut ZipArchive<R>, policy: &Policy) -> KpResult<u64> {
    if zip.len() > policy.limits.max_entries {
        return Err(invalid("El .mrpack contiene demasiadas entradas"));
    }
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(zip_err)?;
        if entry.is_dir() {
            continue;
        }
        if is_symlink_mode(entry.unix_mode()) {
            return Err(invalid("El .mrpack contiene un enlace no permitido").with_detail(raw_name(&entry)));
        }
        let size = entry.size();
        if size > policy.limits.max_entry_bytes {
            return Err(invalid("Una entrada del .mrpack supera el tamaño permitido").with_detail(raw_name(&entry)));
        }
        total = total.saturating_add(size);
        if total > policy.limits.max_total_bytes {
            return Err(invalid("El contenido del .mrpack supera el límite total"));
        }
        let name = entry.name().map_err(zip_err)?.into_owned();
        if let Some(rel) = name.strip_prefix(OVERRIDES_PREFIX).or_else(|| name.strip_prefix(CLIENT_OVERRIDES_PREFIX)) {
            normalize_pack_path(rel)?;
        }
    }
    Ok(total)
}

fn read_index<R: Read + Seek>(zip: &mut ZipArchive<R>) -> KpResult<Vec<u8>> {
    let entry = zip
        .by_name(INDEX_FILE)
        .map_err(|_| invalid("Archivo .mrpack inválido: falta modrinth.index.json"))?;
    read_bounded(entry, MAX_INDEX_BYTES)
}

fn parse_pack(mrpack: &Path, policy: &Policy) -> KpResult<ParsedPack> {
    let file = File::open(mrpack).map_err(|e| KpError::from_io("No se pudo abrir el modpack", &e))?;
    let mut zip = ZipArchive::new(file).map_err(zip_err)?;
    let zip_total = scan_archive(&mut zip, policy)?;
    let bytes = read_index(&mut zip)?;
    let fallback = mrpack.file_stem().and_then(|s| s.to_str()).unwrap_or("Modpack");
    let parsed = parse_index(&bytes, policy, fallback)?;
    // Presupuesto conjunto (S5-14): lo que se descarga (`files[]`) y lo que se extrae (overrides) comparten el tope
    // total, en vez de sumar dos presupuestos independientes.
    if parsed.info.total_bytes.saturating_add(zip_total) > policy.limits.max_total_bytes {
        return Err(invalid("El contenido del modpack (archivos y overrides) supera el límite total"));
    }
    Ok(parsed)
}

/// Lee y valida el índice de un .mrpack sin extraer nada.
pub fn inspect(mrpack: &Path) -> KpResult<PackInfo> {
    Ok(parse_pack(mrpack, &Policy::default())?.info)
}

/// Une una ruta relativa (ya normalizada, con `/`) a la carpeta de juego.
fn join_rel(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

/// Crea `dir` dentro de `root` y registra las carpetas que no existían, de arriba abajo.
fn ensure_dirs(root: &Path, dir: &Path, created: &mut Vec<PathBuf>) -> KpResult<()> {
    let mut missing = Vec::new();
    let mut cur = dir;
    while cur != root && !cur.exists() {
        missing.push(cur.to_path_buf());
        match cur.parent() {
            Some(p) => cur = p,
            None => break,
        }
    }
    for d in missing.iter().rev() {
        match std::fs::create_dir(d) {
            Ok(()) => created.push(d.clone()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(KpError::from_io("No se pudo crear una carpeta del modpack", &e)),
        }
    }
    Ok(())
}

/// Borra lo que esta operación creó: archivos (y sus .part) y carpetas vacías, de dentro a fuera.
fn rollback(files: &[PathBuf], dirs: &[PathBuf]) {
    for f in files {
        let _ = std::fs::remove_file(f);
        let mut part = f.as_os_str().to_owned();
        part.push(".part");
        let _ = std::fs::remove_file(PathBuf::from(part));
    }
    for d in dirs.iter().rev() {
        let _ = std::fs::remove_dir(d);
    }
}

fn file_sha512(path: &Path) -> KpResult<String> {
    let mut f = File::open(path).map_err(|e| KpError::from_io("No se pudo leer un archivo del modpack", &e))?;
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

/// Extrae `overrides/` y luego `client-overrides/` (esta gana si hay colisión) bajo `game_dir`.
fn extract_overrides(
    mrpack: &Path,
    game_dir: &Path,
    limits: Limits,
    cancel: &CancelToken,
    created_files: &mut Vec<PathBuf>,
    created_dirs: &mut Vec<PathBuf>,
) -> KpResult<()> {
    let file = File::open(mrpack).map_err(|e| KpError::from_io("No se pudo abrir el modpack", &e))?;
    let mut zip = ZipArchive::new(file).map_err(zip_err)?;
    let mut total: u64 = 0;
    let mut count: usize = 0;
    for prefix in [OVERRIDES_PREFIX, CLIENT_OVERRIDES_PREFIX] {
        for i in 0..zip.len() {
            cancel.check()?;
            let mut entry = zip.by_index(i).map_err(zip_err)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().map_err(zip_err)?.into_owned();
            let Some(raw) = name.strip_prefix(prefix).map(str::to_string) else {
                continue;
            };
            if is_symlink_mode(entry.unix_mode()) {
                return Err(invalid("El .mrpack contiene un enlace no permitido"));
            }
            let rel = normalize_pack_path(&raw)?;
            count += 1;
            if count > limits.max_entries {
                return Err(invalid("El .mrpack contiene demasiadas entradas"));
            }
            let cap = limits.max_entry_bytes.min(limits.max_total_bytes.saturating_sub(total));
            let dest = join_rel(game_dir, &rel);
            if let Some(parent) = dest.parent() {
                ensure_dirs(game_dir, parent, created_dirs)?;
            }
            if !dest.exists() {
                created_files.push(dest.clone());
            }
            let mut out = File::create(&dest).map_err(|e| KpError::from_io("No se pudo escribir un override", &e))?;
            let copied = std::io::copy(&mut (&mut entry).take(cap + 1), &mut out)
                .map_err(|e| KpError::from_io("No se pudo escribir un override", &e))?;
            drop(out);
            if copied > cap {
                return Err(invalid("Un override del modpack supera el tamaño permitido").with_detail(rel));
            }
            total += copied;
        }
    }
    Ok(())
}

async fn run_install(
    dl: &Downloader,
    mrpack: &Path,
    game_dir: &Path,
    policy: &Policy,
    pack: &ParsedPack,
    sink: &dyn EventSink,
    cancel: &CancelToken,
    created_files: &mut Vec<PathBuf>,
    created_dirs: &mut Vec<PathBuf>,
) -> KpResult<()> {
    let mut items = Vec::new();
    for f in &pack.files {
        let dest = join_rel(game_dir, &f.rel);
        if let Some(parent) = dest.parent() {
            ensure_dirs(game_dir, parent, created_dirs)?;
        }
        // Sin sha1 no hay verificación en la descarga: se comprueba sha512 después.
        // Un archivo previo que no coincide se sustituye; si coincide, no se descarga.
        if f.sha1.is_none() && dest.is_file() {
            if f.sha512.as_deref() == Some(file_sha512(&dest)?.as_str()) {
                continue;
            }
            std::fs::remove_file(&dest).map_err(|e| KpError::from_io("No se pudo reemplazar un archivo del modpack", &e))?;
        }
        if !dest.exists() {
            created_files.push(dest.clone());
        }
        items.push(DownloadItem {
            url: f.url.clone(),
            dest,
            checksum: f.sha1.clone().map(Checksum::Sha1),
            size: Some(f.size), // siempre > 0 salvo el archivo vacío (ver `parse_index`)
        });
    }
    dl.fetch_all(items, STAGE_FILES, sink, cancel).await?;

    // sha512 se verifica siempre que el índice lo traiga (S5-13), no solo cuando falta sha1: es el hash más
    // fuerte y los packs de Modrinth traen ambos. Es E/S y CPU síncronas, así que va fuera del hilo async.
    let to_check: Vec<(PathBuf, String, String)> = pack
        .files
        .iter()
        .filter_map(|f| f.sha512.as_ref().map(|expected| (join_rel(game_dir, &f.rel), expected.clone(), f.rel.clone())))
        .collect();
    let cancel_hash = cancel.clone();
    tokio::task::spawn_blocking(move || -> KpResult<()> {
        for (dest, expected, rel) in to_check {
            cancel_hash.check()?;
            if file_sha512(&dest)? != expected {
                return Err(KpError::new(ErrorCode::HashMismatch, "El hash sha512 del archivo no coincide").with_detail(rel));
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, "La verificación sha512 falló").with_detail(e.to_string()))??;

    cancel.check()?;
    sink.emit(kp_types::Event::StageStarted { stage: STAGE_OVERRIDES.to_string() });
    let mrpack = mrpack.to_path_buf();
    let game = game_dir.to_path_buf();
    // Los overrides solo disponen de lo que dejan los archivos descargados (presupuesto conjunto, S5-14).
    let mut limits = policy.limits;
    limits.max_total_bytes = limits.max_total_bytes.saturating_sub(pack.info.total_bytes);
    let cancel_task = cancel.clone();
    let mut files = std::mem::take(created_files);
    let mut dirs = std::mem::take(created_dirs);
    let (files, dirs, result) = tokio::task::spawn_blocking(move || {
        let r = extract_overrides(&mrpack, &game, limits, &cancel_task, &mut files, &mut dirs);
        (files, dirs, r)
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, "La extracción de overrides falló").with_detail(e.to_string()))?;
    *created_files = files;
    *created_dirs = dirs;
    result?;
    sink.emit(kp_types::Event::StageFinished { stage: STAGE_OVERRIDES.to_string() });
    Ok(())
}

pub(crate) async fn install_with(
    dl: &Downloader,
    mrpack: &Path,
    game_dir: &Path,
    policy: &Policy,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<PackInfo> {
    cancel.check()?;
    let pack = parse_pack(mrpack, policy)?;
    std::fs::create_dir_all(game_dir).map_err(|e| KpError::from_io("No se pudo crear la carpeta del juego", &e))?;
    let mut created_files = Vec::new();
    let mut created_dirs = Vec::new();
    let result = run_install(dl, mrpack, game_dir, policy, &pack, sink, cancel, &mut created_files, &mut created_dirs).await;
    match result {
        Ok(()) => Ok(pack.info),
        Err(e) => {
            rollback(&created_files, &created_dirs);
            Err(e)
        }
    }
}

/// Descarga los archivos del índice a `game_dir` (verificando hash) y extrae `overrides/` y
/// `client-overrides/` encima. Etapas: "pack-files", "pack-overrides". Si falla o se cancela,
/// borra lo que esta operación creó. Los archivos que ya existían y se sobrescriben no se restauran.
pub async fn install_into(
    dl: &Downloader,
    mrpack: &Path,
    game_dir: &Path,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<PackInfo> {
    install_with(dl, mrpack, game_dir, &Policy::default(), sink, cancel).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;
    use kp_types::NullSink;

    fn sha1_hex(data: &[u8]) -> String {
        use sha1::Digest as _;
        hex::encode(sha1::Sha1::digest(data))
    }

    fn sha512_hex(data: &[u8]) -> String {
        hex::encode(Sha512::digest(data))
    }

    /// Servidor HTTP mínimo: sirve `files` por ruta y responde 404 al resto.
    fn serve(files: HashMap<String, Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let files = Arc::new(files);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let files = Arc::clone(&files);
                std::thread::spawn(move || handle(stream, &files));
            }
        });
        format!("http://{addr}")
    }

    fn handle(mut stream: TcpStream, files: &HashMap<String, Vec<u8>>) {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
            match stream.read(&mut byte) {
                Ok(1) => head.push(byte[0]),
                _ => return,
            }
        }
        let text = String::from_utf8_lossy(&head).to_string();
        let path = text.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/").to_string();
        let response = match files.get(&path) {
            Some(body) => {
                let mut r = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
                r.extend_from_slice(body);
                r
            }
            None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        };
        let _ = stream.write_all(&response);
    }

    fn build_pack(entries: &[(&str, Vec<u8>)]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.mrpack");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        for (name, data) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        (dir, path)
    }

    fn index_json(files: serde_json::Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": "1.0.0",
            "name": "Pack Test",
            "files": files,
            "dependencies": { "minecraft": "1.21.1", "fabric-loader": "0.16.9" }
        }))
        .unwrap()
    }

    fn file_entry(path: &str, body: &[u8], url: &str) -> serde_json::Value {
        serde_json::json!({
            "path": path,
            "hashes": { "sha1": sha1_hex(body), "sha512": sha512_hex(body) },
            "env": { "client": "required", "server": "required" },
            "downloads": [url],
            "fileSize": body.len()
        })
    }

    /// Política de test: hosts locales y http, con los límites indicados.
    fn local_policy(limits: Limits) -> Policy {
        Policy { hosts: vec!["127.0.0.1".to_string()], https_only: false, limits }
    }

    fn downloader() -> Downloader {
        Downloader::new(4).unwrap().with_retries(0)
    }

    #[tokio::test]
    async fn instala_pack_y_overrides_en_su_sitio() {
        let a = b"mod-a-bytes".to_vec();
        let b = b"mod-b-bytes".to_vec();
        let base = serve(HashMap::from([
            ("/mods/a.jar".to_string(), a.clone()),
            ("/mods/b.jar".to_string(), b.clone()),
        ]));
        let mut b_entry = file_entry("mods/b.jar", &b, &format!("{base}/mods/b.jar"));
        // Solo sha512: la descarga no verifica, lo hace install_with después.
        b_entry["hashes"] = serde_json::json!({ "sha512": sha512_hex(&b) });
        let index = index_json(serde_json::json!([
            file_entry("mods/a.jar", &a, &format!("{base}/mods/a.jar")),
            b_entry,
            {
                "path": "mods/server-only.jar",
                "hashes": {},
                "env": { "client": "unsupported", "server": "required" },
                "downloads": ["https://evil.example/x.jar"],
                "fileSize": 1
            }
        ]));
        let (_dir, pack) = build_pack(&[
            ("modrinth.index.json", index),
            ("overrides/options.txt", b"from-overrides".to_vec()),
            ("overrides/config/cfg.txt", b"cfg".to_vec()),
            ("client-overrides/options.txt", b"from-client".to_vec()),
        ]);
        let game = tempfile::tempdir().unwrap();
        let game_dir = game.path().join("minecraft");
        let info = install_with(&downloader(), &pack, &game_dir, &local_policy(Limits::default()), &NullSink, &CancelToken::new())
            .await
            .unwrap();

        assert_eq!(info.name, "Pack Test");
        assert_eq!(info.mc_version, "1.21.1");
        assert_eq!(info.loader, "fabric");
        assert_eq!(info.loader_version.as_deref(), Some("0.16.9"));
        assert_eq!(info.files, 2);
        assert_eq!(info.total_bytes, (a.len() + b.len()) as u64);
        assert_eq!(std::fs::read(game_dir.join("mods/a.jar")).unwrap(), a);
        assert_eq!(std::fs::read(game_dir.join("mods/b.jar")).unwrap(), b);
        assert_eq!(std::fs::read(game_dir.join("config/cfg.txt")).unwrap(), b"cfg");
        assert_eq!(std::fs::read(game_dir.join("options.txt")).unwrap(), b"from-client");
        assert!(!game_dir.join("mods/server-only.jar").exists());
    }

    #[tokio::test]
    async fn rechaza_rutas_con_dotdot() {
        let index = index_json(serde_json::json!([file_entry("../evil.jar", b"x", "https://cdn.modrinth.com/x.jar")]));
        let (_d, pack) = build_pack(&[("modrinth.index.json", index)]);
        let err = parse_pack(&pack, &Policy::default()).err().unwrap();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);

        let index = index_json(serde_json::json!([]));
        let (_d2, pack2) = build_pack(&[
            ("modrinth.index.json", index),
            ("overrides/../../escape.txt", b"x".to_vec()),
        ]);
        let err = inspect(&pack2).err().unwrap();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
        let game = tempfile::tempdir().unwrap();
        assert!(install_into(&downloader(), &pack2, &game.path().join("mc"), &NullSink, &CancelToken::new()).await.is_err());
        assert!(!game.path().join("escape.txt").exists());
    }

    #[test]
    fn rutas_absolutas_y_de_windows_rechazadas() {
        for bad in ["/etc/passwd", "C:/x.jar", "mods\\a.jar", "mods//a.jar", "mods/CON.txt", "mods/a.jar:stream", ".."] {
            assert!(normalize_pack_path(bad).is_err(), "debería rechazar {bad}");
        }
        assert_eq!(normalize_pack_path("./mods/a.jar").unwrap(), "mods/a.jar");
    }

    #[test]
    fn host_no_permitido_o_http_rechazado() {
        let base = "http://127.0.0.1:1";
        let index = index_json(serde_json::json!([file_entry("mods/a.jar", b"x", &format!("{base}/a.jar"))]));
        let (_d, pack) = build_pack(&[("modrinth.index.json", index)]);
        // Producción: ni http ni 127.0.0.1 valen.
        assert_eq!(parse_pack(&pack, &Policy::default()).err().unwrap().code, ErrorCode::InvalidMetadata);
        // Política con otros hosts: el de 127.0.0.1 queda fuera.
        let other = Policy { hosts: vec!["cdn.modrinth.com".to_string()], https_only: false, limits: Limits::default() };
        assert_eq!(parse_pack(&pack, &other).err().unwrap().code, ErrorCode::InvalidMetadata);
        assert!(is_allowed_download_url("https://cdn.modrinth.com/data/x/a.jar"));
        assert!(!is_allowed_download_url("https://user:pw@cdn.modrinth.com/a.jar"));
        assert!(!is_allowed_download_url("https://evil.example/a.jar"));
    }

    #[tokio::test]
    async fn hash_incorrecto_no_deja_archivos() {
        let a = b"good".to_vec();
        let c = b"bad-content".to_vec();
        let base = serve(HashMap::from([
            ("/mods/a.jar".to_string(), a.clone()),
            ("/mods/c.jar".to_string(), c.clone()),
        ]));
        let mut bad = file_entry("mods/c.jar", &c, &format!("{base}/mods/c.jar"));
        bad["hashes"]["sha1"] = serde_json::json!("0".repeat(40));
        let index = index_json(serde_json::json!([file_entry("mods/a.jar", &a, &format!("{base}/mods/a.jar")), bad]));
        let (_d, pack) = build_pack(&[("modrinth.index.json", index), ("overrides/x.txt", b"x".to_vec())]);
        let game = tempfile::tempdir().unwrap();
        let game_dir = game.path().join("mc");
        let err = install_with(&downloader(), &pack, &game_dir, &local_policy(Limits::default()), &NullSink, &CancelToken::new())
            .await
            .err()
            .unwrap();
        assert_eq!(err.code, ErrorCode::HashMismatch);
        assert!(!game_dir.join("mods").exists());
        assert!(!game_dir.join("x.txt").exists());
    }

    #[tokio::test]
    async fn sha512_incorrecto_se_rechaza() {
        let body = b"sha512-only".to_vec();
        let base = serve(HashMap::from([("/a.jar".to_string(), b"other-bytes".to_vec())]));
        let mut entry = file_entry("mods/a.jar", &body, &format!("{base}/a.jar"));
        entry["hashes"] = serde_json::json!({ "sha512": sha512_hex(&body) });
        let (_d, pack) = build_pack(&[("modrinth.index.json", index_json(serde_json::json!([entry])))]);
        let game = tempfile::tempdir().unwrap();
        let game_dir = game.path().join("mc");
        let err = install_with(&downloader(), &pack, &game_dir, &local_policy(Limits::default()), &NullSink, &CancelToken::new())
            .await
            .err()
            .unwrap();
        assert_eq!(err.code, ErrorCode::HashMismatch);
        assert!(!game_dir.join("mods/a.jar").exists());
    }

    #[test]
    fn indice_corrupto_o_ausente() {
        let (_d, corrupt) = build_pack(&[("modrinth.index.json", b"{no es json".to_vec())]);
        assert_eq!(inspect(&corrupt).err().unwrap().code, ErrorCode::InvalidMetadata);
        let (_d2, missing) = build_pack(&[("otro.txt", b"x".to_vec())]);
        assert_eq!(inspect(&missing).err().unwrap().code, ErrorCode::InvalidMetadata);
        let (_d3, no_mc) = build_pack(&[(
            "modrinth.index.json",
            serde_json::to_vec(&serde_json::json!({"formatVersion": 1, "files": [], "dependencies": {}})).unwrap(),
        )]);
        assert_eq!(inspect(&no_mc).err().unwrap().code, ErrorCode::InvalidMetadata);
    }

    #[test]
    fn loader_deducido_de_dependencies() {
        let case = |pairs: &[(&str, &str)]| {
            let deps: BTreeMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            loader_from_dependencies(&deps).unwrap()
        };
        assert_eq!(case(&[("minecraft", "1.21.1"), ("fabric-loader", "0.16.9")]), ("fabric".into(), Some("0.16.9".into())));
        assert_eq!(case(&[("minecraft", "1.21.1"), ("quilt-loader", "0.26.1")]), ("quilt".into(), Some("0.26.1".into())));
        assert_eq!(case(&[("minecraft", "1.21.1"), ("neoforge", "21.1.77")]), ("neoforge".into(), Some("21.1.77".into())));
        assert_eq!(case(&[("minecraft", "1.20.1"), ("forge", "1.20.1-47.2.0")]), ("forge".into(), Some("47.2.0".into())));
        assert_eq!(case(&[("minecraft", "1.20.1"), ("forge", "47.2.0")]), ("forge".into(), Some("47.2.0".into())));
        assert_eq!(case(&[("minecraft", "1.21.1")]), ("vanilla".into(), None));
    }

    #[tokio::test]
    async fn limites_de_entradas_y_tamano() {
        let index = index_json(serde_json::json!([]));
        let (_d, many) = build_pack(&[
            ("modrinth.index.json", index.clone()),
            ("overrides/a", b"1".to_vec()),
            ("overrides/b", b"2".to_vec()),
            ("overrides/c", b"3".to_vec()),
        ]);
        let tight = Policy { hosts: vec![], https_only: true, limits: Limits { max_entries: 3, ..Limits::default() } };
        assert_eq!(parse_pack(&many, &tight).err().unwrap().code, ErrorCode::InvalidMetadata);

        let (_d2, big) = build_pack(&[
            ("modrinth.index.json", index),
            ("overrides/gigante.bin", vec![7u8; 100]),
        ]);
        let small = Policy { hosts: vec![], https_only: true, limits: Limits { max_entry_bytes: 10, ..Limits::default() } };
        assert_eq!(inspect_with(&big, &small).err().unwrap().code, ErrorCode::InvalidMetadata);
        let game = tempfile::tempdir().unwrap();
        let limits = Limits { max_entry_bytes: 10, ..Limits::default() };
        let mut files = Vec::new();
        let mut dirs = Vec::new();
        let r = extract_overrides(&big, game.path(), limits, &CancelToken::new(), &mut files, &mut dirs);
        assert!(r.is_err());
    }

    fn inspect_with(path: &Path, policy: &Policy) -> KpResult<PackInfo> {
        Ok(parse_pack(path, policy)?.info)
    }

    #[tokio::test]
    async fn sha512_incorrecto_se_rechaza_aunque_el_sha1_sea_correcto() {
        // S5-13: antes solo se miraba sha512 cuando faltaba sha1.
        let body = b"mismo-sha1".to_vec();
        let base = serve(HashMap::from([("/a.jar".to_string(), body.clone())]));
        let mut entry = file_entry("mods/a.jar", &body, &format!("{base}/a.jar"));
        entry["hashes"]["sha512"] = serde_json::json!(sha512_hex(b"otros-bytes"));
        let (_d, pack) = build_pack(&[("modrinth.index.json", index_json(serde_json::json!([entry])))]);
        let game = tempfile::tempdir().unwrap();
        let game_dir = game.path().join("mc");
        let err = install_with(&downloader(), &pack, &game_dir, &local_policy(Limits::default()), &NullSink, &CancelToken::new())
            .await
            .err()
            .unwrap();
        assert_eq!(err.code, ErrorCode::HashMismatch);
        assert!(!game_dir.join("mods/a.jar").exists(), "el rollback quita lo descargado");
    }

    #[test]
    fn file_size_cero_solo_vale_para_el_archivo_vacio() {
        // S5-14: `fileSize: 0` dejaba la descarga sin tope de bytes.
        let body = b"contenido".to_vec();
        let mut entry = file_entry("mods/a.jar", &body, "https://cdn.modrinth.com/a.jar");
        entry["fileSize"] = serde_json::json!(0);
        let (_d, pack) = build_pack(&[("modrinth.index.json", index_json(serde_json::json!([entry])))]);
        assert_eq!(parse_pack(&pack, &Policy::default()).err().unwrap().code, ErrorCode::InvalidMetadata);
        // El archivo realmente vacío (hash del contenido vacío) sí se admite.
        let mut empty = file_entry("mods/vacio.txt", b"", "https://cdn.modrinth.com/v.txt");
        empty["fileSize"] = serde_json::json!(0);
        let (_d2, pack2) = build_pack(&[("modrinth.index.json", index_json(serde_json::json!([empty])))]);
        assert_eq!(parse_pack(&pack2, &Policy::default()).unwrap().files[0].size, 0);
    }

    #[test]
    fn archivos_y_overrides_comparten_el_presupuesto_total() {
        // S5-14: antes eran dos presupuestos independientes (hasta el doble del tope).
        let body = vec![1u8; 1000];
        let entry = file_entry("mods/a.jar", &body, "https://cdn.modrinth.com/a.jar");
        let (_d, pack) = build_pack(&[
            ("modrinth.index.json", index_json(serde_json::json!([entry]))),
            ("overrides/config/grande.bin", vec![2u8; 1000]),
        ]);
        let with_total = |max_total_bytes| Policy {
            hosts: vec!["cdn.modrinth.com".to_string()],
            https_only: true,
            limits: Limits { max_total_bytes, ..Limits::default() },
        };
        // 1000 (archivo) + ~1000 (override) + índice no caben en 2000, pero cada parte sola sí.
        assert_eq!(parse_pack(&pack, &with_total(2000)).err().unwrap().code, ErrorCode::InvalidMetadata);
        assert!(parse_pack(&pack, &with_total(4000)).is_ok());
    }

    #[test]
    fn rutas_con_punto_o_espacio_final_o_caracteres_prohibidos_se_rechazan() {
        for bad in ["mods/a.jar.", "config/x. ", "mods/a.jar ", "mods/a?.jar", "mods/a*.jar", "config/<x>.toml", "mods/a|b.jar"] {
            assert!(normalize_pack_path(bad).is_err(), "debería rechazar {bad:?}");
        }
        assert_eq!(normalize_pack_path("config/a.b.toml").unwrap(), "config/a.b.toml");
    }

    #[test]
    fn archivo_ilegible_no_es_zip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("falso.mrpack");
        std::fs::write(&path, b"<html>error</html>").unwrap();
        assert_eq!(inspect(&path).err().unwrap().code, ErrorCode::InvalidMetadata);
    }
}
