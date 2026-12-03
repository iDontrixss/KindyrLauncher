//! Instalación de Forge y NeoForge ejecutando su INSTALADOR OFICIAL (un jar) con el Java indicado.
//!
//! Portado de `main/launch/forge.js` y de la parte de loaders de `main/versions.js` del launcher
//! actual (mismo proyecto, GPL-3.0-or-later). Hechos verificados en vivo (2026-11-12):
//!
//! * Forge: metadatos en `maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml`,
//!   versiones `<mc>-<forge>` (los antiguos 1.7-1.12 a veces `<mc>-<forge>-<mc>` o `<mc>-<forge>-<x>`;
//!   el nombre del artefacto es siempre la cadena completa del metadato).
//! * NeoForge: metadatos en `maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml`;
//!   la versión NO contiene la de Minecraft: `21.1.266` -> 1.21.1, `21.0.x-beta` -> 1.21, `20.2.x-beta`
//!   -> 1.20.2; esquema nuevo (mayor >= 26): `26.1.2.126` -> 26.1.2 y `26.3.0.103` -> 26.3.
//! * Ambos publican `.sha1` y `.sha256` junto al jar. Ambos instaladores aceptan `--installClient <dir>`.
//! * Los instaladores escriben `<jar>.log` en el directorio de trabajo: se usa `root/meta/installers`.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use kp_download::{Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult, NullSink};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

pub const FORGE_MAVEN_BASE: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
pub const NEOFORGE_MAVEN_BASE: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";

/// Etapa estable que se emite mientras se ejecuta el instalador.
pub const STAGE: &str = "forge-installer";
/// Etapa de descarga del jar del instalador.
pub const STAGE_DOWNLOAD: &str = "forge-download";

const INSTALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const TAIL_LINES: usize = 15;
const MAX_LOG_LINES: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ForgeKind {
    Forge,
    NeoForge,
}

impl ForgeKind {
    fn base_url(self) -> &'static str {
        match self {
            ForgeKind::Forge => FORGE_MAVEN_BASE,
            ForgeKind::NeoForge => NEOFORGE_MAVEN_BASE,
        }
    }
    /// Nombre del artefacto Maven.
    fn artifact(self) -> &'static str {
        match self {
            ForgeKind::Forge => "forge",
            ForgeKind::NeoForge => "neoforge",
        }
    }
    fn label(self) -> &'static str {
        match self {
            ForgeKind::Forge => "Forge",
            ForgeKind::NeoForge => "NeoForge",
        }
    }
}

// ------------------------------------------------------------ análisis de versiones

/// Extrae las etiquetas `<version>` del bloque `<versions>` de un maven-metadata.xml.
pub fn parse_maven_versions(xml: &str) -> KpResult<Vec<String>> {
    let start = xml.find("<versions>").ok_or_else(|| invalid("maven-metadata sin <versions>"))?;
    let rest = &xml[start + "<versions>".len()..];
    let end = rest.find("</versions>").unwrap_or(rest.len());
    let mut out = Vec::new();
    let mut cur = &rest[..end];
    while let Some(i) = cur.find("<version>") {
        let after = &cur[i + "<version>".len()..];
        let Some(j) = after.find("</version>") else { break };
        let v = after[..j].trim();
        if !v.is_empty() {
            out.push(v.to_string());
        }
        cur = &after[j + "</version>".len()..];
    }
    if out.is_empty() {
        return Err(invalid("maven-metadata sin versiones"));
    }
    Ok(out)
}

fn invalid(msg: &str) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, msg)
}

/// Versión de Minecraft a la que pertenece una versión de NeoForge (None si es snapshot/alpha
/// o no se reconoce).
pub fn neoforge_minecraft_version(v: &str) -> Option<String> {
    let lower = v.to_ascii_lowercase();
    if v.contains('+') || lower.contains("alpha") || lower.contains("snapshot") {
        return None;
    }
    let core = v.split('-').next()?;
    let parts: Vec<&str> = core.split('.').collect();
    let num = |s: &str| -> Option<u64> {
        if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
            s.parse().ok()
        } else {
            None
        }
    };
    let a = num(parts.first()?)?;
    let b = num(parts.get(1)?)?;
    if a >= 26 {
        // Esquema nuevo: <mayor>.<menor>.<parche>.<build>
        let c = num(parts.get(2)?)?;
        num(parts.get(3)?)?;
        Some(if c == 0 { format!("{a}.{b}") } else { format!("{a}.{b}.{c}") })
    } else if a >= 1 {
        // Esquema 1.x: <x>.<parche>.<build> => 1.<x>[.<parche>]
        num(parts.get(2)?)?;
        Some(if b == 0 { format!("1.{a}") } else { format!("1.{a}.{b}") })
    } else {
        None
    }
}

