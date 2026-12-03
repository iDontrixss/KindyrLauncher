//! Runtime gestionado de Java: si no hay uno válido en la carpeta gestionada, lo descarga
//! de Adoptium (Temurin), verifica su sha256 y lo instala de forma atómica.

use std::fs;
use std::io::{BufReader, Read, Write};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use kp_download::{Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult};
use serde::Deserialize;

use crate::{detect_with, inspect_home, parse_major, read_release, select, JavaRuntime, JavaSource, Search};

/// API pública de Adoptium (la URL base se puede inyectar en tests).
const ADOPTIUM_API: &str = "https://api.adoptium.net";
/// Tope del tamaño total descomprimido de un runtime.
pub const MAX_EXTRACTED_BYTES: u64 = 1024 * 1024 * 1024;
/// Carpeta, dentro de la gestionada, donde se guarda el paquete descargado.
const DOWNLOADS_DIR: &str = ".downloads";
/// Carpeta temporal de extracción, hermana de los runtimes instalados (una subcarpeta por major).
const STAGING_DIR: &str = ".staging";
/// Hosts desde los que se acepta `package.link` de la API de Adoptium (los binarios de Temurin viven en GitHub).
const PACKAGE_HOSTS: &[&str] = &["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];
const COPY_BUF: usize = 64 * 1024;

/// Garantiza un runtime gestionado del major pedido. Si ya hay uno válido de ese major en `managed_dir`
/// lo devuelve sin red. Si no: consulta Adoptium, descarga el JRE a `managed_dir/.downloads` verificando
/// su sha256, lo extrae en `managed_dir/temurin-<major>-<os>-<arch>/` y devuelve el runtime inspeccionado.
pub async fn ensure_runtime(
    dl: &Downloader,
    managed_dir: &Path,
    major: u32,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<JavaRuntime> {
    ensure_runtime_with_api(dl, managed_dir, major, ADOPTIUM_API, sink, cancel).await
}

/// Igual que [`ensure_runtime`] pero con la URL base de la API inyectable (para tests).
#[doc(hidden)]
pub async fn ensure_runtime_with_api(
    dl: &Downloader,
    managed_dir: &Path,
    major: u32,
    api_base: &str,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<JavaRuntime> {
    cancel.check()?;
    if let Some(rt) = find_managed(managed_dir, major) {
        return Ok(rt);
    }
    // Una instalación a la vez por major: dos lanzamientos que necesitan el mismo Java ausente no se pisan el
    // `.staging` ni el paquete descargado. Al obtener el candado se vuelve a comprobar (otro pudo terminar ya).
    let lock = install_lock(managed_dir, major);
    let _guard = lock.lock().await;
    cancel.check()?;
    if let Some(rt) = find_managed(managed_dir, major) {
        return Ok(rt);
    }

    let platform = current_platform().ok_or_else(|| {
        missing(major, format!("la plataforma {}/{} no está soportada", std::env::consts::OS, std::env::consts::ARCH))
    })?;
    let url = format!(
        "{}/v3/assets/latest/{major}/hotspot?architecture={}&image_type=jre&os={}&vendor=eclipse",
        api_base.trim_end_matches('/'),
        platform.arch,
        platform.os
    );
    let entries: Vec<AssetEntry> = dl.fetch_json(&url, None).await?;
    cancel.check()?;

    let package = entries
        .into_iter()
        .filter(|e| e.binary.image_type == "jre")
        .find_map(|e| e.binary.package)
        .ok_or_else(|| {
            missing(major, format!("Adoptium no publica un JRE de Java {major} para {}/{}", platform.os, platform.arch))
        })?;

    let checksum = package.checksum.trim().to_ascii_lowercase();
    if checksum.len() != 64 || !checksum.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "Checksum del JRE con formato inválido"));
    }
    let kind = ArchiveKind::from_name(&package.name).ok_or_else(|| {
        KpError::new(ErrorCode::InvalidMetadata, format!("Formato de paquete no soportado: {}", package.name))
    })?;
    check_file_name(&package.name)?;
    check_package_link(&package.link)?;

    let archive = managed_dir.join(DOWNLOADS_DIR).join(&package.name);
    let item = DownloadItem {
        url: package.link.clone(),
        dest: archive.clone(),
        checksum: Some(Checksum::Sha256(checksum)),
        size: Some(package.size),
    };
    dl.fetch_one(&item, "java-download", sink, cancel).await?;

    let job = InstallJob {
        archive: archive.clone(),
        kind,
        staging_root: managed_dir.join(STAGING_DIR).join(major.to_string()),
        final_dir: managed_dir.join(format!("temurin-{major}-{}-{}", platform.os, platform.arch)),
        major,
        cancel: cancel.clone(),
    };
    sink.emit(Event::StageStarted { stage: "java-extract".into() });
    let installed = tokio::task::spawn_blocking(move || install_blocking(job)).await;
    // El paquete ya verificado se borra pase lo que pase con la extracción.
    let _ = fs::remove_file(&archive);
    let rt = installed.map_err(|e| {
        KpError::new(ErrorCode::Unknown, "La instalación del runtime Java terminó de forma inesperada")
            .with_detail(e.to_string())
    })??;
    sink.emit(Event::StageFinished { stage: "java-extract".into() });
    Ok(rt)
}

