//! Mods y modpacks de CurseForge para el prototipo de Kindyr.
//!
//! Equivalente a `main/install/curseforge.js` e `import-pack.js` del launcher actual, con
//! resolución de dependencias obligatorias (que Kindyr todavía no hace para CurseForge).
//! Los mods instalados se registran en el mismo `kindyr-content.json` que Modrinth, con
//! `source = "curseforge"`. Las entradas de Modrinth no traen ese campo.
//! Diferencia: el modpack no se registra en el manifiesto (igual que en Kindyr).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use kp_curseforge::{
    pick_primary_file, CfFile, CurseForgeClient, INCOMPATIBLE_DEPENDENCY, MOD_CLASS_ID, REQUIRED_DEPENDENCY,
};
use kp_download::{Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use super::{
    dedupe, delete_entry_files, is_safe_filename, presence, remove_created, removal_closure, require_verified_download, Row,
    MANIFEST_VERSION, MODS_DIR, STAGE,
};

/// Valor de `source` en el manifiesto para los mods de CurseForge.
pub const SOURCE: &str = "curseforge";
const MANIFEST_FILE_IN_PACK: &str = "manifest.json";
const MAX_MANIFEST_BYTES: u64 = 10 * 1024 * 1024;
const MAX_OVERRIDE_ENTRY_BYTES: u64 = 512 << 20;
const MAX_OVERRIDES_TOTAL_BYTES: u64 = 2 << 30;
const DEFAULT_OVERRIDES: &str = "overrides";
const KNOWN_LOADERS: [&str; 4] = ["neoforge", "forge", "fabric", "quilt"];
/// Concurrencia por defecto y máxima para resolver y descargar archivos.
const MAX_CONCURRENT_LIMIT: usize = 20;

// ------------------------------------------------------------------ manifiesto

/// Entrada de `kindyr-content.json` para un mod. `source` solo está en las de CurseForge.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfManifestMod {
    pub project_id: String,
    pub title: String,
    /// Id del archivo de CurseForge (`CfFile::id`) en texto.
    pub version_id: String,
    pub version_number: String,
    pub filename: String,
    pub sha1: String,
    /// None = lo pidió el usuario; Some(id) = se instaló como dependencia de ese proyecto.
    pub required_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Tipo de contenido; sin campo = mod. Se conserva al reescribir el manifiesto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfManifest {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    mods: Vec<CfManifestMod>,
    #[serde(default)]
    requires: BTreeMap<String, Vec<String>>,
}

fn read_manifest(game_dir: &Path) -> KpResult<CfManifest> {
    super::read_manifest_as::<CfManifest>(game_dir)
}

fn with_manifest<T>(game_dir: &Path, edit: impl FnOnce(&mut CfManifest) -> KpResult<T>) -> KpResult<T> {
    super::with_manifest_as::<CfManifest, T>(game_dir, edit)
}

/// Mods de CurseForge instalados según el manifiesto. Sin manifiesto, lista vacía.
pub fn list_installed(game_dir: &Path) -> KpResult<Vec<CfManifestMod>> {
    Ok(read_manifest(game_dir)?
        .mods
        .into_iter()
        .filter(|m| m.source.as_deref() == Some(SOURCE))
        .collect())
}

// ------------------------------------------------------------------ planificación

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CfPlanItem {
    /// Id numérico del mod en CurseForge, en texto.
    pub project_id: String,
    pub title: String,
    pub file_id: u64,
    pub version_number: String,
    pub filename: String,
    pub sha1: String,
    pub file_length: u64,
    pub download_url: String,
    pub required_by: Option<String>,
    /// Dependencias obligatorias de este mod (ids de CurseForge), para el manifiesto.
    pub required: Vec<String>,
}

/// Dependencia obligatoria que no se instala porque no tiene archivo compatible. No bloquea la
/// instalación del mod pedido (igual que Prism: avisa y sigue).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CfSkipped {
    pub project_id: String,
    pub title: String,
    pub reason: String,
    pub required_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CfInstallPlan {
    pub items: Vec<CfPlanItem>,
    pub already_installed: Vec<String>,
    /// Id del mod pedido si no tiene archivo compatible con la versión y el loader (bloquea).
    pub unresolved: Vec<String>,
    /// Frase legible del motivo de `unresolved`, con el nombre del mod.
    pub unresolved_reason: Option<String>,
    /// Dependencias obligatorias omitidas (sin archivo compatible, de otra clase o solo web).
    pub skipped: Vec<CfSkipped>,
    /// Mods incompatibles entre sí o con los ya instalados.
    pub conflicts: Vec<String>,
    /// Versión de Minecraft para la que se planificó; sirve para validar el `mods.toml` del JAR.
    pub mc_version: Option<String>,
    /// Archivos desactivados (`.disabled`) de dependencias obligatorias que se reactivan al aplicar.
    #[serde(default)]
    pub reactivate: Vec<String>,
    /// Avisos que no bloquean (p. ej. un mod pedido que ya estaba desactivado).
    #[serde(default)]
    pub notes: Vec<String>,
    /// Mods que otra instalación en curso en la misma instancia ya va a dejar instalados (con quién los pide).
    /// Solo interno: ver `gate`.
    #[serde(skip)]
    pub pending: Vec<(String, Option<String>)>,
}

struct Job {
    mod_id: u64,
    required_by: Option<String>,
}

/// Loader que se pide a CurseForge. Kindyr solo filtra por loader con estos cuatro; cualquier otro
/// valor (p. ej. vanilla) no filtra.
fn api_loader(loader: &str) -> Option<&str> {
    let l = loader.trim();
    match l.to_ascii_lowercase().as_str() {
        "forge" | "fabric" | "quilt" | "neoforge" => Some(l),
        _ => None,
    }
}

/// Calcula qué instalar: el mod pedido y sus dependencias obligatorias (transitivas), con el
/// archivo más nuevo descargable para la versión y el loader. No descarga nada.
/// Un mod sin archivo descargable, sin hash sha1 o con distribución desactivada va a `unresolved`.
pub async fn plan_install(
    client: &CurseForgeClient,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    mod_id: u64,
) -> KpResult<CfInstallPlan> {
    plan_install_gated(client, game_dir, mc_version, loader, &[(mod_id, None)], &HashSet::new()).await
}

/// Clave de reserva de un mod de CurseForge en la puerta de la instancia.
pub fn cf_key(mod_id: impl std::fmt::Display) -> String {
    format!("cf:{mod_id}")
}

/// Lo que se pide a la API por cada elemento de la cola; se hace en paralelo para todos los de un nivel.
struct CfFetched {
    info: KpResult<kp_curseforge::CfMod>,
    /// `None` si no hizo falta (el mod ya estaba instalado o presente).
    chosen: Option<KpResult<Result<CfFile, String>>>,
}

async fn cf_fetch_job(
    client: &CurseForgeClient,
    mod_id: u64,
    mc_version: &str,
    loader_filter: Option<&str>,
    loader: &str,
    skip_files: bool,
) -> CfFetched {
    if skip_files {
        return CfFetched { info: client.mod_info(mod_id).await, chosen: None };
    }
    let (info, chosen) = tokio::join!(client.mod_info(mod_id), pick_compatible(client, mod_id, mc_version, loader_filter, loader));
    CfFetched { info, chosen: Some(chosen) }
}

/// Peticiones a CurseForge en vuelo a la vez al planificar un nivel de dependencias (cada una hace 2 consultas).
const PLAN_CONCURRENCY: usize = 4;

/// Error que puede ser pasajero (red, sin conexión, 429/5xx): no justifica abortar la instalación por una dependencia.
fn is_transient(e: &KpError) -> bool {
    e.retryable || matches!(e.code, ErrorCode::Network | ErrorCode::Offline)
}

/// Planifica varias raíces (mod y quién lo pide) con la coordinación de instalaciones simultáneas: lo que otra
/// instalación en curso en la instancia va a dejar instalado (`pending`, claves `cf:<id>`) no se repite y queda
/// anotado en `plan.pending`.
async fn plan_install_gated(
    client: &CurseForgeClient,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    roots: &[(u64, Option<String>)],
    pending: &HashSet<String>,
) -> KpResult<CfInstallPlan> {
    let manifest = read_manifest(game_dir)?;
    let installed: HashSet<String> = manifest.mods.iter().map(|m| m.project_id.clone()).collect();
    // Lo que ya hay en la instancia por cualquier vía: Modrinth, CurseForge, jar a mano o desactivado.
    let mut present: Option<presence::Presence> = None;
    let loader_filter = api_loader(loader);
    let mut plan = CfInstallPlan { mc_version: Some(mc_version.to_string()), ..CfInstallPlan::default() };
    let mut visited: HashSet<u64> = HashSet::new();
    let mut level: Vec<Job> = roots.iter().map(|(id, by)| Job { mod_id: *id, required_by: by.clone() }).collect();
    let mut incompatible: Vec<String> = Vec::new();

    while !level.is_empty() {
        // Cada mod se consulta una sola vez y solo los que aún no se han visto ni están instalados.
        level.retain(|j| !visited.contains(&j.mod_id));
        let mut first_seen: HashSet<u64> = HashSet::new();
        level.retain(|j| first_seen.insert(j.mod_id));
        // Concurrencia acotada (H1-03): un nivel de dependencias grande no lanza cientos de peticiones a la vez
        // (CurseForge responde 429). `buffered` conserva el orden de `level`, que el bucle de abajo necesita.
        // Los futuros se construyen en un bucle y se borra su tipo (`boxed`): con un cierre que toma `&Job` dentro
        // del flujo, rustc no logra demostrar `Send` en los comandos que llaman a esta función.
        let mut futs: Vec<futures_util::future::BoxFuture<'_, Option<CfFetched>>> = Vec::with_capacity(level.len());
        for job in &level {
            let mod_id = job.mod_id;
            if installed.contains(&mod_id.to_string()) {
                futs.push(futures_util::FutureExt::boxed(std::future::ready(None)));
                continue;
            }
            let skip = present.as_ref().is_some_and(|p| p.find(&presence::keys_curseforge(mod_id)).is_some());
            futs.push(futures_util::FutureExt::boxed(async move {
                Some(cf_fetch_job(client, mod_id, mc_version, loader_filter, loader, skip).await)
            }));
        }
        let fetch = futures_util::StreamExt::collect::<Vec<_>>(futures_util::StreamExt::buffered(
            futures_util::stream::iter(futs),
            PLAN_CONCURRENCY,
        ));
        // Leer y hashear los jars se hace mientras se consulta la API del primer nivel (no depende de ella).
        let fetched = match present {
            Some(_) => fetch.await,
            None => {
                let (fetched, scanned) = tokio::join!(fetch, presence::scan_instance_async(game_dir));
                present = Some(scanned?);
                fetched
            }
        };
        let present_now = present.as_ref().expect("escaneo hecho");
        let mut next: Vec<Job> = Vec::new();
        for (job, fetched) in level.into_iter().zip(fetched) {
            let key = job.mod_id.to_string();
            if !visited.insert(job.mod_id) {
                continue;
            }
            if installed.contains(&key) {
                plan.already_installed.push(key);
                continue;
            }
            let Some(fetched) = fetched else { continue };
            // Un fallo transitorio de red en una DEPENDENCIA no tumba todo el plan (H1-03): queda como omitida con
            // su motivo. En el mod pedido por el usuario sí se propaga el error (no hay nada que instalar sin él).
            let required_dep = job.required_by.is_some();
            let mut net_reason: Option<String> = None;
            let info = match fetched.info {
                Ok(m) => Some(m),
                Err(e) if e.code == ErrorCode::InvalidMetadata => None,
                Err(e) if required_dep && is_transient(&e) => {
                    net_reason = Some(format!("error de red al consultar CurseForge: {}", e.message));
                    None
                }
                Err(e) => return Err(e),
            };
            let title = info
                .as_ref()
                .map(|m| m.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| key.clone());
            // Una dependencia que no es un mod (modpack, pack de recursos...) no se puede instalar como tal.
            let required = job.required_by.is_some();
            // El slug también cuenta: el mismo mod puesto desde Modrinth o a mano no tiene el id de CurseForge, pero su
            // jar sí trae el mismo id de mod (sin esto, p. ej. Fabric Language Kotlin quedaba dos veces).
            let keys = match &info {
                Some(i) => presence::keys_curseforge_slug(job.mod_id, &i.slug),
                None => presence::keys_curseforge(job.mod_id),
            };
            if let Some(found) = present_now.find(&keys) {
                note_cf_present(&mut plan, found, required, &key, &title);
                continue;
            }
            // Otra instalación en curso en esta instancia ya va a dejar este mod: no se baja otra vez.
            if pending.contains(&cf_key(&key)) {
                plan.pending.push((key.clone(), job.required_by.clone()));
                continue;
            }
            let chosen = match &info {
                None => Err(net_reason.unwrap_or_else(|| "no existe o no está disponible en CurseForge".to_string())),
                Some(i) if job.required_by.is_some() && i.class_id.is_some_and(|c| c != MOD_CLASS_ID) => {
                    Err("no es un mod (otra clase de CurseForge)".to_string())
                }
                Some(i) if !i.allow_mod_distribution => Err("el autor no permite descargarlo desde el launcher (solo se ve en la web)".to_string()),
                Some(_) => {
                    let picked = match fetched.chosen {
                        Some(r) => r,
                        None => pick_compatible(client, job.mod_id, mc_version, loader_filter, loader).await,
                    };
                    match picked {
                        Ok(r) => r,
                        Err(e) if required_dep && is_transient(&e) => Err(format!("error de red al buscar sus archivos: {}", e.message)),
                        Err(e) => return Err(e),
                    }
                }
            };
            let file = match chosen {
                Ok(file) => file,
                Err(reason) if job.required_by.is_none() => {
                    plan.unresolved.push(key.clone());
                    plan.unresolved_reason.get_or_insert(format!(
                        "«{title}» no tiene un archivo compatible con Minecraft {mc_version} ({loader}): {reason}."
                    ));
                    continue;
                }
                Err(reason) => {
                    plan.skipped.push(CfSkipped {
                        project_id: key.clone(),
                        title: title.clone(),
                        reason,
                        required_by: job.required_by.clone(),
                    });
                    continue;
                }
            };
            let download_url = file.downloadable_url().map(str::to_string).unwrap_or_default();
            let sha1 = file.sha1.clone().unwrap_or_default();
            // Mismo archivo ya en mods\ (de otra plataforma o puesto a mano): no se descarga otra vez.
            if let Some(found) = present_now.find_sha1(&sha1) {
                note_cf_present(&mut plan, found, required, &key, &title);
                continue;
            }

            let required: Vec<u64> = file
                .dependencies
                .iter()
                .filter(|d| d.relation_type == REQUIRED_DEPENDENCY)
                .map(|d| d.mod_id)
                .collect();
            for d in file.dependencies.iter().filter(|d| d.relation_type == INCOMPATIBLE_DEPENDENCY) {
                incompatible.push(d.mod_id.to_string());
            }
            for dep in &required {
                next.push(Job { mod_id: *dep, required_by: Some(key.clone()) });
            }

            let version_number = if file.display_name.is_empty() {
                file.file_name.clone()
            } else {
                file.display_name.clone()
            };
            plan.items.push(CfPlanItem {
                project_id: key,
                title: title.clone(),
                file_id: file.id,
                version_number,
                filename: file.file_name.clone(),
                sha1: sha1.to_ascii_lowercase(),
                file_length: file.file_length,
                download_url,
                required_by: job.required_by.clone(),
                required: required.iter().map(|d| d.to_string()).collect(),
            });
        }
        level = next;
    }

    // Conflictos: incompatibilidades declaradas por el plan (con el plan o con lo instalado) y,
    // como consulta best effort, las declaradas por los mods de CurseForge ya instalados.
    // Los mods de Modrinth instalados no se pueden consultar aquí.
    let planned: HashSet<String> = plan.items.iter().map(|i| i.project_id.clone()).collect();
    for target in &incompatible {
        if (planned.contains(target) || installed.contains(target)) && !plan.conflicts.contains(target) {
            plan.conflicts.push(target.clone());
        }
    }
    if !plan.items.is_empty() {
        // Los archivos instalados se piden en paralelo por tandas (y quedan en la caché del cliente).
        let wanted: Vec<(u64, u64)> = manifest
            .mods
            .iter()
            .filter(|m| m.source.as_deref() == Some(SOURCE))
            .filter_map(|m| Some((m.project_id.parse::<u64>().ok()?, m.version_id.parse::<u64>().ok()?)))
            .collect();
        let mut files: Vec<CfFile> = Vec::new();
        for chunk in wanted.chunks(8) {
            let got = futures_util::future::join_all(chunk.iter().map(|(mid, fid)| client.file(*mid, *fid))).await;
            files.extend(got.into_iter().filter_map(Result::ok));
        }
        for installed_file in files {
            for d in installed_file
                .dependencies
                .iter()
                .filter(|d| d.relation_type == INCOMPATIBLE_DEPENDENCY)
            {
                let p = d.mod_id.to_string();
                if planned.contains(&p) && !plan.conflicts.contains(&p) {
                    plan.conflicts.push(p);
                }
            }
        }
    }
    // El manifiesto solo debe registrar como dependencias las que quedan instaladas o ya lo estaban.
    let kept: HashSet<String> = plan
        .items
        .iter()
        .map(|i| i.project_id.clone())
        .chain(manifest.mods.iter().map(|m| m.project_id.clone()))
        .chain(plan.pending.iter().map(|(p, _)| p.clone()))
        .collect();
    for item in &mut plan.items {
        item.required.retain(|id| kept.contains(id));
    }
    dedupe(&mut plan.unresolved);
    dedupe(&mut plan.already_installed);
    Ok(plan)
}

/// Resultado de `install_gated`: el plan fusionado de todas las rondas y lo instalado.
pub struct CfGatedInstall {
    pub plan: CfInstallPlan,
    pub installed: Vec<CfManifestMod>,
}

/// Planifica e instala `mod_id` y sus dependencias con la coordinación de instalaciones simultáneas en la
/// instancia: resolver y reservar va en serie (candado de la instancia); las descargas, no. Si una
/// dependencia quedó en manos de otra instalación, al terminar se espera a que acabe y, si no llegó a
/// instalarse (falló), se instala aquí, hasta tres rondas.
pub async fn install_gated(
    client: &CurseForgeClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    mod_id: u64,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<CfGatedInstall> {
    let gate = super::gate::gate_for(game_dir);
    let mut merged = CfInstallPlan { mc_version: Some(mc_version.to_string()), ..CfInstallPlan::default() };
    let mut installed_all: Vec<CfManifestMod> = Vec::new();
    let mut roots: Vec<(u64, Option<String>)> = vec![(mod_id, None)];
    for _round in 0..3 {
        cancel.check()?;
        let (mut plan, reservation) = {
            let _guard = gate.lock_resolve().await;
            let pending = gate.reserved();
            let plan = plan_install_gated(client, game_dir, mc_version, loader, &roots, &pending).await?;
            let reservation = gate.reserve(plan.items.iter().map(|i| cf_key(&i.project_id)));
            (plan, reservation)
        };
        let applied = apply_plan(dl, game_dir, &plan, sink, cancel).await;
        drop(reservation);
        installed_all.extend(applied?);
        let pending_deps = std::mem::take(&mut plan.pending);
        merge_cf_plan(&mut merged, plan);
        if pending_deps.is_empty() {
            break;
        }
        let keys: Vec<String> = pending_deps.iter().map(|(p, _)| cf_key(p)).collect();
        gate.wait_released(&keys, &HashSet::new(), cancel).await?;
        let have: HashSet<String> = read_manifest(game_dir)?.mods.iter().map(|m| m.project_id.clone()).collect();
        roots = pending_deps
            .into_iter()
            .filter(|(p, _)| !have.contains(p))
            .filter_map(|(p, by)| Some((p.parse::<u64>().ok()?, by)))
            .collect();
        if roots.is_empty() {
            break;
        }
    }
    Ok(CfGatedInstall { plan: merged, installed: installed_all })
}

fn merge_cf_plan(into: &mut CfInstallPlan, from: CfInstallPlan) {
    for item in from.items {
        if !into.items.iter().any(|i| i.project_id == item.project_id) {
            into.items.push(item);
        }
    }
    into.already_installed.extend(from.already_installed);
    into.unresolved.extend(from.unresolved);
    if into.unresolved_reason.is_none() {
        into.unresolved_reason = from.unresolved_reason;
    }
    for s in from.skipped {
        if !into.skipped.contains(&s) {
            into.skipped.push(s);
        }
    }
    into.conflicts.extend(from.conflicts);
    into.reactivate.extend(from.reactivate);
    into.notes.extend(from.notes);
    dedupe(&mut into.already_installed);
    dedupe(&mut into.unresolved);
    dedupe(&mut into.conflicts);
    dedupe(&mut into.reactivate);
    dedupe(&mut into.notes);
}

/// Igual que `kp_content::note_present`, para el plan de CurseForge.
fn note_cf_present(plan: &mut CfInstallPlan, found: &presence::Found, required: bool, key: &str, title: &str) {
    match presence::outcome(found, required) {
        presence::Outcome::Present => {}
        presence::Outcome::Reactivate => {
            if let Some(name) = &found.disabled_name {
                if !plan.reactivate.contains(name) {
                    plan.reactivate.push(name.clone());
                }
            }
        }
        presence::Outcome::DisabledRoot => {
            plan.notes.push(format!("«{title}» ya está instalado pero desactivado. Actívalo desde Contenido."));
        }
    }
    plan.already_installed.push(key.to_string());
}

/// Archivo más nuevo descargable para la versión y el loader pedidos, o el motivo de que no lo haya.
/// Los errores de red o de la API se propagan; "no hay archivo compatible" es un `Err(motivo)` normal.
async fn pick_compatible(
    client: &CurseForgeClient,
    mod_id: u64,
    mc_version: &str,
    loader_filter: Option<&str>,
    loader: &str,
) -> KpResult<Result<CfFile, String>> {
    let files = match client.files(mod_id, Some(mc_version), loader_filter).await {
        Ok(f) => f,
        Err(e) if e.code == ErrorCode::InvalidMetadata => Vec::new(),
        Err(e) => return Err(e),
    };
    if files.is_empty() {
        let loader_txt = if loader_filter.is_some() { loader } else { "cualquier loader" };
        return Ok(Err(format!("CurseForge no tiene archivos para Minecraft {mc_version} ({loader_txt})")));
    }
    let file = match pick_primary_file(&files) {
        Ok(f) => f.clone(),
        Err(_) => return Ok(Err("todos sus archivos son solo web (el autor no permite descargarlos desde el launcher)".into())),
    };
    if file.sha1.is_none() {
        return Ok(Err(format!("el archivo \"{}\" no trae hash sha1", file.file_name)));
    }
    if !is_safe_filename(&file.file_name) {
        return Ok(Err("el nombre de archivo que devuelve CurseForge no es válido".into()));
    }
    Ok(Ok(file))
}

// ------------------------------------------------------------------ aplicación

/// Descarga a `<game_dir>/mods` verificando sha1 y actualiza el manifiesto (escritura atómica).
/// Si el plan tiene `unresolved` o `conflicts` no descarga nada y devuelve error. Si una descarga
/// falla o se cancela, borra los archivos nuevos de esta operación y no toca el manifiesto.
pub async fn apply_plan(
    dl: &Downloader,
    game_dir: &Path,
    plan: &CfInstallPlan,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<Vec<CfManifestMod>> {
    if !plan.unresolved.is_empty() {
        let msg = plan
            .unresolved_reason
            .clone()
            .unwrap_or_else(|| "El mod pedido no tiene un archivo descargable compatible.".to_string());
        return Err(KpError::new(ErrorCode::InvalidMetadata, format!("{msg} No se instala nada."))
            .with_detail(plan.unresolved.join(", ")));
    }
    if !plan.conflicts.is_empty() {
        return Err(KpError::new(
            ErrorCode::InstanceInvalid,
            "Hay mods incompatibles entre sí o con los ya instalados; no se instala nada.",
        )
        .with_detail(plan.conflicts.join(", ")));
    }
    cancel.check()?;
    super::reactivate_files(game_dir, &plan.reactivate, sink);

    let manifest = read_manifest(game_dir)?;
    let mods_dir = game_dir.join(MODS_DIR);
    let mut downloads: Vec<DownloadItem> = Vec::new();
    let mut added: Vec<CfManifestMod> = Vec::new();
    let mut requires_new: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut filenames: HashSet<String> = manifest.mods.iter().map(|m| m.filename.clone()).collect();

    for item in &plan.items {
        if manifest.mods.iter().any(|m| m.project_id == item.project_id)
            || added.iter().any(|m| m.project_id == item.project_id)
        {
            continue;
        }
        if !is_safe_filename(&item.filename) {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "Nombre de archivo no válido en la respuesta de CurseForge")
                .with_detail(format!("{}: {:?}", item.project_id, item.filename)));
        }
        if !filenames.insert(item.filename.clone()) {
            return Err(KpError::new(ErrorCode::InstanceInvalid, "Dos mods usarían el mismo archivo")
                .with_detail(item.filename.clone()));
        }
        // URL https y hash obligatorios, como en `single.rs` y en las actualizaciones (H1-02).
        let sha1 = require_verified_download(&item.download_url, &item.sha1, &format!("{}: {}", item.project_id, item.filename))?;
        downloads.push(DownloadItem {
            url: item.download_url.clone(),
            dest: mods_dir.join(&item.filename),
            checksum: Some(Checksum::Sha1(sha1)),
            size: (item.file_length > 0).then_some(item.file_length),
        });
        requires_new.insert(item.project_id.clone(), item.required.clone());
        added.push(CfManifestMod {
            project_id: item.project_id.clone(),
            title: item.title.clone(),
            version_id: item.file_id.to_string(),
            version_number: item.version_number.clone(),
            filename: item.filename.clone(),
            sha1: item.sha1.clone(),
            required_by: item.required_by.clone(),
            source: Some(SOURCE.to_string()),
            kind: None,
        });
    }
    if downloads.is_empty() {
        return Ok(Vec::new());
    }

    tokio::fs::create_dir_all(&mods_dir)
        .await
        .map_err(|e| KpError::from_io("No se pudo crear la carpeta mods", &e))?;
    // Archivos que esta operación crea: si algo falla, solo se borran estos.
    let created: Vec<PathBuf> = downloads.iter().filter(|d| !d.dest.exists()).map(|d| d.dest.clone()).collect();

    if let Err(e) = dl.fetch_all_bytes(downloads, STAGE, sink, cancel).await {
        remove_created(&created).await;
        return Err(e);
    }

    // Un JAR de Forge/NeoForge puede declarar un rango de Minecraft que no incluye la versión de la
    // instancia (JEI declara "[1.21, 1.21.1)" en sus builds de 1.21.1). Forge 52.0.0 aborta al cargar
    // mods con ese rango, pero Forge 52.0.2 lo acepta, así que no se bloquea la instalación: se avisa.
    if let Some(mc) = plan.mc_version.clone() {
        for m in &added {
            if let Some(range) = jar_range_rejects(mods_dir.join(&m.filename), mc.clone()).await {
                sink.emit(Event::Log {
                    level: "warn".into(),
                    message: format!(
                        "«{}» declara el rango de Minecraft {range}, que no incluye {mc}: algunas versiones de Forge/NeoForge no lo cargarán ({}).",
                        m.title, m.filename
                    ),
                });
            }
        }
    }

    // Se vuelve a leer y se fusiona bajo candado: el manifiesto pudo cambiar durante la descarga.
    let merged = with_manifest(game_dir, |m| {
        m.version = MANIFEST_VERSION;
        for a in &added {
            if !m.mods.iter().any(|x| x.project_id == a.project_id) {
                m.mods.push(a.clone());
                if let Some(r) = requires_new.get(&a.project_id) {
                    m.requires.insert(a.project_id.clone(), r.clone());
                }
            }
        }
        Ok(())
    });
    if let Err(e) = merged {
        remove_created(&created).await;
        return Err(e);
    }
    Ok(added)
}

// ------------------------------------------------------------ rango de Minecraft del JAR

/// Tamaño máximo del `mods.toml` que se lee (los reales pesan unos pocos KB).
const MAX_MODS_TOML_BYTES: u64 = 1 << 20;

/// Comprueba en un hilo aparte si el JAR declara un rango de Minecraft que excluye `mc_version`.
/// Devuelve el rango que lo rechaza, o `None` si es compatible o no se puede saber.
async fn jar_range_rejects(jar: PathBuf, mc_version: String) -> Option<String> {
    tokio::task::spawn_blocking(move || jar_minecraft_range_rejects(&jar, &mc_version)).await.ok().flatten()
}

/// Lee `META-INF/mods.toml` (o `neoforge.mods.toml`) del JAR y devuelve el rango de la dependencia
/// `minecraft` si no incluye `mc_version`. Un JAR sin `mods.toml` (Fabric, Quilt, vanilla) o
/// ilegible devuelve `None`: no se rechaza lo que no se puede comprobar.
pub fn jar_minecraft_range_rejects(jar: &Path, mc_version: &str) -> Option<String> {
    let file = std::fs::File::open(jar).ok()?;
    let mut zip = ZipArchive::new(file).ok()?;
    for name in ["META-INF/mods.toml", "META-INF/neoforge.mods.toml"] {
        let Ok(mut entry) = zip.by_name(name) else {
            continue;
        };
        if entry.size() > MAX_MODS_TOML_BYTES {
            return None;
        }
        let mut text = String::new();
        entry.read_to_string(&mut text).ok()?;
        let range = minecraft_range_in_mods_toml(&text)?;
        return (!mc_range_accepts(&range, mc_version)).then_some(range);
    }
    None
}

/// Rango de la dependencia `minecraft` en un `mods.toml`: busca los bloques `[[dependencies.<mod>]]`
/// con `modId = "minecraft"` y devuelve su `versionRange`. Parser mínimo: solo claves simples.
pub fn minecraft_range_in_mods_toml(text: &str) -> Option<String> {
    let mut in_dependency = false;
    let mut mod_id = String::new();
    let mut version_range: Option<String> = None;
    let mut result: Option<String> = None;
    for raw in text.lines().chain(std::iter::once("[end]")) {
        let line = raw.trim();
        if line.starts_with('[') {
            if in_dependency && mod_id == "minecraft" {
                if let Some(range) = version_range.take() {
                    result.get_or_insert(range);
                }
            }
            in_dependency = line.starts_with("[[dependencies") || line.starts_with("[dependencies");
            mod_id.clear();
            version_range = None;
            continue;
        }
        if !in_dependency {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let value = toml_string_value(value);
            match key.trim() {
                "modId" => mod_id = value,
                "versionRange" => version_range = Some(value),
                _ => {}
            }
        }
    }
    result
}

/// Valor de una clave TOML simple: el texto entre comillas, o sin comentario `#` si no hay comillas.
/// Los `mods.toml` reales traen `versionRange="[1.21, 1.21.1)" #mandatory`.
fn toml_string_value(raw: &str) -> String {
    let raw = raw.trim();
    match raw.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or("").to_string(),
        None => raw.split('#').next().unwrap_or("").trim().to_string(),
    }
}