/// `1.21.0` -> `1.21`, `26.1.0` -> `26.1` (así los nombra Mojang).
fn canonical_mc(mc: &str) -> String {
    mc.strip_suffix(".0").filter(|s| s.contains('.')).unwrap_or(mc).to_string()
}

/// Parte "forge" de `<mc>-<forge>[-<resto>]` de un artefacto de Forge.
fn forge_core<'a>(mc: &str, artifact: &'a str) -> &'a str {
    let rest = artifact.strip_prefix(mc).and_then(|r| r.strip_prefix('-')).unwrap_or(artifact);
    rest.split('-').next().unwrap_or(rest)
}

fn forge_matches(v: &str, mc: &str) -> bool {
    v.strip_prefix(mc)
        .and_then(|r| r.strip_prefix('-'))
        .is_some_and(|r| r.bytes().next().is_some_and(|b| b.is_ascii_digit()))
}

type OrderKey = (Vec<u64>, u8);

/// Clave de orden: segmentos numéricos y rango de calificador (release > beta).
fn order_key(core_and_qualifier: &str) -> OrderKey {
    let (core, qual) = match core_and_qualifier.split_once('-') {
        Some((c, q)) => (c, Some(q)),
        None => (core_and_qualifier, None),
    };
    let nums = core.split('.').map(|s| s.parse::<u64>().unwrap_or(0)).collect();
    (nums, if qual.is_some() { 0 } else { 1 })
}

fn cmp_keys(a: &OrderKey, b: &OrderKey) -> std::cmp::Ordering {
    let n = a.0.len().max(b.0.len());
    for i in 0..n {
        let x = a.0.get(i).copied().unwrap_or(0);
        let y = b.0.get(i).copied().unwrap_or(0);
        if x != y {
            return x.cmp(&y);
        }
    }
    a.1.cmp(&b.1)
}

/// Filtra las versiones de `kind` para `mc_version` y las ordena de la más nueva a la más antigua.
pub fn filter_loader_versions(kind: ForgeKind, mc_version: &str, all: &[String]) -> Vec<String> {
    let mut found: Vec<(OrderKey, String)> = match kind {
        ForgeKind::Forge => all
            .iter()
            .filter(|v| forge_matches(v, mc_version))
            .map(|v| (order_key(forge_core(mc_version, v)), v.clone()))
            .collect(),
        ForgeKind::NeoForge => {
            let want = canonical_mc(mc_version);
            all.iter()
                .filter(|v| neoforge_minecraft_version(v).as_deref() == Some(want.as_str()))
                .map(|v| (order_key(v), v.clone()))
                .collect()
        }
    };
    found.sort_by(|a, b| cmp_keys(&b.0, &a.0).then_with(|| b.1.cmp(&a.1)));
    found.dedup_by(|a, b| a.1 == b.1);
    found.into_iter().map(|(_, v)| v).collect()
}

// ------------------------------------------------------------------ red y caché

fn meta_cache_path(root: &Path, kind: ForgeKind) -> PathBuf {
    root.join("meta").join(format!("{}-maven-metadata.xml", kind.artifact()))
}

async fn remove_quiet(path: &Path) {
    let _ = tokio::fs::remove_file(path).await;
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let _ = tokio::fs::remove_file(PathBuf::from(part)).await;
}

fn is_http_404(e: &KpError) -> bool {
    e.code == ErrorCode::Network && e.detail.as_deref().is_some_and(|d| d.contains("HTTP 404"))
}

/// Descarga un archivo pequeño de texto (se refresca siempre: `fetch_one` omite archivos existentes).
async fn fetch_text(dl: &Downloader, url: &str, tmp: &Path, cancel: &CancelToken) -> KpResult<String> {
    remove_quiet(tmp).await;
    let item = DownloadItem { url: url.to_string(), dest: tmp.to_path_buf(), checksum: None, size: None };
    let r = dl.fetch_one(&item, "forge-meta", &NullSink, cancel).await;
    let out = match r {
        Ok(()) => tokio::fs::read(tmp)
            .await
            .map_err(|e| KpError::from_io("No se pudo leer el archivo descargado", &e))
            .map(|b| String::from_utf8_lossy(&b).into_owned()),
        Err(e) => Err(e),
    };
    remove_quiet(tmp).await;
    out
}