/// Candado async por (carpeta gestionada, major) para serializar las instalaciones.
fn install_lock(managed_dir: &Path, major: u32) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<(PathBuf, u32), Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let mut map = LOCKS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    map.entry((managed_dir.to_path_buf(), major)).or_default().clone()
}

/// El enlace de descarga debe ser HTTPS de un host de GitHub (o `http` a 127.0.0.1/localhost, para los tests).
fn check_package_link(link: &str) -> KpResult<()> {
    let bad = || {
        KpError::new(ErrorCode::InvalidMetadata, "Adoptium devolvió un enlace de descarga no permitido")
            .with_detail(link.to_string())
    };
    let (https, rest) = match link.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, link.strip_prefix("http://").ok_or_else(bad)?),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains(['@', '\\']) {
        return Err(bad());
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => format!("[{}]", v6.split(']').next().unwrap_or("")),
        None => authority.split(':').next().unwrap_or("").to_string(),
    };
    let loopback = matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]");
    let known = PACKAGE_HOSTS.iter().any(|h| host.eq_ignore_ascii_case(h));
    if (https && known) || loopback {
        Ok(())
    } else {
        Err(bad())
    }
}

// ---------------------------------------------------------------------------
// API de Adoptium (solo los campos que usamos; el resto se ignora)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct AssetEntry {
    binary: AssetBinary,
}

#[derive(Debug, Deserialize)]
struct AssetBinary {
    #[serde(default)]
    image_type: String,
    package: Option<AssetPackage>,
}

#[derive(Debug, Deserialize)]
struct AssetPackage {
    name: String,
    link: String,
    checksum: String,
    size: u64,
}

#[derive(Debug, Clone, Copy)]
struct Platform {
    /// Valor de Adoptium: windows, linux, mac.
    os: &'static str,
    /// Valor de Adoptium: x64, aarch64.
    arch: &'static str,
}

fn current_platform() -> Option<Platform> {
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "linux" => "linux",
        "macos" => "mac",
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        _ => return None,
    };
    Some(Platform { os, arch })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveKind {
    Zip,
    TarGz,
}