/// Acepta `mc_version` si algún intervalo del rango lo incluye. Rangos Maven: `[1.21,1.21.1)`,
/// `[1.21.1]`, `[1.21,)`, `[1.20,1.20.1],[1.21,)`. Una versión suelta ("1.21") es un requisito blando
/// y no excluye nada. Lo que no se entiende (versión no numérica, intervalo mal formado) se acepta.
pub fn mc_range_accepts(range: &str, mc_version: &str) -> bool {
    let Some(v) = parse_mc_version(mc_version) else {
        return true;
    };
    let range = range.trim();
    if !(range.starts_with('[') || range.starts_with('(')) {
        return true;
    }
    let mut rest = range;
    let mut any_interval = false;
    while let Some(start) = rest.find(['[', '(']) {
        let Some(end_rel) = rest[start..].find([']', ')']) else {
            break;
        };
        let end = start + end_rel;
        any_interval = true;
        if interval_accepts(&rest[start..=end], &v) {
            return true;
        }
        rest = &rest[end + 1..];
    }
    !any_interval
}

fn interval_accepts(interval: &str, v: &[u64]) -> bool {
    let lower_inclusive = interval.starts_with('[');
    let upper_inclusive = interval.ends_with(']');
    let inner = &interval[1..interval.len() - 1];
    let Some((lo, hi)) = inner.split_once(',') else {
        return match parse_mc_version(inner) {
            Some(exact) => cmp_mc_versions(v, &exact) == Ordering::Equal,
            None => true,
        };
    };
    let (lo, hi) = (lo.trim(), hi.trim());
    if !lo.is_empty() {
        let Some(low) = parse_mc_version(lo) else {
            return true;
        };
        match cmp_mc_versions(v, &low) {
            Ordering::Less => return false,
            Ordering::Equal if !lower_inclusive => return false,
            _ => {}
        }
    }
    if !hi.is_empty() {
        let Some(high) = parse_mc_version(hi) else {
            return true;
        };
        match cmp_mc_versions(v, &high) {
            Ordering::Greater => return false,
            Ordering::Equal if !upper_inclusive => return false,
            _ => {}
        }
    }
    true
}