async fn all_versions(dl: &Downloader, root: &Path, kind: ForgeKind, base: &str) -> KpResult<Vec<String>> {
    let cache = meta_cache_path(root, kind);
    let tmp = {
        let mut s = cache.as_os_str().to_owned();
        s.push(".new");
        PathBuf::from(s)
    };
    let url = format!("{base}/maven-metadata.xml");
    match fetch_text(dl, &url, &tmp, &CancelToken::new()).await {
        Ok(xml) => {
            let versions = parse_maven_versions(&xml)?;
            if let Some(p) = cache.parent() {
                tokio::fs::create_dir_all(p)
                    .await
                    .map_err(|e| KpError::from_io("No se pudo crear la carpeta de caché", &e))?;
            }
            tokio::fs::write(&tmp, xml.as_bytes())
                .await
                .map_err(|e| KpError::from_io("No se pudo escribir la caché", &e))?;
            tokio::fs::rename(&tmp, &cache)
                .await
                .map_err(|e| KpError::from_io("No se pudo guardar la caché", &e))?;
            Ok(versions)
        }
        Err(e) if e.code == ErrorCode::Network && !is_http_404(&e) => match tokio::fs::read_to_string(&cache).await {
            Ok(xml) => parse_maven_versions(&xml),
            Err(_) => {
                let mut off = KpError::new(ErrorCode::Offline, "Sin conexión y sin metadatos de loader en caché");
                if let Some(d) = e.detail {
                    off = off.with_detail(d);
                }
                Err(off)
            }
        },
        Err(e) => Err(e),
    }
}

/// Versiones del loader disponibles para una versión de Minecraft, de la más nueva a la más antigua.
/// Usa caché en `root/meta` (para funcionar sin red si ya se consultó). Lista vacía -> `Ok(vec![])`.
///
/// Devuelve la cadena tal cual aparece en el Maven: Forge `"<mc>-<forge>"` (p. ej. `1.21.1-52.1.21`),
/// NeoForge `"21.1.266"`.
pub async fn loader_versions(dl: &Downloader, root: &Path, kind: ForgeKind, mc_version: &str) -> KpResult<Vec<String>> {
    loader_versions_at(dl, root, kind, mc_version, kind.base_url()).await
}

async fn loader_versions_at(
    dl: &Downloader,
    root: &Path,
    kind: ForgeKind,
    mc_version: &str,
    base: &str,
) -> KpResult<Vec<String>> {
    let all = all_versions(dl, root, kind, base).await?;
    Ok(filter_loader_versions(kind, mc_version, &all))
}

/// Promociones oficiales de Forge: `<mc>-recommended` y `<mc>-latest` -> versión del loader.
pub const FORGE_PROMOTIONS_URL: &str = "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";

/// Descarga el JSON de promociones de Forge. Sin red devuelve `None` (no es un error: se usa la lista).
pub async fn fetch_forge_promotions(dl: &Downloader, root: &Path) -> Option<String> {
    let meta = root.join("meta");
    let _ = tokio::fs::create_dir_all(&meta).await;
    let tmp = meta.join("forge-promotions_slim.json.new");
    fetch_text(dl, FORGE_PROMOTIONS_URL, &tmp, &CancelToken::new()).await.ok()
}

/// Versión por defecto de un loader para `mc_version`, a partir de la lista ya filtrada (la más nueva primero).
///
/// * Forge: `<mc>-recommended` de las promociones si está en la lista; si no, `<mc>-latest`; si no, la más nueva.
/// * NeoForge (no publica promociones): la más nueva sin sufijo de preversión (`-beta`, `-alpha`...); si solo
///   hay preversiones, la más nueva.
///
/// `promotions` es el texto de `promotions_slim.json` (o `None` si no se pudo obtener).
pub fn pick_default_version(kind: ForgeKind, mc_version: &str, filtered: &[String], promotions: Option<&str>) -> Option<String> {
    match kind {
        ForgeKind::Forge => {
            let promos: serde_json::Value = promotions.and_then(|p| serde_json::from_str(p).ok()).unwrap_or(serde_json::Value::Null);
            for key in ["recommended", "latest"] {
                let Some(build) = promos.get(format!("{mc_version}-{key}")).and_then(|v| v.as_str()) else { continue };
                let wanted = format!("{mc_version}-{build}");
                // Maven: "<mc>-<forge>", o en los antiguos "<mc>-<forge>-<x>".
                let found = filtered.iter().find(|v| **v == wanted || v.starts_with(&format!("{wanted}-")));
                if let Some(found) = found {
                    return Some(found.clone());
                }
            }
            filtered.first().cloned()
        }
        ForgeKind::NeoForge => filtered.iter().find(|v| !v.contains('-')).or_else(|| filtered.first()).cloned(),
    }
}

