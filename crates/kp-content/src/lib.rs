//! Instalación de mods con resolución de dependencias (prototipo Kindyr).
//!
//! Flujo: `plan_install` calcula qué instalar (sin descargar nada) y `apply_plan` descarga
//! a `<game_dir>/mods`, verificando sha1, y actualiza el manifiesto `<game_dir>/kindyr-content.json`.
//! El manifiesto guarda, además de los mods, qué dependencias obligatorias tiene cada uno;
//! así se sabe quién necesita a quién al quitar un mod.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use kp_download::{Checksum, DownloadItem, Downloader};
use kp_modrinth::{ModrinthClient, Project, Version};
use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult};
use serde::{Deserialize, Serialize};

pub mod mrpack;
pub mod curseforge;
pub mod update;
pub mod export;
pub mod identify;
pub mod replace;
pub mod single;
pub mod presence;
pub mod gate;

const MANIFEST_FILE: &str = "kindyr-content.json";
const MODS_DIR: &str = "mods";
const MANIFEST_VERSION: u32 = 1;
const MANIFEST_BACKUP_SUFFIX: &str = ".bak";
/// Etapa de eventos de las descargas de mods.
const STAGE: &str = "mods";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledMod {
    pub project_id: String,
    // Los campos de texto que no son identidad toleran su ausencia: un manifiesto editado a mano o de otra
    // versión no debe descartarse entero por faltar el título (S7-05).
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub version_id: String,
    #[serde(default)]
    pub version_number: String,
    pub filename: String,
    #[serde(default)]
    pub sha1: String,
    /// None = lo pidió el usuario; Some(id) = se instaló como dependencia de ese proyecto
    pub required_by: Option<String>,
    /// Proveedor del mod ("modrinth" | "curseforge"). Las entradas antiguas no lo traen (= Modrinth).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Tipo de contenido ("resourcepack", "shader", "datapack", "plugin"). Sin campo = mod (entradas antiguas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl InstalledMod {
    /// Clave del tipo de contenido de la entrada (`mod` si no lo trae).
    pub fn kind_key(&self) -> &str {
        self.kind.as_deref().filter(|k| !k.is_empty()).unwrap_or("mod")
    }

    pub fn is_mod(&self) -> bool {
        self.kind_key() == "mod"
    }
}

/// Carpeta de la instancia (dentro de `game_dir`) de un tipo de contenido.
pub fn kind_dir(kind: &str) -> Option<&'static str> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "mod" => Some("mods"),
        "resourcepack" => Some("resourcepacks"),
        "shader" => Some("shaderpacks"),
        "datapack" => Some("datapacks"),
        "plugin" => Some("plugins"),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    pub project_id: String,
    pub title: String,
    pub version: Version,
    pub required_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InstallPlan {
    pub items: Vec<PlanItem>,
    pub already_installed: Vec<String>,
    /// dependencias obligatorias sin versión compatible
    pub unresolved: Vec<String>,
    /// proyectos marcados como incompatibles con algo ya instalado o del plan
    pub conflicts: Vec<String>,
    /// Archivos desactivados (`.disabled`) de dependencias obligatorias que se reactivan al aplicar.
    #[serde(default)]
    pub reactivate: Vec<String>,
    /// Avisos para el usuario que no bloquean (p. ej. un mod pedido que ya estaba desactivado).
    #[serde(default)]
    pub notes: Vec<String>,
    /// Proyectos que otra instalación en curso en la misma instancia ya va a dejar instalados (con quién los
    /// pide): no se descargan aquí, pero hay que esperar a que acabe y comprobarlo. Solo interno.
    #[serde(skip)]
    pub pending: Vec<(String, Option<String>)>,
}

/// Manifiesto en disco. `requires` mapea cada proyecto instalado a sus dependencias obligatorias.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    mods: Vec<InstalledMod>,
    #[serde(default)]
    requires: BTreeMap<String, Vec<String>>,
}

/// Elemento pendiente de resolver: un proyecto (id o slug) o una versión fijada por una dependencia.
struct Job {
    project_id: Option<String>,
    version_id: Option<String>,
    required_by: Option<String>,
}

// ------------------------------------------------------------------ manifiesto

fn manifest_path(game_dir: &Path) -> PathBuf {
    game_dir.join(MANIFEST_FILE)
}

/// Copia de seguridad del manifiesto (`kindyr-content.json.bak`), como la de `instance.json`.
fn backup_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(MANIFEST_BACKUP_SUFFIX);
    PathBuf::from(p)
}

/// Aviso de que el manifiesto de contenido estaba dañado: se apartó y se recuperó de la copia `.bak`
/// o, si no había copia válida, se empezó de cero. La UI lo consulta con `take_manifest_recovery`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestRecovery {
    /// Copia dañada apartada (`kindyr-content.json.corrupt-<ms>`).
    pub quarantined: PathBuf,
    /// `true` = se restauró la copia `.bak` (no se pierde el grafo de dependencias);
    /// `false` = no había copia válida y el manifiesto empieza vacío.
    pub restored_from_backup: bool,
}

static RECOVERIES: OnceLock<Mutex<HashMap<PathBuf, ManifestRecovery>>> = OnceLock::new();

/// Clave estable de un manifiesto para el registro de recuperaciones.
fn recovery_key(path: &Path) -> PathBuf {
    match (path.parent().and_then(|p| std::fs::canonicalize(p).ok()), path.file_name()) {
        (Some(dir), Some(name)) => dir.join(name),
        _ => path.to_path_buf(),
    }
}