/// "1.21.1" -> [1, 21, 1]. Cada segmento es número, o número seguido de "-sufijo" ("1.21-rc1").
/// `None` para cualquier otra cosa (snapshots "24w14a", texto): no se compara.
fn parse_mc_version(s: &str) -> Option<Vec<u64>> {
    let parts: Vec<u64> = s
        .trim()
        .split('.')
        .map(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            let rest = &p[digits.len()..];
            if digits.is_empty() || !(rest.is_empty() || rest.starts_with('-')) {
                return None;
            }
            digits.parse::<u64>().ok()
        })
        .collect::<Option<_>>()?;
    (!parts.is_empty()).then_some(parts)
}

/// Compara versiones rellenando con ceros: "1.21" == "1.21.0".
fn cmp_mc_versions(a: &[u64], b: &[u64]) -> Ordering {
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    Ordering::Equal
}

// ------------------------------------------------------------------ quitar

/// Quita un mod de CurseForge (archivo y entrada) y las dependencias que se instalaron por él y que
/// ya nadie necesita. Si otro mod instalado lo requiere, devuelve error nombrándolo. Devuelve los
/// project_id quitados. Misma lógica que `remove` de Modrinth (borrado parcial incluido: ver
/// `super::remove`), preservando `source` en el manifiesto.
pub fn remove(game_dir: &Path, project_id: &str) -> KpResult<Vec<String>> {
    let (removed, partial) = with_manifest(game_dir, |manifest| {
        let rows: Vec<Row<'_>> = manifest
            .mods
            .iter()
            .map(|m| Row {
                project_id: &m.project_id,
                has_required_by: m.required_by.is_some(),
                filename: &m.filename,
                kind: m.kind.as_deref().filter(|k| !k.is_empty()).unwrap_or("mod"),
            })
            .collect();
        let closure = removal_closure(project_id, &rows, &manifest.requires)?;
        let victims: Vec<Row<'_>> = closure
            .iter()
            .filter_map(|id| rows.iter().find(|r| r.project_id == id.as_str()))
            .map(|r| Row { project_id: r.project_id, has_required_by: r.has_required_by, filename: r.filename, kind: r.kind })
            .collect();
        let deleted = delete_entry_files(game_dir, &victims)?;
        manifest.mods.retain(|m| !deleted.ids.contains(&m.project_id));
        manifest.requires.retain(|k, _| !deleted.ids.contains(k));
        Ok((deleted.ids, deleted.error))
    })?;
    match partial {
        Some(e) => Err(e),
        None => Ok(removed),
    }
}