/// Versión por defecto del loader (ver `pick_default_version`). Lista vacía -> `Ok(None)`.
pub async fn default_loader_version(dl: &Downloader, root: &Path, kind: ForgeKind, mc_version: &str) -> KpResult<Option<String>> {
    let list = loader_versions(dl, root, kind, mc_version).await?;
    if list.is_empty() {
        return Ok(None);
    }
    let promotions = match kind {
        ForgeKind::Forge => fetch_forge_promotions(dl, root).await,
        ForgeKind::NeoForge => None,
    };
    Ok(pick_default_version(kind, mc_version, &list, promotions.as_deref()))
}

// ----------------------------------------------------------- inspección del instalador

#[derive(Debug, Clone, PartialEq, Eq)]
enum InstallerKind {
    /// Trae `version.json` con el id que generará.
    Modern { id: String },
    /// Era 1.7-1.12: sin `version.json`; no soporta `--installClient`. Se instala de forma nativa.
    Legacy,
}

/// Id de versión seguro como nombre de carpeta: sin separadores, `.`/`..`, `:` ni caracteres de control.
fn valid_version_id(id: &str) -> bool {
    !id.is_empty() && id != "." && id != ".." && !id.chars().any(|c| matches!(c, '/' | '\\' | ':') || c.is_control())
}

fn read_zip_entry(zip_path: &Path, name: &str, max: u64) -> Option<Vec<u8>> {
    let file = std::fs::File::open(zip_path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let entry = archive.by_name(name).ok()?;
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(entry, max), &mut buf).ok()?;
    Some(buf)
}

fn inspect_installer_sync(path: &Path) -> Option<InstallerKind> {
    if let Some(buf) = read_zip_entry(path, "version.json", 8 << 20) {
        let v: serde_json::Value = serde_json::from_slice(&buf).ok()?;
        let id = v.get("id")?.as_str()?.trim().to_string();
        if valid_version_id(&id) {
            return Some(InstallerKind::Modern { id });
        }
        return None;
    }
    let buf = read_zip_entry(path, "install_profile.json", 8 << 20)?;
    let v: serde_json::Value = serde_json::from_slice(&buf).ok()?;
    v.get("versionInfo")?.get("libraries")?.as_array()?;
    Some(InstallerKind::Legacy)
}

async fn inspect_installer(path: &Path) -> Option<InstallerKind> {
    let p = path.to_path_buf();
    tokio::task::spawn_blocking(move || inspect_installer_sync(&p)).await.ok().flatten()
}

// ----------------------------------------------------------------- instalación

fn installers_dir(root: &Path) -> PathBuf {
    root.join("meta").join("installers")
}

fn version_json_path(root: &Path, id: &str) -> PathBuf {
    root.join("versions").join(id).join(format!("{id}.json"))
}

/// ¿Existe versions/<id>/<id>.json, es JSON válido y tiene `inheritsFrom`?
async fn version_is_installed(root: &Path, id: &str) -> bool {
    match tokio::fs::read(version_json_path(root, id)).await {
        Ok(b) => serde_json::from_slice::<serde_json::Value>(&b)
            .ok()
            .is_some_and(|v| v.get("inheritsFrom").and_then(|x| x.as_str()).is_some_and(|s| !s.is_empty())),
        Err(_) => false,
    }
}

/// Ids que el instalador suele generar (para la comprobación idempotente sin descargar nada).
fn expected_ids(kind: ForgeKind, mc: &str, artifact: &str) -> Vec<String> {
    match kind {
        ForgeKind::NeoForge => vec![format!("neoforge-{artifact}")],
        ForgeKind::Forge => {
            let core = forge_core(mc, artifact);
            // Instaladores legacy: `<mc>-forge<artefacto>` (sin guion tras "forge").
            vec![format!("{mc}-forge-{core}"), format!("{mc}-forge{artifact}")]
        }
    }
}

fn id_sidecar(root: &Path, kind: ForgeKind, artifact: &str) -> PathBuf {
    installers_dir(root).join(format!("{}-{artifact}.id", kind.artifact()))
}