impl ArchiveKind {
    fn from_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".zip") {
            Some(Self::Zip)
        } else if lower.ends_with(".tar.gz") {
            Some(Self::TarGz)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Instalación
// ---------------------------------------------------------------------------

/// Runtime gestionado ya presente y válido para `major`, sin tocar la red.
fn find_managed(managed_dir: &Path, major: u32) -> Option<JavaRuntime> {
    let found = detect_with(Search {
        managed: Some(managed_dir),
        java_home: None,
        path: None,
        system: false,
    });
    select(&found, major).ok().filter(|rt| rt.source == JavaSource::Managed)
}

struct InstallJob {
    archive: PathBuf,
    kind: ArchiveKind,
    staging_root: PathBuf,
    final_dir: PathBuf,
    major: u32,
    cancel: CancelToken,
}

/// Extrae en una carpeta temporal, valida y mueve el JDK a su sitio. Nunca deja una
/// carpeta final a medias: la carpeta final solo aparece con un `rename` completo.
fn install_blocking(job: InstallJob) -> KpResult<JavaRuntime> {
    let work = job.staging_root.join("work");
    let _ = fs::remove_dir_all(&job.staging_root);
    fs::create_dir_all(&work).map_err(|e| KpError::from_io("No se pudo crear la carpeta temporal", &e))?;

    let result = (|| -> KpResult<()> {
        extract_archive(&job.archive, job.kind, &work, &job.cancel)?;
        job.cancel.check()?;
        let home = find_java_home(&work)
            .ok_or_else(|| missing(job.major, "el paquete no contiene bin/java"))?;
        // Se valida la versión declarada en `release` sin ejecutar nada del paquete.
        let declared = read_release(&home).version.as_deref().and_then(parse_major);
        if declared != Some(job.major) {
            return Err(missing(job.major, format!("el paquete declara Java {declared:?}, no {}", job.major)));
        }
        inspect_home(&home, JavaSource::Managed)
            .ok_or_else(|| missing(job.major, "el paquete no contiene un runtime válido"))?;
        job.cancel.check()?;
        if job.final_dir.exists() {
            fs::remove_dir_all(&job.final_dir)
                .map_err(|e| KpError::from_io("No se pudo reemplazar el runtime anterior", &e))?;
        }
        fs::rename(&home, &job.final_dir)
            .map_err(|e| KpError::from_io("No se pudo instalar el runtime", &e))?;
        Ok(())
    })();

    let _ = fs::remove_dir_all(&job.staging_root);
    // Quita `.staging` si quedó vacía (no falla si otra instalación de otro major está usando su subcarpeta).
    if let Some(parent) = job.staging_root.parent() {
        let _ = fs::remove_dir(parent);
    }
    result?;
    inspect_home(&job.final_dir, JavaSource::Managed)
        .ok_or_else(|| missing(job.major, "el runtime instalado no es válido"))
}

/// Raíz del JDK dentro de la carpeta de extracción: la propia carpeta o un nivel más abajo
/// (los paquetes de Temurin traen una carpeta `jdk-XX.../`; en macOS, `Contents/Home`).
fn find_java_home(work: &Path) -> Option<PathBuf> {
    if work.join("bin").is_dir() {
        return Some(work.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(work)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter().find_map(|d| {
        if d.join("bin").is_dir() {
            Some(d)
        } else if d.join("Contents").join("Home").join("bin").is_dir() {
            Some(d.join("Contents").join("Home"))
        } else {
            None
        }
    })
}

// ---------------------------------------------------------------------------
// Extracción segura
// ---------------------------------------------------------------------------

fn extract_archive(archive: &Path, kind: ArchiveKind, dest: &Path, cancel: &CancelToken) -> KpResult<()> {
    fs::create_dir_all(dest).map_err(|e| KpError::from_io("No se pudo crear la carpeta de extracción", &e))?;
    match kind {
        ArchiveKind::Zip => extract_zip(archive, dest, cancel),
        ArchiveKind::TarGz => extract_tar_gz(archive, dest, cancel),
    }
}

fn extract_zip(archive: &Path, dest: &Path, cancel: &CancelToken) -> KpResult<()> {
    let file = fs::File::open(archive).map_err(|e| KpError::from_io("No se pudo abrir el paquete", &e))?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(bad_archive)?;

    // Primera pasada: el tamaño declarado no puede superar el tope.
    let mut declared = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(bad_archive)?;
        declared = declared.saturating_add(entry.size());
        if declared > MAX_EXTRACTED_BYTES {
            return Err(too_big());
        }
    }

    let mut total = 0u64;
    for i in 0..zip.len() {
        cancel.check()?;
        let mut entry = zip.by_index(i).map_err(bad_archive)?;
        let name = entry.name().map_err(bad_archive)?.to_string();
        let rel = safe_relative(&name).ok_or_else(|| unsafe_path(&name))?;
        let mode = entry.unix_mode();
        if mode.is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(link_not_allowed(&name));
        }
        let out = dest.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| KpError::from_io("No se pudo crear carpeta", &e))?;
            continue;
        }
        create_parent(&out)?;
        let mut file = fs::File::create(&out).map_err(|e| KpError::from_io("No se pudo escribir el runtime", &e))?;
        copy_limited(&mut entry, &mut file, &mut total, MAX_EXTRACTED_BYTES)?;
        drop(file);
        set_mode(&out, mode);
    }
    Ok(())
}