// ------------------------------------------------------------------ modpacks

/// Resumen de un modpack de CurseForge, obtenido sin descargar nada.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CfPackInfo {
    pub name: String,
    pub mc_version: String,
    /// vanilla | forge | fabric | quilt | neoforge
    pub loader: String,
    /// None si el manifiesto no trae versión del loader: el llamador debe resolverla.
    pub loader_version: Option<String>,
    /// Entradas `files[]` del manifiesto (mods).
    pub files: usize,
    pub required_files: usize,
    /// Carpeta de overrides dentro del zip, sin barra final.
    pub overrides: String,
}

/// Resultado de instalar un modpack en una carpeta de juego. Los fallos de mods individuales no
/// abortan (igual que Kindyr): quedan en `warnings`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CfModpackReport {
    pub info: CfPackInfo,
    pub downloaded: usize,
    pub warnings: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackManifest {
    #[serde(default)]
    manifest_type: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    minecraft: Option<PackMinecraft>,
    #[serde(default)]
    files: Option<Vec<PackFileRef>>,
    #[serde(default)]
    overrides: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackMinecraft {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    mod_loaders: Option<Vec<PackLoader>>,
}

#[derive(Deserialize)]
struct PackLoader {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    primary: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackFileRef {
    // El formato oficial de CurseForge escribe `projectID` / `fileID` (con "ID" en mayúsculas);
    // `projectId` / `fileId` se aceptan por tolerancia.
    #[serde(default, alias = "projectID")]
    project_id: Option<u64>,
    #[serde(default, alias = "fileID")]
    file_id: Option<u64>,
    #[serde(default)]
    required: Option<bool>,
}

#[derive(Debug, Clone)]
struct PackEntry {
    project_id: u64,
    file_id: u64,
    required: bool,
}

struct ParsedPack {
    info: CfPackInfo,
    entries: Vec<PackEntry>,
    /// Avisos del manifest (entradas opcionales descartadas o duplicadas).
    warnings: Vec<String>,
}

fn invalid(msg: impl Into<String>) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, msg)
}