async fn find_installed_id(root: &Path, kind: ForgeKind, mc: &str, artifact: &str) -> Option<String> {
    let mut candidates = Vec::new();
    if let Ok(s) = tokio::fs::read_to_string(id_sidecar(root, kind, artifact)).await {
        let s = s.trim().to_string();
        if valid_version_id(&s) {
            candidates.push(s);
        }
    }
    candidates.extend(expected_ids(kind, mc, artifact));
    for id in candidates {
        if version_is_installed(root, &id).await {
            return Some(id);
        }
    }
    None
}

async fn resolve_artifact(
    dl: &Downloader,
    root: &Path,
    kind: ForgeKind,
    mc: &str,
    requested: Option<&str>,
    base: &str,
) -> KpResult<String> {
    let requested = requested.map(str::trim).filter(|s| !s.is_empty());
    match (kind, requested) {
        (ForgeKind::NeoForge, Some(v)) => Ok(v.strip_prefix("neoforge-").unwrap_or(v).to_string()),
        (ForgeKind::Forge, Some(v)) if forge_matches(v, mc) => Ok(v.to_string()),
        (ForgeKind::Forge, Some(v)) => {
            // Versión "pelada" (p. ej. 52.1.21): buscar la entrada completa; si no está, `<mc>-<v>`.
            let list = loader_versions_at(dl, root, kind, mc, base).await.unwrap_or_default();
            Ok(list.into_iter().find(|a| forge_core(mc, a) == v).unwrap_or_else(|| format!("{mc}-{v}")))
        }
        (_, None) => loader_versions_at(dl, root, kind, mc, base).await?.into_iter().next().ok_or_else(|| {
            KpError::new(
                ErrorCode::InstanceInvalid,
                format!("No hay versiones de {} para Minecraft {mc}", kind.label()),
            )
        }),
    }
}

/// Checksum publicado junto al jar (`kp_download::Downloader::published_checksum`): `.sha256` y, si no,
/// `.sha1`. Sin ninguno -> `InvalidMetadata` (el instalador no se ejecuta). En vivo, Forge y NeoForge
/// publican ambos para todas las versiones.
async fn published_checksum(dl: &Downloader, jar_url: &str, cancel: &CancelToken) -> KpResult<Checksum> {
    match dl.published_checksum(jar_url, cancel).await? {
        Some(c) => Ok(c),
        None => Err(KpError::new(
            ErrorCode::InvalidMetadata,
            "El Maven no publica checksum (.sha256/.sha1) para el instalador; no se ejecuta",
        )
        .with_detail(jar_url.to_string())),
    }
}