fn extract_tar_gz(archive: &Path, dest: &Path, cancel: &CancelToken) -> KpResult<()> {
    let file = fs::File::open(archive).map_err(|e| KpError::from_io("No se pudo abrir el paquete", &e))?;
    let gz = flate2::read::GzDecoder::new(BufReader::new(file));
    let mut tar = tar::Archive::new(gz);
    let mut total = 0u64;
    let mut links: Vec<PendingLink> = Vec::new();
    for entry in tar.entries().map_err(bad_archive)? {
        cancel.check()?;
        let mut entry = entry.map_err(bad_archive)?;
        let name = entry.path().map_err(bad_archive)?.display().to_string();
        let rel = safe_relative(&name).ok_or_else(|| unsafe_path(&name))?;
        let header = entry.header();
        let kind = header.entry_type();
        if kind.is_symlink() || kind.is_hard_link() {
            // Los enlaces no se crean al vuelo: se validan ahora y se crean al final (ver `create_links`),
            // para que ninguna entrada posterior se escriba a través de un enlace.
            let target = entry
                .link_name()
                .map_err(bad_archive)?
                .map(|t| t.to_string_lossy().into_owned())
                .ok_or_else(|| link_not_allowed(&name))?;
            if kind.is_symlink() {
                if !cfg!(unix) || !is_safe_symlink_target(&rel, &target) {
                    return Err(link_not_allowed(&name));
                }
                links.push(PendingLink::Symlink { rel, target });
            } else {
                // El destino de un enlace duro es una ruta del paquete (no relativa al enlace).
                let src = safe_relative(&target).ok_or_else(|| link_not_allowed(&name))?;
                links.push(PendingLink::Hard { rel, src });
            }
            continue;
        }
        let mode = header.mode().ok();
        let out = dest.join(&rel);
        if kind.is_dir() {
            fs::create_dir_all(&out).map_err(|e| KpError::from_io("No se pudo crear carpeta", &e))?;
            continue;
        }
        if !kind.is_file() {
            return Err(KpError::new(ErrorCode::Io, "El paquete contiene un tipo de entrada no permitido")
                .with_detail(name));
        }
        if total.saturating_add(entry.size()) > MAX_EXTRACTED_BYTES {
            return Err(too_big());
        }
        create_parent(&out)?;
        let mut file = fs::File::create(&out).map_err(|e| KpError::from_io("No se pudo escribir el runtime", &e))?;
        copy_limited(&mut entry, &mut file, &mut total, MAX_EXTRACTED_BYTES)?;
        drop(file);
        set_mode(&out, mode);
    }
    create_links(dest, &links)
}

/// Enlace de un `.tar.gz` ya validado, pendiente de crear cuando se hayan extraído todos los archivos.
#[cfg_attr(not(unix), allow(dead_code))]
enum PendingLink {
    /// Enlace simbólico: `rel` es su ruta dentro de `dest`; `target` es el destino tal cual viene (relativo).
    Symlink { rel: PathBuf, target: String },
    /// Enlace duro a otro archivo del paquete (`src`, ruta relativa a `dest`).
    Hard { rel: PathBuf, src: PathBuf },
}