fn note_recovery(path: &Path, recovery: ManifestRecovery) {
    RECOVERIES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).insert(recovery_key(path), recovery);
}

/// Si desde la última consulta el manifiesto de esta instancia estaba dañado y se recuperó (o se reinició),
/// devuelve el aviso una sola vez. Ningún llamador está obligado a consultarlo: las operaciones siguen
/// funcionando; sirve para avisar al usuario de que pudo perderse el grafo de dependencias.
pub fn take_manifest_recovery(game_dir: &Path) -> Option<ManifestRecovery> {
    let key = recovery_key(&manifest_path(game_dir));
    RECOVERIES.get()?.lock().unwrap_or_else(|e| e.into_inner()).remove(&key)
}

/// Copias dañadas del manifiesto (`kindyr-content.json.corrupt-<ms>`) que siguen en disco, más antiguas primero.
/// Persisten entre ejecuciones, a diferencia del aviso en memoria.
pub fn quarantined_manifests(game_dir: &Path) -> Vec<PathBuf> {
    let prefix = format!("{MANIFEST_FILE}.corrupt-");
    let Ok(entries) = std::fs::read_dir(game_dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// Aparta un manifiesto ilegible a `kindyr-content.json.corrupt-<ms>` (como `settings.json`): el archivo
/// roto se conserva para recuperarlo a mano. Devuelve la ruta nueva.
fn quarantine_manifest(path: &Path) -> KpResult<PathBuf> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut dest = path.as_os_str().to_owned();
    dest.push(format!(".corrupt-{ts}"));
    let dest = PathBuf::from(dest);
    std::fs::rename(path, &dest).map_err(|e| KpError::from_io("No se pudo apartar el manifiesto de contenido dañado", &e))?;
    Ok(dest)
}

/// Manifiesto ilegible: se aparta y se intenta restaurar la copia `.bak`; sin copia válida, `M::default()`.
/// En ambos casos queda un aviso consultable con `take_manifest_recovery`.
fn recover_manifest<M: serde::de::DeserializeOwned + Default>(path: &Path) -> KpResult<M> {
    let quarantined = quarantine_manifest(path)?;
    if let Ok(bytes) = std::fs::read(backup_path(path)) {
        if let Ok(m) = serde_json::from_slice::<M>(&bytes) {
            // Mejor esfuerzo: si no se puede reescribir, el valor ya está en memoria y el siguiente guardado lo escribe.
            let _ = kp_types::atomic::atomic_write(path, &bytes);
            note_recovery(path, ManifestRecovery { quarantined, restored_from_backup: true });
            return Ok(m);
        }
    }
    note_recovery(path, ManifestRecovery { quarantined, restored_from_backup: false });
    Ok(M::default())
}

/// Lectura del manifiesto SIN candado (el llamador ya lo tiene). Ausente -> `M::default()`;
/// ilegible -> cuarentena y restauración desde `.bak` (o `M::default()` si no hay copia válida).
fn load_manifest<M: serde::de::DeserializeOwned + Default>(path: &Path) -> KpResult<M> {
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(m) => Ok(m),
            Err(_) => recover_manifest::<M>(path),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(M::default()),
        Err(e) => Err(KpError::from_io("No se pudo leer el manifiesto de contenido", &e)),
    }
}

/// Lee el manifiesto bajo el candado del recurso (nunca ve un archivo a medio escribir).
pub(crate) fn read_manifest_as<M: serde::de::DeserializeOwned + Default>(game_dir: &Path) -> KpResult<M> {
    let path = manifest_path(game_dir);
    kp_types::atomic::with_path_lock(&path, || load_manifest::<M>(&path))
}

/// ÚNICO camino de lectura-modificación-escritura del manifiesto: toma el candado de la ruta, lee
/// (con cuarentena y restauración desde `.bak` si está corrupto), aplica `edit` y, si devuelve `Ok`,
/// guarda con escritura atómica de temporal único y refresca la copia `.bak`. No debe llamarse con el
/// candado ya tomado (no es reentrante) ni retenerse durante descargas: léase antes, descárguese y
/// vuelva a llamar a esta función para fusionar.
pub(crate) fn with_manifest_as<M, T>(game_dir: &Path, edit: impl FnOnce(&mut M) -> KpResult<T>) -> KpResult<T>
where
    M: Serialize + serde::de::DeserializeOwned + Default,
{
    let path = manifest_path(game_dir);
    kp_types::atomic::with_path_lock(&path, || {
        let mut manifest = load_manifest::<M>(&path)?;
        let out = edit(&mut manifest)?;
        std::fs::create_dir_all(game_dir).map_err(|e| KpError::from_io("No se pudo crear la carpeta del juego", &e))?;
        let json = serde_json::to_vec_pretty(&manifest)
            .map_err(|e| KpError::new(ErrorCode::Unknown, "No se pudo serializar el manifiesto").with_detail(e.to_string()))?;
        kp_types::atomic::atomic_write(&path, &json)
            .map_err(|e| KpError::from_io("No se pudo guardar el manifiesto de contenido", &e))?;
        // Copia de seguridad de lo recién guardado (mejor esfuerzo, como la de `instance.json`).
        let _ = kp_types::atomic::atomic_write(&backup_path(&path), &json);
        Ok(out)
    })
}