async fn ensure_launcher_profiles(root: &Path) -> KpResult<()> {
    let p = root.join("launcher_profiles.json");
    if tokio::fs::metadata(&p).await.is_ok() {
        return Ok(());
    }
    tokio::fs::create_dir_all(root)
        .await
        .map_err(|e| KpError::from_io("No se pudo crear la carpeta raíz", &e))?;
    tokio::fs::write(&p, br#"{"profiles":{},"settings":{}}"#)
        .await
        .map_err(|e| KpError::from_io("No se pudo crear launcher_profiles.json", &e))
}

/// Instala el loader en `root` ejecutando el instalador oficial con el Java indicado.
///
/// Si `loader_version` es `None` usa la más nueva de [`loader_versions`]. Para Forge acepta tanto
/// la versión completa del Maven (`1.21.1-52.1.21`) como la pelada (`52.1.21`). Idempotente: si
/// `versions/<id>/<id>.json` ya existe (JSON válido con `inheritsFrom`) no hace nada y devuelve el id.
/// El checksum (`.sha256`, o `.sha1`) del Maven es obligatorio; sin él falla con `InvalidMetadata`.
#[allow(clippy::too_many_arguments)]
pub async fn install(
    dl: &Downloader,
    root: &Path,
    java: &Path,
    kind: ForgeKind,
    mc_version: &str,
    loader_version: Option<&str>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<String> {
    install_at(dl, root, java, kind, mc_version, loader_version, sink, cancel, kind.base_url()).await
}

#[allow(clippy::too_many_arguments)]
async fn install_at(
    dl: &Downloader,
    root: &Path,
    java: &Path,
    kind: ForgeKind,
    mc_version: &str,
    loader_version: Option<&str>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
    base: &str,
) -> KpResult<String> {
    cancel.check()?;
    let mc = mc_version.trim();
    if mc.is_empty() {
        return Err(KpError::new(ErrorCode::InstanceInvalid, "Versión de Minecraft vacía"));
    }
    let artifact = resolve_artifact(dl, root, kind, mc, loader_version, base).await?;
    if artifact.contains(['/', '\\']) || artifact.contains("..") {
        return Err(KpError::new(ErrorCode::InstanceInvalid, "Versión de loader inválida").with_detail(artifact));
    }

    // (1) Idempotencia.
    if let Some(id) = find_installed_id(root, kind, mc, &artifact).await {
        sink.emit(Event::Log {
            level: "info".into(),
            message: format!("{} {artifact} ya instalado ({id})", kind.label()),
        });
        return Ok(id);
    }

    // Java: fallar antes de descargar nada.
    if java.parent().is_some_and(|p| !p.as_os_str().is_empty()) && !java.is_file() {
        return Err(KpError::new(ErrorCode::JavaMissing, "No se encuentra el ejecutable de Java")
            .with_detail(java.display().to_string()));
    }

    // (2) Descarga + verificación.
    let dir = installers_dir(root);
    let file_name = format!("{}-{artifact}-installer.jar", kind.artifact());
    let jar = dir.join(&file_name);
    let jar_url = format!("{base}/{artifact}/{file_name}");
    let checksum = published_checksum(dl, &jar_url, cancel).await?;
    let item = DownloadItem { url: jar_url, dest: jar.clone(), checksum: Some(checksum), size: None };
    dl.fetch_one(&item, STAGE_DOWNLOAD, sink, cancel).await?;
    let Some(inspected) = inspect_installer(&jar).await else {
        remove_quiet(&jar).await;
        return Err(KpError::new(
            ErrorCode::InvalidMetadata,
            "El instalador descargado no es válido (ZIP sin version.json ni install_profile.json usable)",
        ));
    };
    cancel.check()?;

    // (3) launcher_profiles.json.
    ensure_launcher_profiles(root).await?;

    // (4) Ejecutar (o instalar de forma nativa si es un instalador legacy).
    sink.emit(Event::StageStarted { stage: STAGE.into() });
    let id = match inspected {
        InstallerKind::Legacy => install_legacy(root, &jar, kind, &artifact, sink).await?,
        InstallerKind::Modern { id } => {
            run_installer(java, &jar, root, &dir, &file_name, sink, cancel, kind).await?;
            id
        }
    };
    sink.emit(Event::StageFinished { stage: STAGE.into() });

    // (5) Comprobar resultado.
    let final_id = if version_json_path(root, &id).is_file() {
        id
    } else {
        find_installed_id(root, kind, mc, &artifact).await.ok_or_else(|| {
            KpError::new(
                ErrorCode::InvalidMetadata,
                format!("El instalador terminó pero no apareció versions/{id}/{id}.json"),
            )
        })?
    };
    let _ = tokio::fs::write(id_sidecar(root, kind, &artifact), final_id.as_bytes()).await;
    Ok(final_id)
}

// ------------------------------------------------------------ ejecución del proceso

async fn kill_tree(child: &mut tokio::process::Child) {
    if let Some(pid) = child.id() {
        #[cfg(windows)]
        {
            let mut c = Command::new("taskkill");
            c.args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x0800_0000);
            let _ = c.status().await;
        }
        // El hijo es líder de su propio grupo (`process_group(0)` en `run_installer`): se señala el grupo
        // con la llamada al sistema. No con el comando `kill`: el de procps-ng 3.3.17 (Ubuntu 22.04)
        // interpreta mal `kill -KILL -<pgid>` y acaba señalando el grupo de quien lo llama.
        #[cfg(unix)]
        if pid > 1 && pid <= i32::MAX as u32 {
            // SAFETY: `kill` solo recibe enteros; el pid se validó arriba y en negativo nombra un grupo.
            unsafe {
                libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
            }
        }
    }
    let _ = child.kill().await;
}

fn spawn_reader<R>(r: R, tx: tokio::sync::mpsc::UnboundedSender<String>) -> tokio::task::JoinHandle<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut br = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match br.read_until(b'\n', &mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string();
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            }
        }
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_installer(
    java: &Path,
    jar: &Path,
    root: &Path,
    cwd: &Path,
    file_name: &str,
    sink: &dyn EventSink,
    cancel: &CancelToken,
    kind: ForgeKind,
) -> KpResult<()> {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut cmd = Command::new(java);
    cmd.arg("-jar")
        .arg(abs(jar))
        .arg("--installClient")
        .arg(abs(root))
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // El instalador es código de terceros: no hereda las variables KINDYR_* del launcher (p. ej. la clave de CurseForge).
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_ascii_uppercase().starts_with("KINDYR_") {
            cmd.env_remove(&name);
        }
    }
    // Dentro de un AppImage, el instalador no hereda las variables del AppRun (no-op en el resto de casos).
    for (k, v) in kp_types::child_env::current_child_env_changes() {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            KpError::new(ErrorCode::JavaMissing, "No se pudo ejecutar Java").with_detail(java.display().to_string())
        } else {
            KpError::from_io("No se pudo iniciar el instalador", &e)
        }
    })?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let readers = [
        spawn_reader(child.stdout.take().expect("stdout"), tx.clone()),
        spawn_reader(child.stderr.take().expect("stderr"), tx.clone()),
    ];
    drop(tx);

    let mut tail: VecDeque<String> = VecDeque::new();
    let mut log: Vec<String> = Vec::new();
    let mut record = |line: String, tail: &mut VecDeque<String>| {
        sink.emit(Event::Log { level: "info".into(), message: line.clone() });
        if !line.trim().is_empty() {
            tail.push_back(line.clone());
            if tail.len() > TAIL_LINES {
                tail.pop_front();
            }
        }
        if log.len() < MAX_LOG_LINES {
            log.push(line);
        }
    };

    let deadline = tokio::time::sleep(INSTALL_TIMEOUT);
    tokio::pin!(deadline);
    let mut poll = tokio::time::interval(Duration::from_millis(40));
    let outcome: KpResult<std::process::ExitStatus> = loop {
        tokio::select! {
            line = rx.recv() => {
                if let Some(l) = line { record(l, &mut tail); }
            }
            st = child.wait() => {
                break st.map_err(|e| KpError::from_io("Fallo esperando al instalador", &e));
            }
            _ = poll.tick() => {
                if cancel.is_cancelled() {
                    kill_tree(&mut child).await;
                    break Err(KpError::cancelled());
                }
            }
            _ = &mut deadline => {
                kill_tree(&mut child).await;
                break Err(KpError::new(ErrorCode::Unknown, "El instalador no terminó (timeout de 10 min)"));
            }
        }
    };
    // Vaciar lo que quede en los pipes (sin esperar a hijos que los hereden).
    while let Ok(Some(l)) = tokio::time::timeout(Duration::from_millis(300), rx.recv()).await {
        record(l, &mut tail);
    }
    for r in &readers {
        r.abort();
    }
    let _ = tokio::fs::write(cwd.join(format!("{file_name}.output.log")), log.join("\n")).await;

    let status = outcome?;
    if !status.success() {
        let code = status.code().map_or_else(|| "señal".to_string(), |c| c.to_string());
        let detail = tail.iter().cloned().collect::<Vec<_>>().join("\n");
        let mut e = KpError::new(
            ErrorCode::Unknown,
            format!("El instalador oficial de {} terminó con código {code}", kind.label()),
        );
        if !detail.is_empty() {
            e = e.with_detail(detail);
        }
        return Err(e);
    }
    Ok(())
}