fn zip_err(e: impl std::fmt::Display) -> KpError {
    invalid("El modpack de CurseForge no es un ZIP válido").with_detail(e.to_string())
}

fn open_zip(path: &Path) -> KpResult<ZipArchive<std::fs::File>> {
    let file = std::fs::File::open(path).map_err(|e| KpError::from_io("No se pudo abrir el modpack", &e))?;
    ZipArchive::new(file).map_err(zip_err)
}

/// Lee `manifest.json` de la raíz del zip, con tope de tamaño.
fn read_pack_manifest_bytes(pack: &Path) -> KpResult<Vec<u8>> {
    let mut zip = open_zip(pack)?;
    let mut entry = zip
        .by_name(MANIFEST_FILE_IN_PACK)
        .map_err(|_| invalid("El modpack de CurseForge no trae manifest.json."))?;
    let mut buf = Vec::new();
    (&mut entry)
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| KpError::from_io("No se pudo leer manifest.json", &e))?;
    if buf.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(invalid("manifest.json es demasiado grande"));
    }
    Ok(buf)
}

/// Loader y versión a partir del id de CurseForge (`forge-47.2.0`, `neoforge-21.1.1`, `fabric-0.15.0`).
/// Id vacío, `any` o `minecraft` equivalen a vanilla. Mismo criterio que la referencia.
fn resolve_loader_id(id: &str) -> (String, Option<String>) {
    let raw = id.trim().to_ascii_lowercase();
    if raw.is_empty() || raw == "any" || raw == "minecraft" {
        return ("vanilla".to_string(), None);
    }
    for loader in KNOWN_LOADERS {
        if raw == loader {
            return (loader.to_string(), None);
        }
        if let Some(rest) = raw.strip_prefix(loader).and_then(|r| r.strip_prefix('-')) {
            let version = Some(rest.to_string()).filter(|s| !s.is_empty());
            return (loader.to_string(), version);
        }
    }
    ("vanilla".to_string(), None)
}

