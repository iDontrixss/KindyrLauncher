//! Instalación de versiones: JSON, client.jar, librerías, assets y configuración de logging.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use kp_download::{file_matches, Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult};
use serde::Deserialize;

use crate::model::{parse_version_json, VersionJson};
use crate::policy;
use crate::resolve::{invalid, merge, safe_component, MAX_CHAIN};
use crate::{list_versions_from, GamePaths};

pub const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const RESOURCES_BASE: &str = "https://resources.download.minecraft.net";

#[derive(Deserialize)]
struct AssetIndexFile {
    objects: HashMap<String, AssetObject>,
}
#[derive(Deserialize)]
struct AssetObject {
    hash: String,
    #[serde(default)]
    size: Option<u64>,
}

/// Elemento descargable con la política de integridad aplicada: URL HTTPS de un host oficial (o localhost en
/// tests), `sha1` con formato válido y, si el archivo viene de Mojang (piston/launcher/resources), `sha1`
/// obligatorio. `what` nombra el origen en los errores.
fn make_item(url: &str, dest: PathBuf, sha1: &Option<String>, size: Option<u64>, what: &str) -> KpResult<DownloadItem> {
    policy::check_url(url, what)?;
    let checksum = policy::parse_sha1(sha1, what)?;
    if checksum.is_none() && policy::requires_sha1(url) {
        return Err(invalid(format!("Falta el sha1 de {what}: es obligatorio para los archivos de Mojang"))
            .with_detail(url.to_string()));
    }
    Ok(DownloadItem { url: url.to_string(), dest, checksum, size })
}

fn warn(sink: &dyn EventSink, message: String) {
    sink.emit(Event::Log { level: "warn".into(), message });
}

/// Copia local del checksum publicado de una librería (`<dest>.checksum`), para revalidar sin red.
fn checksum_sidecar(dest: &Path) -> std::path::PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".checksum");
    s.into()
}

async fn read_checksum_sidecar(path: &Path) -> Option<Checksum> {
    let text = tokio::fs::read_to_string(path).await.ok()?;
    let mut it = text.split_whitespace();
    let (alg, hex) = (it.next()?, it.next()?.to_ascii_lowercase());
    match alg {
        "sha256" => Some(Checksum::Sha256(hex)),
        "sha1" => Some(Checksum::Sha1(hex)),
        _ => None,
    }
}

/// Best effort: si no se puede guardar, solo se pierde la copia para el modo sin conexión.
async fn write_checksum_sidecar(path: &Path, c: &Checksum) {
    if let Some(parent) = path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let line = match c {
        Checksum::Sha1(h) => format!("sha1 {h}\n"),
        Checksum::Sha256(h) => format!("sha256 {h}\n"),
    };
    let _ = tokio::fs::write(path, line).await;
}