fn read_manifest(game_dir: &Path) -> KpResult<Manifest> {
    read_manifest_as::<Manifest>(game_dir)
}

fn with_manifest<T>(game_dir: &Path, edit: impl FnOnce(&mut Manifest) -> KpResult<T>) -> KpResult<T> {
    with_manifest_as::<Manifest, T>(game_dir, edit)
}

/// Edita las entradas `mods` del manifiesto como JSON crudo (conserva cualquier campo desconocido).
/// Sin manifiesto no hace nada. Mismo candado y escritura que el resto.
pub fn edit_mods_json(game_dir: &Path, edit: impl FnOnce(&mut Vec<serde_json::Value>)) -> KpResult<()> {
    let path = manifest_path(game_dir);
    if !path.exists() {
        return Ok(());
    }
    with_manifest_as::<serde_json::Value, ()>(game_dir, |doc| {
        // Manifiesto reiniciado tras una corrupción sin copia válida: se guarda un objeto vacío, no `null`.
        if doc.is_null() {
            *doc = serde_json::json!({});
        }
        if let Some(mods) = doc.get_mut("mods").and_then(serde_json::Value::as_array_mut) {
            edit(mods);
        }
        Ok(())
    })
}

/// Mods instalados según el manifiesto. Sin manifiesto, lista vacía.
pub fn list_installed(game_dir: &Path) -> KpResult<Vec<InstalledMod>> {
    Ok(read_manifest(game_dir)?.mods)
}

// ------------------------------------------------------------------ validaciones

/// Nombre de archivo seguro para `mods/`: un solo componente normal, sin separadores,
/// sin `..`, sin caracteres de control ni caracteres prohibidos en Windows.
pub fn is_safe_filename(name: &str) -> bool {
    if name.is_empty() || name.len() > 200 || name.starts_with('.') || name.contains("..") {
        return false;
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return false;
    }
    if name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return false;
    }
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
}

/// URL de descarga aceptable: `https`, o `http` solo hacia esta misma máquina (loopback: no sale a la red; lo
/// usan los tests con servidores locales). Sin credenciales incrustadas.
pub(crate) fn is_secure_download_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else { return false };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => match url.host() {
            Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        },
        _ => false,
    }
}

/// Política común de descarga de contenido (S7-04 / H1-02): URL segura y hash obligatorio. Devuelve el sha1
/// normalizado (sin espacios, en minúsculas). Mismo criterio que `single.rs`.
pub(crate) fn require_verified_download(url: &str, sha1: &str, what: &str) -> KpResult<String> {
    if !is_secure_download_url(url) {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "URL de descarga inválida (solo HTTPS).").with_detail(format!("{what}: {url}")));
    }
    let sha1 = sha1.trim().to_ascii_lowercase();
    if sha1.is_empty() {
        return Err(KpError::new(
            ErrorCode::InvalidMetadata,
            "Descarga bloqueada por seguridad: el proveedor no entrega un hash verificable.",
        )
        .with_detail(what.to_string()));
    }
    Ok(sha1)
}

/// Quita el archivo anterior de un contenido (nombre activo y variante `.disabled`) DESPUÉS de haber registrado
/// el nuevo en el manifiesto. Nunca devuelve error: con el manifiesto ya cambiado, fallar aquí solo dejaría a
/// la UI mostrando un error de algo que sí se hizo. Si un archivo no se puede borrar (jar abierto por el juego,
/// antivirus), el activo se renombra a `.disabled` para que no cargue dos versiones; si tampoco se puede, se
/// avisa por el log y el usuario puede quitarlo a mano. `keep` es el nombre nuevo (no se toca).
pub(crate) fn retire_old_files(folder: &Path, old_filename: &str, keep: &str, sink: &dyn EventSink) {
    if !is_safe_filename(old_filename) {
        return;
    }
    let disabled = format!("{old_filename}.disabled");
    for name in [old_filename.to_string(), disabled] {
        if name == keep {
            continue;
        }
        let path = folder.join(&name);
        let err = match std::fs::remove_file(&path) {
            Ok(()) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => e,
        };
        let renamed = !name.ends_with(".disabled") && {
            let target = folder.join(format!("{name}.disabled"));
            let _ = std::fs::remove_file(&target);
            std::fs::rename(&path, &target).is_ok()
        };
        let message = if renamed {
            format!("No se pudo borrar la versión anterior «{name}» ({err}); se desactivó (.disabled) para que no cargue duplicada.")
        } else {
            format!("No se pudo borrar la versión anterior «{name}» ({err}). Quítala a mano de la carpeta del contenido: puede cargar duplicada.")
        };
        sink.emit(Event::Log { level: "warn".into(), message });
    }
}

/// Entrada mínima del manifiesto para decidir y ejecutar un borrado (sirve a Modrinth y a CurseForge).
pub(crate) struct Row<'a> {
    pub project_id: &'a str,
    pub has_required_by: bool,
    pub filename: &'a str,
    pub kind: &'a str,
}