fn parse_manifest(bytes: &[u8]) -> KpResult<ParsedPack> {
    let m: PackManifest = serde_json::from_slice(bytes).map_err(|_| invalid("Manifest de CurseForge inválido."))?;
    if m.manifest_type.as_deref() != Some("minecraftModpack") {
        return Err(invalid("El archivo no es un modpack de Minecraft."));
    }
    let name = m
        .name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Modpack".to_string());
    let (mc_version, loaders) = match m.minecraft {
        Some(mc) => (
            mc.version.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| "unknown".to_string()),
            mc.mod_loaders.unwrap_or_default(),
        ),
        None => ("unknown".to_string(), Vec::new()),
    };
    let primary = loaders
        .iter()
        .find(|l| l.primary == Some(true))
        .or_else(|| loaders.first());
    let raw_id = primary.and_then(|l| l.id.clone()).unwrap_or_default();
    let (loader, loader_version) = resolve_loader_id(&raw_id);

    let mut entries: Vec<PackEntry> = Vec::new();
    let mut warnings = Vec::new();
    for (idx, f) in m.files.unwrap_or_default().into_iter().enumerate() {
        let required = f.required.unwrap_or(true);
        match (f.project_id, f.file_id) {
            (Some(p), Some(fid)) if p > 0 && fid > 0 => {
                // Entradas repetidas: se descarga una sola vez; basta que una sea obligatoria.
                if let Some(prev) = entries.iter_mut().find(|e| e.project_id == p && e.file_id == fid) {
                    prev.required |= required;
                    warnings.push(format!("entrada duplicada en el manifest omitida: project {p} file {fid}"));
                } else {
                    entries.push(PackEntry { project_id: p, file_id: fid, required });
                }
            }
            // Una entrada opcional con ids imposibles no impide instalar el modpack.
            _ if !required => warnings.push(format!("entrada opcional inválida omitida (posición {})", idx + 1)),
            _ => return Err(invalid("El manifest contiene una entrada de archivo inválida.")),
        }
    }
    let overrides = m
        .overrides
        .unwrap_or_default()
        .trim()
        .trim_end_matches('/')
        .to_string();
    let overrides = if overrides.is_empty() { DEFAULT_OVERRIDES.to_string() } else { overrides };
    let required_files = entries.iter().filter(|e| e.required).count();
    Ok(ParsedPack {
        info: CfPackInfo {
            name,
            mc_version,
            loader,
            loader_version,
            files: entries.len(),
            required_files,
            overrides,
        },
        entries,
        warnings,
    })
}

/// Lee y valida el manifest de un modpack de CurseForge (zip) sin descargar nada.
pub fn inspect(pack: &Path) -> KpResult<CfPackInfo> {
    Ok(parse_manifest(&read_pack_manifest_bytes(pack)?)?.info)
}

fn is_symlink_mode(mode: Option<u32>) -> bool {
    mode.is_some_and(|m| m & 0o170000 == 0o120000)
}

/// Ruta relativa segura: solo componentes normales (sin `..`, raíces ni prefijos), sin `\`, sin `:` (letras de
/// unidad y flujos alternos de NTFS), sin nombres acabados en punto o espacio ni caracteres prohibidos en
/// Windows. Mismas reglas que el extractor de Modrinth (`update::safe_rel`): una sola definición (H1-11).
fn is_safe_rel(rel: &str) -> bool {
    super::update::safe_rel(rel).is_some() && Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)))
}