/// Un destino de enlace simbólico es seguro si es relativo, sin barras invertidas ni NUL y, resuelto
/// léxicamente desde la carpeta del enlace, no sale de la carpeta de extracción. Un `..` que sobrepase la
/// raíz o un destino absoluto o con prefijo se rechazan. Los temurin traen enlaces como
/// `legal/java.base/ASSEMBLY_EXCEPTION -> ../java.base/ASSEMBLY_EXCEPTION`.
fn is_safe_symlink_target(link_rel: &Path, target: &str) -> bool {
    if target.is_empty() || target.contains(['\\', '\0']) {
        return false;
    }
    let mut stack: Vec<std::ffi::OsString> = link_rel
        .parent()
        .map(|p| {
            p.components()
                .filter_map(|c| match c {
                    Component::Normal(n) => Some(n.to_os_string()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    for component in Path::new(target).components() {
        match component {
            Component::Normal(n) => stack.push(n.to_os_string()),
            Component::CurDir => {}
            Component::ParentDir => {
                if stack.pop().is_none() {
                    return false;
                }
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

/// Crea los enlaces validados: primero los duros (el origen ya es un archivo normal extraído) y luego los
/// simbólicos (solo en Unix). Cada enlace comprueba que su carpeta real queda dentro de `dest` y, al final,
/// se verifica que ninguno resuelve fuera de `dest` (la validación léxica no ve cadenas de enlaces); si
/// alguno escapa, se quitan los creados y se rechaza el paquete.
fn create_links(dest: &Path, links: &[PendingLink]) -> KpResult<()> {
    if links.is_empty() {
        return Ok(());
    }
    let canon_dest = fs::canonicalize(dest).map_err(|e| KpError::from_io("No se pudo resolver la carpeta de extracción", &e))?;
    let inside = |p: &Path| fs::canonicalize(p).map(|c| c.starts_with(&canon_dest)).unwrap_or(false);
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut symlinks: Vec<PathBuf> = Vec::new();

    for link in links.iter().filter(|l| matches!(l, PendingLink::Hard { .. })) {
        let PendingLink::Hard { rel, src } = link else { continue };
        let (out, src_path) = (dest.join(rel), dest.join(src));
        let is_plain_file = fs::symlink_metadata(&src_path).map(|m| m.is_file()).unwrap_or(false);
        if !is_plain_file || !inside(&src_path) {
            return Err(link_not_allowed(&rel.display().to_string()));
        }
        create_parent(&out)?;
        if out.symlink_metadata().is_ok() {
            return Err(link_not_allowed(&rel.display().to_string()));
        }
        // Sin enlaces duros (otro sistema de archivos), se copia el contenido.
        fs::hard_link(&src_path, &out)
            .or_else(|_| fs::copy(&src_path, &out).map(|_| ()))
            .map_err(|e| KpError::from_io("No se pudo crear un enlace del runtime", &e))?;
    }

    #[cfg(unix)]
    {
        for link in links {
            let PendingLink::Symlink { rel, target } = link else { continue };
            let out = dest.join(rel);
            let result = (|| -> KpResult<()> {
                create_parent(&out)?;
                if !out.parent().map(&inside).unwrap_or(false) || out.symlink_metadata().is_ok() {
                    return Err(link_not_allowed(&rel.display().to_string()));
                }
                std::os::unix::fs::symlink(target, &out)
                    .map_err(|e| KpError::from_io("No se pudo crear un enlace simbólico del runtime", &e))?;
                symlinks.push(out.clone());
                Ok(())
            })();
            if let Err(e) = result {
                remove_links(&symlinks);
                return Err(e);
            }
        }
    }

    // Verificación final: un enlace que resuelve y cae fuera de `dest` (por una cadena de enlaces) es un
    // escape. Los que no resuelven (colgantes) no pueden salir y se aceptan.
    for out in &symlinks {
        if let Ok(real) = fs::canonicalize(out) {
            if !real.starts_with(&canon_dest) {
                let name = out.strip_prefix(dest).unwrap_or(out).display().to_string();
                remove_links(&symlinks);
                return Err(link_not_allowed(&name));
            }
        }
    }
    Ok(())
}

/// Quita los enlaces creados, del último al primero: la ruta de uno puede pasar por otro anterior
/// (`p/q -> ..` y luego `p/q/r/s`), y si se quita antes el anterior la ruta deja de llevar al posterior.
fn remove_links(paths: &[PathBuf]) {
    for p in paths.iter().rev() {
        let _ = fs::remove_file(p);
    }
}

/// Convierte una ruta de un paquete en relativa y segura: sin raíz, prefijos ni `..`,
/// sin barras invertidas. `None` si no es segura.
fn safe_relative(name: &str) -> Option<PathBuf> {
    // `:` fuera: en Windows `C:x` cambia de unidad y `archivo:flujo` crea un flujo alterno NTFS.
    if name.contains(['\\', ':']) {
        return None;
    }
    let mut out = PathBuf::new();
    for component in Path::new(name).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Copia `reader` a `writer` contando bytes; falla si el total supera `limit`.
fn copy_limited<R: Read, W: Write>(reader: &mut R, writer: &mut W, total: &mut u64, limit: u64) -> KpResult<()> {
    let mut buf = vec![0u8; COPY_BUF];
    loop {
        let n = reader.read(&mut buf).map_err(bad_archive)?;
        if n == 0 {
            return Ok(());
        }
        *total = total.saturating_add(n as u64);
        if *total > limit {
            return Err(too_big());
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| KpError::from_io("No se pudo escribir el runtime", &e))?;
    }
}

fn create_parent(path: &Path) -> KpResult<()> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            fs::create_dir_all(parent).map_err(|e| KpError::from_io("No se pudo crear carpeta", &e))
        }
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: Option<u32>) {
    use std::os::unix::fs::PermissionsExt;
    if let Some(m) = mode {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(m & 0o777));
    }
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: Option<u32>) {}

fn check_file_name(name: &str) -> KpResult<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
    {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "Nombre de paquete inválido"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Errores
// ---------------------------------------------------------------------------

fn missing(major: u32, detail: impl Into<String>) -> KpError {
    KpError::new(ErrorCode::JavaMissing, format!("No se pudo obtener un runtime de Java {major}: {}.", detail.into()))
}

fn bad_archive(e: impl std::fmt::Display) -> KpError {
    KpError::new(ErrorCode::Io, "El paquete de Java está dañado o no es válido").with_detail(e.to_string())
}

fn unsafe_path(name: &str) -> KpError {
    KpError::new(ErrorCode::Io, "El paquete contiene una ruta no permitida").with_detail(name.to_string())
}

fn link_not_allowed(name: &str) -> KpError {
    KpError::new(ErrorCode::Io, "El paquete contiene enlaces no permitidos").with_detail(name.to_string())
}

fn too_big() -> KpError {
    KpError::new(ErrorCode::Io, "El runtime descomprimido supera el tamaño máximo permitido (1 GiB)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_relative_rejects_escapes() {
        assert_eq!(safe_relative("jdk/bin/java").unwrap(), PathBuf::from("jdk").join("bin").join("java"));
        assert_eq!(safe_relative("./a/b").unwrap(), PathBuf::from("a").join("b"));
        for bad in ["../evil", "a/../../evil", "/abs/evil", "a\\..\\evil", "..\\evil", "", "./"] {
            assert!(safe_relative(bad).is_none(), "debe rechazar {bad:?}");
        }
    }

    // ------------------------------------------------------------ enlaces de .tar.gz (L-05)

    #[test]
    fn symlink_target_validation() {
        let link = Path::new("jdk/legal/java.base/LICENSE");
        for ok in ["../java.base/LICENSE", "LICENSE2", "./a/b", "../../lib/x", "../.."] {
            assert!(is_safe_symlink_target(link, ok), "debe aceptar {ok:?}");
        }
        let link = Path::new("jdk/lib/enlace");
        for bad in ["", "/etc/passwd", "../../../etc", "../../../../x", "a/../../../../b", "a\\b", "..\\..\\..\\..", "a\0b"] {
            assert!(!is_safe_symlink_target(link, bad), "debe rechazar {bad:?}");
        }
        // Un enlace en la raíz no puede subir ni un nivel.
        assert!(!is_safe_symlink_target(Path::new("enlace"), ".."));
        assert!(is_safe_symlink_target(Path::new("enlace"), "bin/java"));
    }

    fn tar_gz(build: impl FnOnce(&mut tar::Builder<flate2::write::GzEncoder<Vec<u8>>>)) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        build(&mut tar);
        tar.into_inner().unwrap().finish().unwrap()
    }

    fn add_file(tar: &mut tar::Builder<flate2::write::GzEncoder<Vec<u8>>>, name: &str, data: &[u8], mode: u32) {
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(mode);
        tar.append_data(&mut h, name, data).unwrap();
    }

    fn add_link(tar: &mut tar::Builder<flate2::write::GzEncoder<Vec<u8>>>, kind: tar::EntryType, name: &str, target: &str) {
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(kind);
        h.set_size(0);
        h.set_mode(0o777);
        h.set_link_name(target).unwrap();
        tar.append_data(&mut h, name, std::io::empty()).unwrap();
    }

    /// Extrae `bytes` en `<tmp>/dest` y devuelve el resultado y las rutas.
    fn extract_bytes(bytes: &[u8]) -> (KpResult<()>, tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("pkg.tar.gz");
        fs::write(&archive, bytes).unwrap();
        let dest = tmp.path().join("dest");
        fs::create_dir_all(&dest).unwrap();
        let r = extract_tar_gz(&archive, &dest, &CancelToken::new());
        (r, tmp, dest)
    }

    #[cfg(unix)]
    #[test]
    fn tar_gz_accepts_safe_symlink_and_hardlink_keeping_mode() {
        use std::os::unix::fs::PermissionsExt;
        let bytes = tar_gz(|t| {
            add_file(t, "jdk/bin/java", b"#!java", 0o755);
            add_file(t, "jdk/legal/java.base/LICENSE", b"licencia", 0o644);
            add_link(t, tar::EntryType::Symlink, "jdk/legal/java.compiler/LICENSE", "../java.base/LICENSE");
            add_link(t, tar::EntryType::Link, "jdk/bin/java-copia", "jdk/bin/java");
        });
        let (r, _tmp, dest) = extract_bytes(&bytes);
        r.expect("los enlaces internos seguros deben aceptarse");
        let sym = dest.join("jdk/legal/java.compiler/LICENSE");
        assert!(fs::symlink_metadata(&sym).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_link(&sym).unwrap(), PathBuf::from("../java.base/LICENSE"));
        assert_eq!(fs::read(&sym).unwrap(), b"licencia");
        assert_eq!(fs::read(dest.join("jdk/bin/java-copia")).unwrap(), b"#!java");
        let mode = fs::metadata(dest.join("jdk/bin/java")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    #[test]
    fn tar_gz_rejects_symlink_that_escapes_dest() {
        for target in ["../../../etc", "/etc/passwd", "../../.."] {
            let bytes = tar_gz(|t| {
                add_file(t, "jdk/bin/java", b"x", 0o755);
                add_link(t, tar::EntryType::Symlink, "jdk/lib/enlace", target);
            });
            let (r, tmp, dest) = extract_bytes(&bytes);
            let err = r.expect_err("un enlace que escapa debe rechazarse");
            assert!(err.message.contains("enlaces no permitidos"), "{err}");
            assert!(fs::symlink_metadata(dest.join("jdk/lib/enlace")).is_err(), "no debe crearse");
            assert!(fs::symlink_metadata(tmp.path().join("enlace")).is_err());
        }
    }

    #[test]
    fn tar_gz_rejects_hardlink_to_unsafe_or_missing_source() {
        for src in ["../fuera", "/etc/passwd", "no/existe"] {
            let bytes = tar_gz(|t| {
                add_file(t, "jdk/bin/java", b"x", 0o755);
                add_link(t, tar::EntryType::Link, "jdk/bin/copia", src);
            });
            let (r, _tmp, dest) = extract_bytes(&bytes);
            assert!(r.is_err(), "debe rechazar el enlace duro a {src:?}");
            assert!(!dest.join("jdk/bin/copia").exists());
        }
    }

    #[cfg(unix)]
    #[test]
    fn tar_gz_rejects_escape_through_chain_of_links() {
        // `p/q -> ..` es seguro por sí solo; `p/q/r/s -> ../../..` también lo parece de forma léxica, pero
        // `p/q/r` es en realidad `dest/r` y el destino real queda fuera de `dest`.
        let bytes = tar_gz(|t| {
            add_file(t, "jdk/bin/java", b"x", 0o755);
            add_link(t, tar::EntryType::Symlink, "p/q", "..");
            add_link(t, tar::EntryType::Symlink, "p/q/r/s", "../../..");
        });
        let (r, _tmp, dest) = extract_bytes(&bytes);
        let err = r.expect_err("la cadena de enlaces que escapa debe rechazarse");
        assert!(err.message.contains("enlaces no permitidos"), "{err}");
        assert!(fs::symlink_metadata(dest.join("r/s")).is_err(), "los enlaces creados se deben quitar");
    }

    #[test]
    fn copy_limited_enforces_cap() {
        let data = [7u8; 100];
        let mut out = Vec::new();
        let mut total = 0;
        copy_limited(&mut &data[..], &mut out, &mut total, 100).unwrap();
        assert_eq!(out.len(), 100);

        let mut out = Vec::new();
        let mut total = 0;
        let err = copy_limited(&mut &data[..], &mut out, &mut total, 99).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
    }

    #[test]
    fn archive_kind_from_name() {
        assert_eq!(ArchiveKind::from_name("OpenJDK17U-jre_x64.zip"), Some(ArchiveKind::Zip));
        assert_eq!(ArchiveKind::from_name("OpenJDK17U-jre_x64.tar.gz"), Some(ArchiveKind::TarGz));
        assert_eq!(ArchiveKind::from_name("OpenJDK17U.msi"), None);
    }

    #[test]
    fn file_names_must_be_plain() {
        assert!(check_file_name("pkg.zip").is_ok());
        assert!(check_file_name("../pkg.zip").is_err());
        assert!(check_file_name("a\\b.zip").is_err());
        // `:` permitiría cambiar de unidad (`C:x.zip`) o crear un flujo alterno NTFS (`x.zip:evil`).
        assert!(check_file_name("C:evil.zip").is_err());
        assert!(check_file_name("x.zip:evil").is_err());
        assert!(check_file_name("OpenJDK21U-jre_x64_windows_hotspot_21.0.5_11.zip").is_ok());
    }

    #[test]
    fn safe_relative_rejects_colons() {
        for bad in ["C:evil", "dir/file:stream", "a/C:b"] {
            assert!(safe_relative(bad).is_none(), "debe rechazar {bad:?}");
        }
    }

    #[test]
    fn package_link_only_from_github_over_https_or_loopback() {
        for ok in [
            "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.5/x.zip",
            "https://objects.githubusercontent.com/github-production-release-asset/x",
            "https://release-assets.githubusercontent.com/x?y=1",
            "http://127.0.0.1:8080/files/x.zip",
            "http://localhost/files/x.zip",
        ] {
            assert!(check_package_link(ok).is_ok(), "debe aceptar {ok}");
        }
        for bad in [
            "http://github.com/x.zip",
            "https://evil.example/x.zip",
            "https://github.com.evil.example/x.zip",
            "https://user@github.com/x.zip",
            "https://github.com@evil.example/x.zip",
            "ftp://github.com/x.zip",
            "//github.com/x.zip",
            "",
        ] {
            assert!(check_package_link(bad).is_err(), "debe rechazar {bad}");
        }
    }
}