/// Proyectos que se quitan al pedir `project_id`: él y las dependencias instaladas por él que nadie más
/// necesita. El primero es siempre `project_id`. Error si no está instalado o si otro mod instalado lo requiere.
pub(crate) fn removal_closure(
    project_id: &str,
    rows: &[Row<'_>],
    requires: &BTreeMap<String, Vec<String>>,
) -> KpResult<Vec<String>> {
    if !rows.iter().any(|m| m.project_id == project_id) {
        return Err(KpError::new(ErrorCode::InstanceInvalid, format!("El mod '{project_id}' no está instalado")));
    }
    let installed: HashSet<&str> = rows.iter().map(|m| m.project_id).collect();
    let owner = requires
        .iter()
        .find(|(owner, deps)| owner.as_str() != project_id && installed.contains(owner.as_str()) && deps.iter().any(|d| d == project_id))
        .map(|(owner, _)| owner.clone());
    if let Some(owner) = owner {
        return Err(KpError::new(
            ErrorCode::InstanceInvalid,
            format!("'{project_id}' es una dependencia de '{owner}', que sigue instalado"),
        ));
    }

    let mut removed: Vec<String> = vec![project_id.to_string()];
    loop {
        let mut changed = false;
        for m in rows {
            if removed.iter().any(|r| r == m.project_id) || !m.has_required_by {
                continue;
            }
            let needed_by_removed = requires.iter().any(|(owner, deps)| removed.contains(owner) && deps.iter().any(|d| d == m.project_id));
            let still_needed = requires
                .iter()
                .any(|(owner, deps)| !removed.contains(owner) && installed.contains(owner.as_str()) && deps.iter().any(|d| d == m.project_id));
            if needed_by_removed && !still_needed {
                removed.push(m.project_id.to_string());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Ok(removed)
}

/// Resultado de borrar los archivos de varias entradas.
pub(crate) struct Deleted {
    /// Proyectos cuyo archivo ya no está en disco (borrado o inexistente): son los que se quitan del manifiesto.
    pub ids: Vec<String>,
    /// Error parcial si algún archivo no se pudo borrar; esas entradas siguen en el manifiesto.
    pub error: Option<KpError>,
}

/// Borra el archivo (y su variante `.disabled`) de cada entrada de `victims`; la primera es la pedida por el
/// usuario. Valida TODOS los nombres antes de borrar nada. Si falla la primera no se toca ninguna dependencia
/// (siguen necesitándola) y se devuelve el error sin cambios; si fallan las demás se borra todo lo posible
/// y el fallo parcial va en `Deleted::error`.
pub(crate) fn delete_entry_files(game_dir: &Path, victims: &[Row<'_>]) -> KpResult<Deleted> {
    if victims.iter().any(|m| !is_safe_filename(m.filename)) {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "Nombre de archivo no válido en el manifiesto"));
    }
    let mut ids = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for (i, m) in victims.iter().enumerate() {
        let folder = game_dir.join(kind_dir(m.kind).unwrap_or(MODS_DIR));
        let mut failed: Option<std::io::Error> = None;
        for name in [m.filename.to_string(), format!("{}.disabled", m.filename)] {
            match std::fs::remove_file(folder.join(&name)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    failed.get_or_insert(e);
                }
            }
        }
        match failed {
            None => ids.push(m.project_id.to_string()),
            Some(e) if i == 0 => return Err(KpError::from_io("No se pudo borrar el mod", &e)),
            Some(e) => failures.push(format!("{}: {e}", m.filename)),
        }
    }
    let error = (!failures.is_empty()).then(|| {
        KpError::new(
            ErrorCode::Disk,
            format!(
                "Se quitó el mod, pero {} dependencia(s) no se pudieron borrar (¿en uso?) y siguen en la lista.",
                failures.len()
            ),
        )
        .with_detail(failures.join("; "))
    });
    Ok(Deleted { ids, error })
}

/// Loaders que se piden a Modrinth, en orden de preferencia. Quilt admite mods de Fabric.
/// Loaders que se buscan para un mod: con `exact` solo el pedido (sin respaldo de Fabric para Quilt).
fn loader_candidates_for(loader: &str, exact: bool) -> Vec<String> {
    if exact {
        return vec![loader.trim().to_lowercase()];
    }
    loader_candidates(loader)
}

fn loader_candidates(loader: &str) -> Vec<String> {
    let l = loader.trim().to_lowercase();
    if l == "quilt" {
        vec!["quilt".to_string(), "fabric".to_string()]
    } else {
        vec![l]
    }
}

/// Elige la versión más nueva compatible (la API la ordena de nueva a antigua); prefiere release.
fn pick_version(list: Vec<Version>, mc_version: &str, loader: &str) -> Option<Version> {
    let usable: Vec<Version> = list
        .into_iter()
        .filter(|v| v.primary_file().is_some())
        .filter(|v| v.game_versions.is_empty() || v.game_versions.iter().any(|g| g == mc_version))
        .filter(|v| v.loaders.is_empty() || v.loaders.iter().any(|l| l.eq_ignore_ascii_case(loader)))
        .collect();
    usable
        .iter()
        .find(|v| v.version_type == "release")
        .or_else(|| usable.first())
        .cloned()
}

async fn compatible_version(
    client: &ModrinthClient,
    dl: &Downloader,
    project_id: &str,
    mc_version: &str,
    loader: &str,
    exact: bool,
) -> KpResult<Option<Version>> {
    for candidate in loader_candidates_for(loader, exact) {
        let list = client.versions(dl, project_id, Some(mc_version), Some(candidate.as_str())).await?;
        if let Some(v) = pick_version(list, mc_version, &candidate) {
            return Ok(Some(v));
        }
    }
    Ok(None)
}

fn required_ids(version: &Version) -> Vec<String> {
    version
        .dependencies
        .iter()
        .filter(|d| d.dependency_type == "required")
        .filter_map(|d| d.project_id.clone())
        .collect()
}

fn dedupe(items: &mut Vec<String>) {
    let mut seen = HashSet::new();
    items.retain(|i| seen.insert(i.clone()));
}

// ------------------------------------------------------------------ planificación

/// Calcula qué instalar: el proyecto pedido y, en anchura, todas sus dependencias "required"
/// (transitivas). Si la dependencia fija version_id se usa esa; si no, la versión compatible más
/// nueva (prefiere release sobre beta/alpha). Sin ciclos ni duplicados. Lo ya instalado (según el
/// manifiesto) no se repite. No descarga nada.
pub async fn plan_install(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    project: &str,
) -> KpResult<InstallPlan> {
    plan_install_with(client, dl, game_dir, mc_version, loader, project, false).await
}

/// Igual que `plan_install`, pero solo acepta versiones que declaren exactamente ese `loader`
/// (sin el respaldo Fabric de Quilt). Para dependencias base que deben casar con el loader pedido.
pub async fn plan_install_exact(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    project: &str,
) -> KpResult<InstallPlan> {
    plan_install_with(client, dl, game_dir, mc_version, loader, project, true).await
}

async fn plan_install_with(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    project: &str,
    exact: bool,
) -> KpResult<InstallPlan> {
    plan_install_gated(client, dl, game_dir, mc_version, loader, &[(project.to_string(), None)], exact, &HashSet::new()).await
}

/// Lo que se pide a la API para un elemento de la cola. Se hace en paralelo para todos los de un mismo nivel
/// de dependencias; las decisiones se toman después, en orden, con estos resultados.
struct Fetched {
    fixed: Option<KpResult<Version>>,
    project: KpResult<Project>,
    /// `None` si no hizo falta pedirla (versión fijada o proyecto que ya está en la instancia).
    compatible: Option<KpResult<Option<Version>>>,
}

async fn fetch_job(
    client: &ModrinthClient,
    dl: &Downloader,
    job: &Job,
    mc_version: &str,
    loader: &str,
    exact: bool,
    skip_versions: bool,
) -> Fetched {
    if let Some(vid) = &job.version_id {
        let fixed = client.version(dl, vid).await;
        let key = match (&job.project_id, &fixed) {
            (Some(p), _) => Some(p.clone()),
            (None, Ok(v)) => Some(v.project_id.clone()),
            (None, Err(_)) => None,
        };
        let project = match key {
            Some(k) => client.project(dl, &k).await,
            None => Err(KpError::new(ErrorCode::InvalidMetadata, "versión no encontrada")),
        };
        return Fetched { fixed: Some(fixed), project, compatible: None };
    }
    let Some(key) = job.project_id.clone() else {
        return Fetched { fixed: None, project: Err(KpError::new(ErrorCode::InvalidMetadata, "sin proyecto")), compatible: None };
    };
    if skip_versions {
        return Fetched { fixed: None, project: client.project(dl, &key).await, compatible: None };
    }
    // Proyecto y versiones salen a la vez: la API acepta el id o el slug en las dos rutas.
    let (project, compatible) = tokio::join!(client.project(dl, &key), compatible_version(client, dl, &key, mc_version, loader, exact));
    Fetched { fixed: None, project, compatible: Some(compatible) }
}

/// Planifica varias raíces (cada una con quién la pide) con la coordinación de instalaciones simultáneas:
/// lo que otra instalación en curso va a dejar instalado (`pending`, claves `mr:<id>`) no se repite y queda
/// anotado en `plan.pending` para que el llamador espere a que termine y compruebe el resultado.
async fn plan_install_gated(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    roots: &[(String, Option<String>)],
    exact: bool,
    pending: &HashSet<String>,
) -> KpResult<InstallPlan> {
    let manifest = read_manifest(game_dir)?;
    let installed: HashSet<String> = manifest.mods.iter().map(|m| m.project_id.clone()).collect();
    // Lo que ya hay en la instancia por cualquier vía (manifiesto, jar a mano, desactivado). Leer y hashear los
    // jars se hace mientras se consulta la API del primer nivel (no depende de ella).
    let mut present: Option<presence::Presence> = None;
    let mut plan = InstallPlan::default();
    let mut visited: HashSet<String> = HashSet::new();
    let mut level: Vec<Job> = roots
        .iter()
        .map(|(p, by)| Job { project_id: Some(p.clone()), version_id: None, required_by: by.clone() })
        .collect();
    // Proyectos que los mods del plan declaran incompatibles.
    let mut incompatible: Vec<String> = Vec::new();

    while !level.is_empty() {
        // Un mismo (proyecto, versión) pedido dos veces en el nivel se consulta una sola vez.
        let mut seen: HashSet<(Option<String>, Option<String>)> = HashSet::new();
        level.retain(|j| seen.insert((j.project_id.clone(), j.version_id.clone())));
        let fetch = futures_util::future::join_all(level.iter().map(|job| {
            let skip = job.version_id.is_none()
                && job.project_id.as_deref().is_some_and(|p| {
                    installed.contains(p) || present.as_ref().is_some_and(|pr| pr.find(&presence::keys_modrinth(p)).is_some())
                });
            fetch_job(client, dl, job, mc_version, loader, exact, skip)
        }));
        let fetched = match present {
            Some(_) => fetch.await,
            None => {
                let (fetched, scanned) = tokio::join!(fetch, presence::scan_async(game_dir, &manifest.mods));
                present = Some(scanned);
                fetched
            }
        };
        let present_now = present.as_ref().expect("escaneo hecho");
        let mut next: Vec<Job> = Vec::new();
        for (job, fetched) in level.into_iter().zip(fetched) {
            let fixed: Option<Version> = match fetched.fixed {
                Some(Ok(v)) => Some(v),
                Some(Err(e)) if e.code == ErrorCode::InvalidMetadata => {
                    plan.unresolved.push(job.project_id.clone().or_else(|| job.version_id.clone()).unwrap_or_default());
                    continue;
                }
                Some(Err(e)) => return Err(e),
                None => None,
            };
            let key = match (&job.project_id, &fixed) {
                (Some(p), _) => p.clone(),
                (None, Some(v)) => v.project_id.clone(),
                (None, None) => continue,
            };
            let proj = match fetched.project {
                Ok(p) => p,
                Err(e) if e.code == ErrorCode::InvalidMetadata => {
                    plan.unresolved.push(key);
                    continue;
                }
                Err(e) => return Err(e),
            };
            if !visited.insert(proj.id.clone()) {
                continue;
            }
            let required = job.required_by.is_some();
            // El slug también cuenta: un mod puesto desde CurseForge o a mano no tiene el id de Modrinth, pero su jar
            // sí trae el mismo id de mod (sin esto, p. ej. Fabric Language Kotlin quedaba dos veces).
            if let Some(found) = present_now.find(&presence::keys_modrinth_slug(&proj.id, &proj.slug)) {
                note_present(&mut plan, found, required, &proj.id, &proj.title);
                continue;
            }
            if installed.contains(&proj.id) {
                plan.already_installed.push(proj.id.clone());
                continue;
            }
            // Otra instalación en curso en esta instancia ya va a dejar este proyecto: no se baja otra vez.
            if pending.contains(&mr_key(&proj.id)) {
                plan.pending.push((proj.id.clone(), job.required_by.clone()));
                continue;
            }
            let found = match fixed {
                Some(v) => Some(v),
                None => match fetched.compatible {
                    Some(r) => r?,
                    None => compatible_version(client, dl, &proj.id, mc_version, loader, exact).await?,
                },
            };
            let Some(mut version) = found else {
                plan.unresolved.push(proj.id.clone());
                continue;
            };
            if !version.primary_file().is_some_and(|f| is_safe_filename(&f.filename)) {
                plan.unresolved.push(proj.id.clone());
                continue;
            }
            // Mismo archivo ya en mods\ (puesto a mano o de otra plataforma): no se descarga otra vez.
            if let Some(found) = version.primary_file().and_then(|f| present_now.find_sha1(&f.sha1)) {
                note_present(&mut plan, found, required, &proj.id, &proj.title);
                continue;
            }

            for dep in version.dependencies.iter_mut() {
                match dep.dependency_type.as_str() {
                    "required" => {
                        if dep.project_id.is_none() {
                            let Some(vid) = dep.version_id.clone() else { continue };
                            match client.version(dl, &vid).await {
                                Ok(v) => dep.project_id = Some(v.project_id),
                                Err(e) if e.code == ErrorCode::InvalidMetadata => {
                                    plan.unresolved.push(vid);
                                    continue;
                                }
                                Err(e) => return Err(e),
                            }
                        }
                        next.push(Job {
                            project_id: dep.project_id.clone(),
                            version_id: dep.version_id.clone(),
                            required_by: Some(proj.id.clone()),
                        });
                    }
                    "incompatible" => {
                        if let Some(p) = &dep.project_id {
                            incompatible.push(p.clone());
                        }
                    }
                    _ => {}
                }
            }

            plan.items.push(PlanItem {
                project_id: proj.id.clone(),
                title: proj.title.clone(),
                version,
                required_by: job.required_by.clone(),
            });
        }
        level = next;
    }

    // Conflictos: incompatibilidades declaradas por el plan con algo del plan o ya instalado,
    // y las declaradas por los ya instalados contra algo del plan (consulta best effort).
    let planned: HashSet<String> = plan.items.iter().map(|i| i.project_id.clone()).collect();
    for target in &incompatible {
        if (planned.contains(target) || installed.contains(target)) && !plan.conflicts.contains(target) {
            plan.conflicts.push(target.clone());
        }
    }
    if !plan.items.is_empty() {
        // Las versiones instaladas (solo las de Modrinth) se piden todas juntas y, si el endpoint de lotes falla,
        // en paralelo una a una. Quedan en la caché del cliente para la próxima instalación.
        let ids: Vec<String> = manifest
            .mods
            .iter()
            .filter(|m| m.source.as_deref().is_none_or(|s| s == "modrinth"))
            .map(|m| m.version_id.clone())
            .collect();
        let versions: Vec<Version> = match client.versions_by_ids(dl, &ids).await {
            Ok(v) => v,
            Err(_) => futures_util::future::join_all(ids.iter().map(|id| client.version(dl, id)))
                .await
                .into_iter()
                .filter_map(Result::ok)
                .collect(),
        };
        for v in versions {
            for dep in v.dependencies.iter().filter(|d| d.dependency_type == "incompatible") {
                if let Some(p) = &dep.project_id {
                    if planned.contains(p) && !plan.conflicts.contains(p) {
                        plan.conflicts.push(p.clone());
                    }
                }
            }
        }
    }
    dedupe(&mut plan.unresolved);
    dedupe(&mut plan.already_installed);
    Ok(plan)
}

/// Clave de reserva de un proyecto de Modrinth en la puerta de la instancia.
pub fn mr_key(project_id: &str) -> String {
    format!("mr:{project_id}")
}

/// Resultado de `install_gated`: el plan fusionado de todas las rondas y lo instalado.
pub struct GatedInstall {
    pub plan: InstallPlan,
    pub installed: Vec<InstalledMod>,
}

/// Planifica e instala `roots` (proyecto y quién lo pide) con la coordinación de instalaciones simultáneas
/// en la instancia: resolver y reservar va en serie (candado de la instancia); las descargas, no.
/// - `strict`: un plan con dependencias sin versión o conflictos falla entero (instalar un mod). Sin `strict`
///   (dependencias de una versión fijada) se instala lo resoluble y se ignora el resto.
/// - `own`: claves que el propio llamador tiene reservadas (no se espera por ellas).
/// Si una dependencia quedó en manos de otra instalación, al terminar se espera a que acabe y, si no llegó a
/// instalarse (falló), se instala aquí, hasta tres rondas.
pub async fn install_gated(
    client: &ModrinthClient,
    dl: &Downloader,
    game_dir: &Path,
    mc_version: &str,
    loader: &str,
    roots: &[(String, Option<String>)],
    exact: bool,
    strict: bool,
    own: &HashSet<String>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<GatedInstall> {
    let gate = gate::gate_for(game_dir);
    let mut merged = InstallPlan::default();
    let mut installed_all: Vec<InstalledMod> = Vec::new();
    let mut roots: Vec<(String, Option<String>)> = roots.to_vec();
    for _round in 0..3 {
        cancel.check()?;
        let (mut plan, reservation) = {
            let _guard = gate.lock_resolve().await;
            let pending = gate.reserved();
            let plan = plan_install_gated(client, dl, game_dir, mc_version, loader, &roots, exact, &pending).await?;
            let reservation = gate.reserve(plan.items.iter().map(|i| mr_key(&i.project_id)));
            (plan, reservation)
        };
        if !strict {
            plan.unresolved.clear();
            plan.conflicts.clear();
        }
        let applied = apply_plan(dl, game_dir, &plan, sink, cancel).await;
        drop(reservation);
        installed_all.extend(applied?);
        let pending_deps = std::mem::take(&mut plan.pending);
        merge_plan(&mut merged, plan);
        if pending_deps.is_empty() {
            break;
        }
        // Lo que dejó pendiente otra instalación: se espera y se comprueba que de verdad quedó instalado.
        let keys: Vec<String> = pending_deps.iter().map(|(p, _)| mr_key(p)).collect();
        gate.wait_released(&keys, own, cancel).await?;
        let have: HashSet<String> = read_manifest(game_dir)?.mods.iter().map(|m| m.project_id.clone()).collect();
        roots = pending_deps.into_iter().filter(|(p, _)| !have.contains(p)).collect();
        if roots.is_empty() {
            break;
        }
    }
    Ok(GatedInstall { plan: merged, installed: installed_all })
}

fn merge_plan(into: &mut InstallPlan, from: InstallPlan) {
    for item in from.items {
        if !into.items.iter().any(|i| i.project_id == item.project_id) {
            into.items.push(item);
        }
    }
    into.already_installed.extend(from.already_installed);
    into.unresolved.extend(from.unresolved);
    into.conflicts.extend(from.conflicts);
    into.reactivate.extend(from.reactivate);
    into.notes.extend(from.notes);
    dedupe(&mut into.already_installed);
    dedupe(&mut into.unresolved);
    dedupe(&mut into.conflicts);
    dedupe(&mut into.reactivate);
    dedupe(&mut into.notes);
}

// ------------------------------------------------------------------ aplicación

/// Registra un mod que ya está en la instancia: activo -> nada; desactivado y obligatorio -> se
/// reactiva al aplicar; desactivado y pedido por el usuario -> aviso.
pub(crate) fn note_present(plan: &mut InstallPlan, found: &presence::Found, required: bool, project_id: &str, title: &str) {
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
    plan.already_installed.push(project_id.to_string());
}

/// Reactiva los archivos desactivados que pide el plan. Un fallo no detiene la instalación, pero tampoco se
/// calla (H1-07): se avisa por el log del evento y se devuelven los nombres que no se pudieron reactivar
/// (una dependencia obligatoria sigue desactivada).
pub(crate) fn reactivate_files(game_dir: &Path, names: &[String], sink: &dyn EventSink) -> Vec<String> {
    let mut failed = Vec::new();
    for name in names {
        let result = if is_safe_filename(name) {
            presence::activate(game_dir, name)
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "nombre de archivo no válido"))
        };
        if let Err(e) = result {
            sink.emit(Event::Log {
                level: "warn".into(),
                message: format!("No se pudo reactivar la dependencia «{name}» ({e}); sigue desactivada."),
            });
            failed.push(name.clone());
        }
    }
    failed
}

async fn remove_created(paths: &[PathBuf]) {
    for p in paths {
        let _ = tokio::fs::remove_file(p).await;
        let mut part = p.as_os_str().to_owned();
        part.push(".part");
        let _ = tokio::fs::remove_file(PathBuf::from(part)).await;
    }
}

/// Descarga a `<game_dir>/mods` verificando sha1 y actualiza el manifiesto (escritura atómica).
/// Si el plan tiene `unresolved` o `conflicts` no descarga nada y devuelve error. Si una descarga
/// falla o se cancela, borra los archivos nuevos de esta operación y no toca el manifiesto.
pub async fn apply_plan(
    dl: &Downloader,
    game_dir: &Path,
    plan: &InstallPlan,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<Vec<InstalledMod>> {
    if !plan.unresolved.is_empty() {
        return Err(KpError::new(
            ErrorCode::InvalidMetadata,
            "Hay dependencias obligatorias sin versión compatible; no se instala nada.",
        )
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
    reactivate_files(game_dir, &plan.reactivate, sink);

    let manifest = read_manifest(game_dir)?;
    let mods_dir = game_dir.join(MODS_DIR);
    let mut downloads: Vec<DownloadItem> = Vec::new();
    let mut added: Vec<InstalledMod> = Vec::new();
    let mut requires: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut filenames: HashSet<String> = manifest.mods.iter().map(|m| m.filename.clone()).collect();

    for item in &plan.items {
        if manifest.mods.iter().any(|m| m.project_id == item.project_id) || added.iter().any(|m| m.project_id == item.project_id) {
            continue;
        }
        let file = item.version.primary_file().ok_or_else(|| {
            KpError::new(ErrorCode::InvalidMetadata, format!("'{}' no tiene archivos descargables", item.title))
        })?;
        if !is_safe_filename(&file.filename) {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "Nombre de archivo no válido en la respuesta de Modrinth")
                .with_detail(format!("{}: {:?}", item.project_id, file.filename)));
        }
        if !filenames.insert(file.filename.clone()) {
            return Err(KpError::new(ErrorCode::InstanceInvalid, "Dos mods usarían el mismo archivo")
                .with_detail(file.filename.clone()));
        }
        // Mismo criterio que `single.rs`: URL https y hash obligatorio (S7-04). Sin hash, `file_matches` daría por
        // bueno cualquier archivo no vacío ya presente y la descarga no se verificaría.
        let sha1 = require_verified_download(&file.url, &file.sha1, &format!("{}: {}", item.project_id, file.filename))?;
        downloads.push(DownloadItem {
            url: file.url.clone(),
            dest: mods_dir.join(&file.filename),
            checksum: Some(Checksum::Sha1(sha1.clone())),
            size: (file.size > 0).then_some(file.size),
        });
        requires.insert(item.project_id.clone(), required_ids(&item.version));
        added.push(InstalledMod {
            project_id: item.project_id.clone(),
            title: item.title.clone(),
            version_id: item.version.id.clone(),
            version_number: item.version.version_number.clone(),
            filename: file.filename.clone(),
            sha1,
            required_by: item.required_by.clone(),
            source: Some("modrinth".to_string()),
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

    // El manifiesto leído al empezar puede haber cambiado durante la descarga (altas/bajas
    // concurrentes): se vuelve a leer y se fusiona bajo candado, sin pisar lo ajeno.
    let merged = with_manifest(game_dir, |m| {
        m.version = MANIFEST_VERSION;
        for a in &added {
            if !m.mods.iter().any(|x| x.project_id == a.project_id) {
                m.mods.push(a.clone());
                if let Some(r) = requires.get(&a.project_id) {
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

// ------------------------------------------------------------------ quitar

/// Quita un mod (archivo y entrada del manifiesto). Si es dependencia de otro mod instalado,
/// devuelve `InstanceInvalid` nombrándolo. Además quita las dependencias que se instalaron por
/// él (`required_by`) y que ya nadie más necesita. Devuelve los project_id quitados.
///
/// Borrado parcial (S7-03): se valida todo antes de borrar; si el archivo pedido no se puede borrar no se
/// toca nada. Si falla alguna dependencia, se borra todo lo posible, el manifiesto se guarda SOLO sin lo que
/// de verdad se borró y se devuelve un error parcial (las dependencias que siguen en disco siguen listadas).
pub fn remove(game_dir: &Path, project_id: &str) -> KpResult<Vec<String>> {
    let (removed, partial) = with_manifest(game_dir, |manifest| {
        let rows: Vec<Row<'_>> = manifest
            .mods
            .iter()
            .map(|m| Row { project_id: &m.project_id, has_required_by: m.required_by.is_some(), filename: &m.filename, kind: m.kind_key() })
            .collect();
        let closure = removal_closure(project_id, &rows, &manifest.requires)?;
        // Misma ordenación que `closure`: la pedida primero.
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


#[cfg(test)]
mod base_candidates_tests {
    use super::loader_candidates_for;

    #[test]
    fn exact_loader_never_falls_back_to_fabric() {
        // Quilt normal busca quilt y luego fabric; la dependencia base de Quilt (QSL) debe buscar solo quilt.
        assert_eq!(loader_candidates_for("quilt", false), vec!["quilt".to_string(), "fabric".to_string()]);
        assert_eq!(loader_candidates_for("quilt", true), vec!["quilt".to_string()]);
        assert_eq!(loader_candidates_for(" Fabric ", true), vec!["fabric".to_string()]);
    }
}