/// Extrae las entradas de `prefix` (p. ej. "overrides/") bajo `game_dir`, con límites de tamaño.
/// Las rutas no seguras se omiten con aviso. Las symlinks son error (fail-closed).
fn extract_overrides(pack: &Path, game_dir: &Path, prefix: &str, created: &mut Vec<PathBuf>) -> KpResult<Vec<String>> {
    let mut zip = open_zip(pack)?;
    let mut warnings = Vec::new();
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(zip_err)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(zip_err)?.into_owned();
        let Some(rel) = name.strip_prefix(prefix) else {
            continue;
        };
        if is_symlink_mode(entry.unix_mode()) {
            return Err(invalid("El modpack contiene un enlace no permitido"));
        }
        if !is_safe_rel(rel) {
            warnings.push(format!("override omitido: {name}"));
            continue;
        }
        let dest = rel.split('/').fold(game_dir.to_path_buf(), |p, part| p.join(part));
        // Rutas del usuario (opciones, servidores, mundos, capturas, logs): un pack no pisa las que ya existen.
        // En una instancia nueva no existen y el pack las crea con normalidad (H1-11).
        if super::update::is_protected(rel) && dest.exists() {
            warnings.push(format!("override protegido omitido (ya existe): {name}"));
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| KpError::from_io("No se pudo crear una carpeta del modpack", &e))?;
        }
        if !dest.exists() {
            created.push(dest.clone());
        }
        let cap = MAX_OVERRIDE_ENTRY_BYTES.min(MAX_OVERRIDES_TOTAL_BYTES.saturating_sub(total));
        let mut out = std::fs::File::create(&dest).map_err(|e| KpError::from_io("No se pudo escribir un override", &e))?;
        let copied = std::io::copy(&mut (&mut entry).take(cap + 1), &mut out)
            .map_err(|e| KpError::from_io("No se pudo escribir un override", &e))?;
        drop(out);
        if copied > cap {
            return Err(invalid("Un override del modpack supera el tamaño permitido").with_detail(rel.to_string()));
        }
        total += copied;
    }
    Ok(warnings)
}

/// Archivo de la API a elemento de descarga: exige URL, sha1 y nombre seguro (fail-closed).
fn download_item(file: &CfFile, mods_dir: &Path) -> KpResult<DownloadItem> {
    let url = file.downloadable_url()?.to_string();
    // https obligatorio (H1-02) y hash verificable: la misma política que `single.rs` (fail-closed).
    let sha1 = require_verified_download(&url, file.sha1.as_deref().unwrap_or(""), &file.file_name)?;
    if !is_safe_filename(&file.file_name) {
        return Err(invalid("Nombre de archivo no válido en la respuesta de CurseForge"));
    }
    Ok(DownloadItem {
        url,
        dest: mods_dir.join(&file.file_name),
        checksum: Some(Checksum::Sha1(sha1)),
        size: (file.file_length > 0).then_some(file.file_length),
    })
}

/// Resuelve el archivo de cada entrada del modpack con concurrencia acotada. Devuelve un resultado
/// por entrada, en el mismo orden.
async fn resolve_files(
    client: &Arc<CurseForgeClient>,
    entries: &[PackEntry],
    max_concurrent: usize,
    cancel: &CancelToken,
) -> KpResult<Vec<KpResult<CfFile>>> {
    let limit = max_concurrent.clamp(1, MAX_CONCURRENT_LIMIT);
    let mut set: tokio::task::JoinSet<(usize, KpResult<CfFile>)> = tokio::task::JoinSet::new();
    let mut slots: Vec<Option<KpResult<CfFile>>> = (0..entries.len()).map(|_| None).collect();
    for (idx, e) in entries.iter().enumerate() {
        cancel.check()?;
        if set.len() >= limit {
            collect_one(&mut set, &mut slots).await?;
        }
        let c = Arc::clone(client);
        let (project, file) = (e.project_id, e.file_id);
        set.spawn(async move { (idx, c.file(project, file).await) });
    }
    while !set.is_empty() {
        collect_one(&mut set, &mut slots).await?;
    }
    Ok(slots
        .into_iter()
        .map(|s| s.unwrap_or_else(|| Err(KpError::new(ErrorCode::Unknown, "No se pudieron revisar todos los archivos"))))
        .collect())
}

async fn collect_one(
    set: &mut tokio::task::JoinSet<(usize, KpResult<CfFile>)>,
    slots: &mut [Option<KpResult<CfFile>>],
) -> KpResult<()> {
    match set.join_next().await {
        Some(Ok((idx, res))) => {
            slots[idx] = Some(res);
            Ok(())
        }
        Some(Err(e)) => Err(KpError::new(ErrorCode::Unknown, "No se pudieron revisar los archivos").with_detail(e.to_string())),
        None => Ok(()),
    }
}