/// SEC-06: las librerías sin hash en su JSON (Fabric y Quilt) toman el checksum que publica su Maven
/// (`<url>.sha256` o `.sha1`); así `fetch_all` verifica el archivo en disco y lo vuelve a descargar si no
/// coincide (revalidación en instalación y reparación). Con la red caída se usa la copia local del checksum.
///
/// Sin checksum verificable no se descarga nada: si el Maven no publica ninguno y el archivo ya está en disco
/// (p. ej. una librería que dejó el instalador de Forge) se conserva tal cual con un aviso; si no está, error
/// claro. Única excepción: `libraries.minecraft.net` (HTTPS), el origen por defecto de las librerías de Mojang.
/// Devuelve los elementos que hay que pasar a `fetch_all`.
async fn pin_published_checksums(
    dl: &Downloader,
    items: Vec<DownloadItem>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<Vec<DownloadItem>> {
    let mut out = Vec::with_capacity(items.len());
    for mut item in items {
        if item.checksum.is_some() {
            out.push(item);
            continue;
        }
        cancel.check()?;
        if policy::is_unhashed_tolerated(&item.url) {
            out.push(item);
            continue;
        }
        let sidecar = checksum_sidecar(&item.dest);
        let local = read_checksum_sidecar(&sidecar).await;
        let checksum = match dl.published_checksum(&item.url, cancel).await {
            Ok(Some(c)) => {
                write_checksum_sidecar(&sidecar, &c).await;
                Some(c)
            }
            Ok(None) => None,
            Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
            Err(e) => match local {
                Some(c) => Some(c),
                None => return Err(e),
            },
        };
        match checksum {
            Some(c) => {
                item.checksum = Some(c);
                out.push(item);
            }
            None => {
                let name = item.dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if file_matches(&item.dest, None, None).await {
                    warn(
                        sink,
                        format!("'{name}' no tiene checksum verificable en su Maven: se conserva el archivo existente sin revalidarlo"),
                    );
                } else {
                    return Err(KpError::new(
                        ErrorCode::InvalidMetadata,
                        format!("No se descarga '{name}': su Maven no publica un checksum verificable (.sha256/.sha1)"),
                    )
                    .with_detail(item.url.clone()));
                }
            }
        }
    }
    Ok(out)
}

/// ¿El alias del client.jar sigue siendo el mismo archivo que la fuente? Con enlace duro comparten metadatos;
/// si la fuente se descargó de nuevo (otro inodo y otra fecha) el alias queda obsoleto aunque el tamaño coincida.
fn alias_is_current(source: &Path, alias: &Path) -> bool {
    match (std::fs::metadata(source), std::fs::metadata(alias)) {
        (Ok(a), Ok(b)) if a.len() == b.len() => match (a.modified(), b.modified()) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        },
        _ => false,
    }
}

/// Crea (o rehace) el alias de `source`: enlace duro si se puede; si no, copia con la misma fecha de
/// modificación que la fuente (para que `alias_is_current` pueda compararlas).
fn refresh_alias(source: &Path, alias: &Path) -> KpResult<()> {
    if let Some(parent) = alias.parent() {
        std::fs::create_dir_all(parent).map_err(|e| KpError::from_io("No se pudo crear la carpeta de la versión", &e))?;
    }
    let _ = std::fs::remove_file(alias);
    if std::fs::hard_link(source, alias).is_err() {
        std::fs::copy(source, alias).map_err(|e| KpError::from_io("No se pudo preparar el jar del cliente", &e))?;
        if let Ok(modified) = std::fs::metadata(source).and_then(|m| m.modified()) {
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(alias) {
                let _ = f.set_modified(modified);
            }
        }
    }
    Ok(())
}