// ------------------------------------------------------------ instalador legacy (nativo)

/// `group:artifact:version[:classifier][@ext]` -> ruta relativa estilo Maven.
fn maven_relative_path(coord: &str) -> Option<String> {
    let (coord, ext) = coord.split_once('@').unwrap_or((coord, "jar"));
    let p: Vec<&str> = coord.split(':').collect();
    if p.len() < 3 || p.iter().any(|s| s.is_empty() || s.contains(['/', '\\']) || *s == "..") {
        return None;
    }
    let (g, a, v) = (p[0], p[1], p[2]);
    let cl = p.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    Some(format!("{}/{a}/{v}/{a}-{v}{cl}.{ext}", g.replace('.', "/")))
}

async fn install_legacy(
    root: &Path,
    jar: &Path,
    kind: ForgeKind,
    artifact: &str,
    sink: &dyn EventSink,
) -> KpResult<String> {
    sink.emit(Event::Log {
        level: "info".into(),
        message: format!("Instalador legacy de {} {artifact}: instalación nativa (sin --installClient)", kind.label()),
    });
    let (jar, root) = (jar.to_path_buf(), root.to_path_buf());
    tokio::task::spawn_blocking(move || install_legacy_sync(&root, &jar))
        .await
        .map_err(|e| KpError::new(ErrorCode::Unknown, format!("Tarea interrumpida: {e}")))?
}