/// Instala un modpack de CurseForge (zip con `manifest.json` y carpeta de overrides) en `game_dir`:
/// descarga los mods a `<game_dir>/mods` verificando sha1 y extrae los overrides encima.
/// Los mods que fallan no abortan: quedan en `warnings`. Un fallo de cancelación o de disco sí
/// borra lo creado por esta operación. No crea la instancia ni instala el loader: eso es del llamador.
pub async fn install_into(
    client: Arc<CurseForgeClient>,
    dl: &Downloader,
    pack: &Path,
    game_dir: &Path,
    max_concurrent: usize,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<CfModpackReport> {
    cancel.check()?;
    let parsed = parse_manifest(&read_pack_manifest_bytes(pack)?)?;
    std::fs::create_dir_all(game_dir).map_err(|e| KpError::from_io("No se pudo crear la carpeta del juego", &e))?;
    let mut created: Vec<PathBuf> = Vec::new();
    let result = run_install(&client, dl, pack, game_dir, &parsed, max_concurrent, sink, cancel, &mut created).await;
    match result {
        Ok((downloaded, warnings)) => Ok(CfModpackReport { info: parsed.info, downloaded, warnings }),
        Err(e) => {
            remove_created(&created).await;
            Err(e)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_install(
    client: &Arc<CurseForgeClient>,
    dl: &Downloader,
    pack: &Path,
    game_dir: &Path,
    parsed: &ParsedPack,
    max_concurrent: usize,
    sink: &dyn EventSink,
    cancel: &CancelToken,
    created: &mut Vec<PathBuf>,
) -> KpResult<(usize, Vec<String>)> {
    let mods_dir = game_dir.join(MODS_DIR);
    std::fs::create_dir_all(&mods_dir).map_err(|e| KpError::from_io("No se pudo crear la carpeta mods", &e))?;

    let resolved = resolve_files(client, &parsed.entries, max_concurrent, cancel).await?;
    let mut warnings: Vec<String> = parsed.warnings.clone();
    let mut items: Vec<(String, DownloadItem)> = Vec::new();
    for (entry, res) in parsed.entries.iter().zip(resolved) {
        let label = format!("project {} file {}", entry.project_id, entry.file_id);
        match res.and_then(|file| download_item(&file, &mods_dir)) {
            Ok(item) => items.push((label, item)),
            Err(e) => warnings.push(format!("{label}{}: {}", if entry.required { "" } else { " (opcional)" }, e.message)),
        }
    }

    let batch_size = max_concurrent.clamp(1, MAX_CONCURRENT_LIMIT);
    let mut downloaded = 0usize;
    for chunk in items.chunks(batch_size) {
        for (_, item) in chunk {
            if !item.dest.exists() {
                created.push(item.dest.clone());
            }
        }
        let batch: Vec<DownloadItem> = chunk.iter().map(|(_, item)| item.clone()).collect();
        match dl.fetch_all(batch, STAGE, sink, cancel).await {
            Ok(_) => downloaded += chunk.len(),
            Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
            Err(_) => {
                // Un fallo en el lote no debe arrastrar al resto: se reintenta archivo a archivo
                // (los ya descargados con sha1 correcto se saltan).
                for (label, item) in chunk {
                    match dl.fetch_one(item, STAGE, sink, cancel).await {
                        Ok(()) => downloaded += 1,
                        Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
                        Err(e) => warnings.push(format!("{label}: {}", e.message)),
                    }
                }
            }
        }
    }

    cancel.check()?;
    let prefix = format!("{}/", parsed.info.overrides);
    let pack_path = pack.to_path_buf();
    let game = game_dir.to_path_buf();
    let mut files = std::mem::take(created);
    let (files, result) = tokio::task::spawn_blocking(move || {
        let r = extract_overrides(&pack_path, &game, &prefix, &mut files);
        (files, r)
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, "La extracción de overrides falló").with_detail(e.to_string()))?;
    *created = files;
    warnings.extend(result?);
    Ok((downloaded, warnings))
}

#[cfg(test)]
mod pack_manifest_tests {
    use super::*;

    // Manifests recortados con la forma real del formato oficial de CurseForge.
    const OFFICIAL: &str = r#"{"minecraft":{"version":"1.18.1","modLoaders":[{"id":"fabric-0.19.3","primary":true}]},
        "manifestType":"minecraftModpack","manifestVersion":1,"name":"Simply OptiFabric","version":"1.0.0","author":"x",
        "overrides":"overrides",
        "files":[{"projectID":306612,"fileID":3514555,"required":true,"isLocked":false},
                 {"projectID":308702,"fileID":3790432,"required":true,"isLocked":false}]}"#;

    fn with_files(files: &str) -> String {
        format!(
            r#"{{"minecraft":{{"version":"1.20.1","modLoaders":[{{"id":"forge-47.2.0","primary":true}}]}},
            "manifestType":"minecraftModpack","manifestVersion":1,"name":"P","overrides":"overrides","files":{files}}}"#
        )
    }

    #[test]
    fn oficial_projectid_fileid_mayusculas() {
        let p = parse_manifest(OFFICIAL.as_bytes()).unwrap();
        assert_eq!(p.entries.len(), 2);
        assert_eq!((p.entries[0].project_id, p.entries[0].file_id), (306612, 3514555));
        assert_eq!(p.info.loader, "fabric");
        assert_eq!(p.info.loader_version.as_deref(), Some("0.19.3"));
        assert!(p.warnings.is_empty());
    }

    #[test]
    fn camel_case_tolerado() {
        let m = with_files(r#"[{"projectId":1,"fileId":2,"required":true}]"#);
        assert_eq!(parse_manifest(m.as_bytes()).unwrap().entries.len(), 1);
    }

    #[test]
    fn sin_campos_extra_ni_is_locked() {
        let m = with_files(r#"[{"projectID":1,"fileID":2}]"#);
        let p = parse_manifest(m.as_bytes()).unwrap();
        assert!(p.entries[0].required);
    }

    #[test]
    fn required_false_se_conserva_como_opcional() {
        let m = with_files(r#"[{"projectID":1,"fileID":2,"required":false},{"projectID":3,"fileID":4,"required":true}]"#);
        let p = parse_manifest(m.as_bytes()).unwrap();
        assert_eq!(p.entries.len(), 2);
        assert_eq!(p.info.required_files, 1);
    }

    #[test]
    fn duplicadas_se_unifican_con_aviso() {
        let m = with_files(r#"[{"projectID":1,"fileID":2,"required":false},{"projectID":1,"fileID":2,"required":true}]"#);
        let p = parse_manifest(m.as_bytes()).unwrap();
        assert_eq!(p.entries.len(), 1);
        assert!(p.entries[0].required);
        assert_eq!(p.warnings.len(), 1);
    }

    #[test]
    fn opcional_con_ids_imposibles_se_salta_con_aviso() {
        let m = with_files(
            r#"[{"projectID":0,"fileID":2,"required":false},{"fileID":2,"required":false},{"projectID":5,"fileID":6,"required":true}]"#,
        );
        let p = parse_manifest(m.as_bytes()).unwrap();
        assert_eq!(p.entries.len(), 1);
        assert_eq!(p.warnings.len(), 2);
    }

    #[test]
    fn obligatoria_con_ids_imposibles_se_rechaza() {
        for f in [
            r#"[{"projectID":0,"fileID":2,"required":true}]"#,
            r#"[{"projectID":1,"fileID":0}]"#,
            r#"[{"projectID":1}]"#,
            r#"[{}]"#,
        ] {
            let e = parse_manifest(with_files(f).as_bytes()).err().unwrap();
            assert!(e.message.contains("entrada de archivo inválida"), "{f}: {}", e.message);
        }
    }

    #[test]
    fn ids_negativos_o_texto_se_rechazan() {
        for f in [r#"[{"projectID":-1,"fileID":2}]"#, r#"[{"projectID":"1","fileID":2}]"#, r#"[{"projectID":1.5,"fileID":2}]"#] {
            assert!(parse_manifest(with_files(f).as_bytes()).is_err(), "{f}");
        }
    }

    #[test]
    fn sin_files_es_un_modpack_vacio() {
        let m = r#"{"manifestType":"minecraftModpack","name":"P"}"#;
        assert!(parse_manifest(m.as_bytes()).unwrap().entries.is_empty());
    }

    #[test]
    fn neoforge_y_loader_vanilla() {
        let m = OFFICIAL.replace("fabric-0.19.3", "neoforge-21.1.1");
        let p = parse_manifest(m.as_bytes()).unwrap();
        assert_eq!((p.info.loader.as_str(), p.info.loader_version.as_deref()), ("neoforge", Some("21.1.1")));
        let m = OFFICIAL.replace("fabric-0.19.3", "minecraft");
        assert_eq!(parse_manifest(m.as_bytes()).unwrap().info.loader, "vanilla");
    }

    #[test]
    fn tipo_de_manifest_incorrecto() {
        let m = OFFICIAL.replace("minecraftModpack", "other");
        assert!(parse_manifest(m.as_bytes()).is_err());
    }

    #[test]
    fn overrides_peligroso_no_sale_de_la_carpeta() {
        // El nombre del directorio de overrides solo se usa como prefijo del zip; las rutas se validan al extraer.
        assert!(is_safe_rel("config/a.toml"));
        assert!(!is_safe_rel("../x"));
        assert!(!is_safe_rel("/abs"));
        assert!(!is_safe_rel(r"a\b"));
        // H1-11: mismas reglas que el extractor de Modrinth.
        assert!(!is_safe_rel("config/a.toml."));
        assert!(!is_safe_rel("config/a "));
        assert!(!is_safe_rel("config/x:y"));
        assert!(!is_safe_rel("C:/x"));
        assert!(!is_safe_rel("config/a?.toml"));
        assert!(is_safe_rel("config/a.b.toml"));
    }

    #[test]
    fn extract_overrides_omite_rutas_peligrosas_y_no_pisa_rutas_protegidas() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("p.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&pack).unwrap());
        for (name, data) in [
            ("overrides/config/ok.txt", &b"ok"[..]),
            ("overrides/config/a.toml.", b"punto-final"),
            ("overrides/config/x:y", b"flujo-ntfs"),
            ("overrides/options.txt", b"del-pack"),
            ("overrides/servers.dat", b"del-pack"),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        let game = dir.path().join("game");
        std::fs::create_dir_all(&game).unwrap();
        // El usuario ya tiene su options.txt; servers.dat no existe (instancia nueva).
        std::fs::write(game.join("options.txt"), b"del-usuario").unwrap();
        let mut created = Vec::new();
        let warnings = extract_overrides(&pack, &game, "overrides/", &mut created).unwrap();
        assert_eq!(std::fs::read(game.join("config/ok.txt")).unwrap(), b"ok");
        assert!(!game.join("config/a.toml").exists());
        assert!(!game.join("config/a.toml.").exists());
        assert_eq!(std::fs::read(game.join("options.txt")).unwrap(), b"del-usuario", "no se pisa una ruta protegida existente");
        assert_eq!(std::fs::read(game.join("servers.dat")).unwrap(), b"del-pack", "en una instancia nueva el pack sí la crea");
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }
}