pub async fn install_version_from(
    dl: &Downloader,
    paths: &GamePaths,
    id: &str,
    sink: &dyn EventSink,
    cancel: &CancelToken,
    manifest_url: &str,
    resources_base: &str,
) -> KpResult<()> {
    // 1) JSON de la versión y de todos sus ancestros (el manifiesto solo se consulta si hace falta).
    let mut chain: Vec<(String, VersionJson)> = Vec::new();
    let mut seen = HashSet::new();
    let mut manifest: Option<Vec<crate::VersionRef>> = None;
    let mut cur = id.to_string();
    loop {
        cancel.check()?;
        safe_component(&cur, "el id de versión")?;
        if !seen.insert(cur.clone()) {
            return Err(invalid(format!("Ciclo en 'inheritsFrom' que involucra a la versión '{cur}'")));
        }
        if chain.len() >= MAX_CHAIN {
            return Err(invalid("Cadena 'inheritsFrom' demasiado profunda"));
        }
        let json_path = paths.version_json(&cur);
        // ¿Hay que (re)descargar el JSON? Falta, no parsea o su sha1 no coincide con el manifiesto conocido
        // (el ya cargado o el de la caché, sin red). Los JSON de loaders no están en el manifiesto: solo se
        // comprueba que parseen.
        let existing_error = if json_path.is_file() {
            match tokio::fs::read(&json_path).await {
                Ok(b) => parse_version_json(&b, &cur).err(),
                Err(e) => Some(KpError::from_io("No se pudo leer el JSON de versión", &e)),
            }
        } else {
            None
        };
        let mut redownload = !json_path.is_file() || existing_error.is_some();
        if !redownload {
            let known = match &manifest {
                Some(m) => m.iter().find(|v| v.id == cur).map(|v| v.sha1.clone()),
                None => crate::cached_manifest(paths).and_then(|m| m.into_iter().find(|v| v.id == cur)).map(|v| v.sha1),
            };
            if let Some(h) = known.filter(|h| h.len() == 40 && policy::is_hex_hash(h)) {
                let want = Checksum::Sha1(h.to_ascii_lowercase());
                redownload = !file_matches(&json_path, Some(&want), None).await;
            }
        }
        if !redownload {
            sink.emit(Event::StageStarted { stage: "version-json".into() });
            sink.emit(Event::StageFinished { stage: "version-json".into() });
        } else {
            if manifest.is_none() {
                manifest = Some(list_versions_from(dl, paths, manifest_url).await?);
            }
            let r = manifest.as_ref().and_then(|m| m.iter().find(|v| v.id == cur));
            let Some(r) = r else {
                // Un JSON dañado que el manifiesto no conoce (p. ej. el perfil de un loader) no se puede reparar.
                return Err(match existing_error {
                    Some(e) => e,
                    None => invalid(format!("Versión desconocida: '{cur}' no figura en el manifiesto")),
                });
            };
            let item = make_item(&r.url, json_path.clone(), &Some(r.sha1.clone()), None, "el JSON de versión")?;
            if json_path.is_file() {
                warn(
                    sink,
                    format!("El JSON de la versión '{cur}' está dañado o no coincide con el manifiesto: se descarga de nuevo"),
                );
                tokio::fs::remove_file(&json_path)
                    .await
                    .map_err(|e| KpError::from_io("No se pudo reemplazar el JSON de versión", &e))?;
            }
            dl.fetch_one(&item, "version-json", sink, cancel).await?;
        }
        let bytes = tokio::fs::read(&json_path)
            .await
            .map_err(|e| KpError::from_io("No se pudo leer el JSON de versión", &e))?;
        let v = parse_version_json(&bytes, &cur)?;
        let next = v.inherits_from.clone();
        chain.push((cur, v));
        match next {
            Some(p) => cur = p,
            None => break,
        }
    }
    let m = merge(&chain)?;
    for a in &m.dropped_args {
        warn(sink, format!("Argumento JVM descartado del JSON de versión por seguridad: {a}"));
    }

    // 2) client.jar (solo si alguna versión de la cadena lo declara).
    if let Some(c) = &m.client {
        let item = make_item(&c.url, paths.version_jar(&m.jar_id), &c.sha1, c.size, "client.jar")?;
        dl.fetch_one(&item, "client", sink, cancel).await?;
        // Copia con el nombre de la versión hija para los loaders que lo exigen (ver `client_jar_path`).
        if crate::resolve::needs_version_named_jar(&m) {
            let source = paths.version_jar(&m.jar_id);
            let alias = paths.version_jar(&m.id);
            // Se rehace si la fuente se descargó de nuevo (otra fecha), aunque el tamaño coincida.
            if !alias_is_current(&source, &alias) {
                refresh_alias(&source, &alias)?;
            }
        }
    } else {
        sink.emit(Event::Log {
            level: "info".into(),
            message: format!("La cadena de '{id}' no declara client.jar; se omite la etapa 'client'"),
        });
    }

    // 3) Librerías.
    let mut items: Vec<DownloadItem> = Vec::with_capacity(m.libs.len() + m.natives.len());
    for l in &m.libs {
        let what = format!("la librería {}", l.key);
        items.push(make_item(&l.url, paths.libraries_dir().join(&l.path), &l.sha1, l.size, &what)?);
    }
    // Jars de natives del formato antiguo (se extraen al final; no van al classpath).
    for n in &m.natives {
        let what = format!("los natives {}", n.path);
        items.push(make_item(&n.url, paths.libraries_dir().join(&n.path), &n.sha1, n.size, &what)?);
    }
    let items = pin_published_checksums(dl, items, sink, cancel).await?;
    dl.fetch_all(items, "libraries", sink, cancel).await?;

    // 4) Índice de assets y objetos.
    let index_path = paths.assets_dir().join("indexes").join(format!("{}.json", m.asset_index_id));
    match &m.asset_index {
        Some(a) if a.url.is_some() => {
            let item = make_item(a.url.as_deref().unwrap_or_default(), index_path.clone(), &a.sha1, a.size, "assetIndex")?;
            dl.fetch_one(&item, "asset-index", sink, cancel).await?;
        }
        _ => {
            if !file_matches(&index_path, None, None).await {
                return Err(invalid("Falta 'assetIndex.url' y el índice de assets no está en disco"));
            }
        }
    }
    let bytes = tokio::fs::read(&index_path)
        .await
        .map_err(|e| KpError::from_io("No se pudo leer el índice de assets", &e))?;
    let index: AssetIndexFile = serde_json::from_slice(&bytes).map_err(|e| {
        KpError::new(ErrorCode::InvalidMetadata, "Índice de assets inválido (campo 'objects')")
            .with_detail(e.to_string())
    })?;
    policy::check_url(resources_base, "la base de recursos de assets")?;
    let base = resources_base.trim_end_matches('/');
    let mut hashes: Vec<(&String, &AssetObject)> = index.objects.values().map(|o| (&o.hash, o)).collect();
    hashes.sort_by(|a, b| a.0.cmp(b.0));
    hashes.dedup_by(|a, b| a.0 == b.0);
    let mut items = Vec::with_capacity(hashes.len());
    for (hash, obj) in hashes {
        if hash.len() != 40 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(invalid(format!("Hash de asset inválido en el índice: '{hash}'")));
        }
        let h = hash.to_ascii_lowercase();
        items.push(DownloadItem {
            url: format!("{base}/{}/{h}", &h[..2]),
            dest: paths.assets_dir().join("objects").join(&h[..2]).join(&h),
            checksum: Some(Checksum::Sha1(h)),
            size: obj.size,
        });
    }
    dl.fetch_all(items, "assets", sink, cancel).await?;

    // Índices antiguos `virtual`: assets/virtual/<índice>/<ruta lógica> (`map_to_resources` se hace al lanzar,
    // porque depende de la carpeta de la instancia).
    {
        let parsed = crate::assets::parse_index(&bytes)?;
        if parsed.is_virtual {
            let (p, aid) = (paths.clone(), m.asset_index_id.clone());
            tokio::task::spawn_blocking(move || crate::assets::materialize_virtual(&p, &aid, &parsed))
                .await
                .map_err(|e| KpError::new(ErrorCode::Io, format!("Tarea de assets interrumpida: {e}")))??;
        }
    }

    // 5) Configuración de logging.
    if let Some(l) = &m.log {
        let fid = l.file.id.clone().ok_or_else(|| invalid("Falta 'logging.client.file.id'"))?;
        safe_component(&fid, "logging.client.file.id")?;
        let dest = paths.assets_dir().join("log_configs").join(fid);
        let item = make_item(&l.file.url, dest, &l.file.sha1, l.file.size, "logging")?;
        dl.fetch_one(&item, "log-config", sink, cancel).await?;
    }

    // Directorio de natives de la versión (vacío salvo en el formato antiguo, donde se extraen los jars).
    let nd: &Path = &paths.natives_dir(id);
    tokio::fs::create_dir_all(nd)
        .await
        .map_err(|e| KpError::from_io("No se pudo crear el directorio de natives", &e))?;
    if !m.natives.is_empty() {
        sink.emit(Event::StageStarted { stage: "natives".into() });
        let specs: Vec<crate::NativeSpec> = m
            .natives
            .iter()
            .map(|n| crate::NativeSpec { jar: paths.libraries_dir().join(&n.path), exclude: n.exclude.clone() })
            .collect();
        let dir = nd.to_path_buf();
        tokio::task::spawn_blocking(move || crate::natives::ensure_extracted(&dir, &specs))
            .await
            .map_err(|e| KpError::new(ErrorCode::Io, format!("Tarea de natives interrumpida: {e}")))??;
        sink.emit(Event::StageFinished { stage: "natives".into() });
    }
    Ok(())
}