/// Tope del universal.jar extraído del instalador legacy.
const UNIVERSAL_MAX_BYTES: u64 = 256 << 20;

fn install_legacy_sync(root: &Path, jar: &Path) -> KpResult<String> {
    install_legacy_with_max(root, jar, UNIVERSAL_MAX_BYTES)
}

fn install_legacy_with_max(root: &Path, jar: &Path, max_bytes: u64) -> KpResult<String> {
    let io = |ctx: &str, e: std::io::Error| KpError::from_io(ctx, &e);
    let buf = read_zip_entry(jar, "install_profile.json", 8 << 20)
        .ok_or_else(|| invalid("El instalador no trae install_profile.json"))?;
    let profile: serde_json::Value =
        serde_json::from_slice(&buf).map_err(|_| invalid("install_profile.json corrupto"))?;
    let info = profile.get("versionInfo").ok_or_else(|| invalid("Sin versionInfo (formato legacy desconocido)"))?;
    let id = info.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let libs = info.get("libraries").and_then(|v| v.as_array());
    let Some(libs) = libs.filter(|_| valid_version_id(&id)) else {
        return Err(invalid("versionInfo sin id o librerías"));
    };
    if let Some(inh) = info.get("inheritsFrom").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        if !root.join("versions").join(inh).join(format!("{inh}.json")).is_file() {
            return Err(KpError::new(ErrorCode::InstanceInvalid, format!("Falta la base vanilla {inh}")));
        }
    }
    let universal = profile
        .pointer("/install/filePath")
        .and_then(|v| v.as_str())
        .and_then(|s| s.rsplit('/').next())
        .unwrap_or("")
        .to_string();
    if !(universal.starts_with("forge-") && universal.ends_with("-universal.jar")) {
        return Err(invalid("El instalador no declara su universal.jar"));
    }
    let lib = libs
        .iter()
        .filter_map(|l| l.get("name").and_then(|n| n.as_str()))
        .find(|n| n.starts_with("net.minecraftforge:forge:") || n.starts_with("net.minecraftforge:minecraftforge:"))
        .ok_or_else(|| invalid("versionInfo sin la librería Forge"))?;
    let rel = maven_relative_path(lib).ok_or_else(|| invalid("Coordenada Maven de Forge inválida"))?;

    let dest = rel.split('/').fold(root.join("libraries"), |p, s| p.join(s));
    std::fs::create_dir_all(dest.parent().unwrap_or(root)).map_err(|e| io("No se pudo crear libraries", e))?;
    let file = std::fs::File::open(jar).map_err(|e| io("No se pudo abrir el instalador", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| invalid("ZIP del instalador ilegible"))?;
    let entry = archive.by_name(&universal).map_err(|_| invalid("El instalador no trae el universal.jar"))?;
    // Un universal.jar por encima del tope es un error, no se trunca en silencio (quedaría una librería corrupta).
    let too_big = || invalid(&format!("El universal.jar supera el tope de {} MiB", max_bytes >> 20));
    if entry.size() > max_bytes {
        return Err(too_big());
    }
    let tmp = dest.with_extension("jar.tmp");
    let copied = {
        let mut out = std::fs::File::create(&tmp).map_err(|e| io("No se pudo escribir la librería", e))?;
        // `take(tope + 1)` detecta los zips que mienten sobre su tamaño declarado.
        std::io::copy(&mut std::io::Read::take(entry, max_bytes + 1), &mut out)
            .map_err(|e| io("No se pudo extraer el universal.jar", e))
    };
    match copied {
        Ok(n) if n > max_bytes => {
            let _ = std::fs::remove_file(&tmp);
            return Err(too_big());
        }
        Ok(_) => {}
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    }
    std::fs::rename(&tmp, &dest).map_err(|e| io("No se pudo guardar la librería", e))?;

    let vdir = root.join("versions").join(&id);
    std::fs::create_dir_all(&vdir).map_err(|e| io("No se pudo crear versions", e))?;
    let body = serde_json::to_vec_pretty(info).map_err(|_| invalid("versionInfo no serializable"))?;
    let json_path = vdir.join(format!("{id}.json"));
    let tmp = json_path.with_extension("json.tmp");
    std::fs::write(&tmp, body).map_err(|e| io("No se pudo escribir el json de versión", e))?;
    std::fs::rename(&tmp, &json_path).map_err(|e| io("No se pudo guardar el json de versión", e))?;
    Ok(id)
}

#[cfg(test)]
mod tests;
