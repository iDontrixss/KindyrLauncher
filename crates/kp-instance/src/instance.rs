//! Gestor de instancias: una carpeta por instancia con `instance.json` y la carpeta de juego.
//!
//! Estructura en disco: `<root>/instances/<id>/instance.json` y `<root>/instances/<id>/minecraft/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kp_types::{ErrorCode, KpError, KpResult};
use serde::{Deserialize, Serialize};

use crate::is_safe_component;

const INSTANCE_FILE: &str = "instance.json";
const GAME_DIR: &str = "minecraft";
/// Papelera de borrados, dentro de la raíz del store (fuera de `instances/`, así que `list()` no la ve).
const TRASH_DIR: &str = ".trash";
const GAME_SUBDIRS: [&str; 4] = ["mods", "config", "saves", "resourcepacks"];
const MIN_MEMORY_MB: u32 = 512;
const MAX_MEMORY_MB: u32 = 32768;
const MAX_NAME_CHARS: usize = 64;
const MAX_SLUG_LEN: usize = 32;
const MAX_ID_LEN: usize = 48;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    #[default]
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    Neoforge,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub loader: Loader,
    pub loader_version: Option<String>,
    /// Id a lanzar: el de Mojang o el del perfil de Fabric.
    pub version_id: String,
    /// Milisegundos desde la época Unix.
    pub created_at: u64,
    pub memory_mb: u32,

    // Campos opcionales (compatibles hacia atrás: ausentes en instance.json antiguos).
    /// Carpeta de juego fuera de `<root>/instances/<id>` (adopción en sitio). Debe ser absoluta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_game_dir: Option<PathBuf>,
    /// Memoria mínima (`-Xms`) en MB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_min_mb: Option<u32>,
    /// Java elegido para esta instancia (ruta del JAVA_HOME o del ejecutable). `None` = automático.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_home: Option<String>,
    /// Argumentos extra de JVM/juego separados por espacios.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_args: Option<String>,
    /// GPU propia: `auto`, `high` o `low`. `None` = la de los ajustes generales.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_preference: Option<String>,
    /// Ruta absoluta del icono, o `fa:<nombre>` para un preset de Font Awesome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Color de fondo `#rrggbb` del preset de icono.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_color: Option<String>,
    /// Canal de versión (`release`, `snapshot`...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_type: Option<String>,
    /// Tipo de instancia: `vanilla`, `loader` o `modpack`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Origen del modpack: `modrinth` o `curseforge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modpack_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modpack_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modpack_slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modpack_version_id: Option<String>,
    /// Solo lectura: `Some(motivo)` si `instance.json` está corrupto (la instancia sale en `list()`
    /// como dañada). Nunca se escribe en disco.
    #[serde(default, skip_serializing)]
    pub damaged: Option<String>,
    /// Solo lectura: `true` si en esta lectura se reparó `instance.json` desde `instance.json.bak`
    /// (el roto queda apartado como `instance.json.corrupt-<ms>`). Nunca se escribe en disco.
    #[serde(default, skip_serializing)]
    pub repaired: bool,
    /// Milisegundos Unix de la última modificación.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    /// Milisegundos Unix de la última partida (reservado; Electron no lo guarda).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played_ms: Option<u64>,
    /// Tiempo jugado en ms (reservado; Electron no lo guarda).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_time_ms: Option<u64>,
    /// Id de origen en el launcher Electron (marca de adopción, para la idempotencia).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_id: Option<String>,
    /// Carpeta de datos Electron de la que se adoptó.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_root: Option<PathBuf>,
    /// Origen de una instancia importada de otro launcher: `external:<launcher>` (igual que `instance.json`
    /// del original). Ausente en las instancias creadas aquí o en las anteriores a este campo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

pub struct InstanceStore {
    root: PathBuf,
}

fn invalid(msg: impl Into<String>) -> KpError {
    KpError::new(ErrorCode::InstanceInvalid, msg)
}

/// Id de instancia: [a-z0-9-], de 1 a 48 caracteres. Rechaza separadores y `..`.
fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn validate_name(name: &str) -> KpResult<String> {
    let trimmed = name.trim();
    let len = trimmed.chars().count();
    if len == 0 || len > MAX_NAME_CHARS {
        return Err(invalid(format!("El nombre debe tener entre 1 y {MAX_NAME_CHARS} caracteres")));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(invalid("El nombre no puede contener caracteres de control"));
    }
    Ok(trimmed.to_string())
}

/// Slug ASCII en minúsculas: separadores y caracteres no ASCII pasan a '-'.
fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(MAX_SLUG_LEN);
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "instancia".to_string()
    } else {
        out
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Escritura atómica de `instance.json` (temporal único, fsync, rename) más una copia de respaldo
/// `instance.json.bak` (mejor esfuerzo) para poder avisar de una instancia dañada sin perder sus datos.
fn write_atomic(path: &Path, data: &[u8]) -> KpResult<()> {
    kp_types::atomic::atomic_write(path, data).map_err(|e| KpError::from_io("No se pudo guardar instance.json", &e))?;
    let _ = kp_types::atomic::atomic_write(&backup_path(path), data);
    Ok(())
}

fn backup_path(path: &Path) -> PathBuf {
    let mut bak = path.as_os_str().to_owned();
    bak.push(".bak");
    PathBuf::from(bak)
}

/// Lee la copia de respaldo de `instance.json` (si existe y es válida para este id).
fn read_backup(dir: &Path, id: &str) -> Option<Instance> {
    let bytes = fs::read(backup_path(&dir.join(INSTANCE_FILE))).ok()?;
    serde_json::from_slice::<Instance>(&bytes).ok().filter(|i| i.id == id)
}

/// Repara un `instance.json` ilegible o corrupto con la copia `instance.json.bak`, si esa copia es
/// válida para este id: aparta el roto como `instance.json.corrupt-<ms>` (no se borra) y restaura la
/// copia de forma atómica. Devuelve la instancia con `repaired = true`, o `None` si no hay copia útil.
fn repair_from_backup(dir: &Path, id: &str) -> Option<Instance> {
    let path = dir.join(INSTANCE_FILE);
    kp_types::atomic::with_path_lock(&path, || -> Option<Instance> {
        // Otro hilo pudo repararlo mientras esperábamos el candado.
        if let Ok(instance) = read_instance(dir, id) {
            return Some(instance);
        }
        let mut backup = read_backup(dir, id)?;
        let bytes = fs::read(backup_path(&path)).ok()?;
        if path.exists() {
            let aside = dir.join(format!("{INSTANCE_FILE}.corrupt-{}", now_ms()));
            fs::rename(&path, &aside).ok()?;
        }
        kp_types::atomic::atomic_write(&path, &bytes).ok()?;
        backup.repaired = true;
        Some(backup)
    })
}

/// Lee la instancia y, si `instance.json` está dañado, intenta repararlo con su copia de respaldo.
fn read_or_repair(dir: &Path, id: &str) -> KpResult<Instance> {
    match read_instance(dir, id) {
        Ok(instance) => Ok(instance),
        Err(e) => {
            if !dir.join(INSTANCE_FILE).exists() {
                return Err(e);
            }
            repair_from_backup(dir, id).ok_or(e)
        }
    }
}

/// Reserva una carpeta `<slug>`, `<slug>-2`, `<slug>-3`... de forma atómica con `create_dir`.
fn claim_dir(instances: &Path, slug: &str) -> KpResult<(String, PathBuf)> {
    for n in 1u32..10_000 {
        let id = if n == 1 { slug.to_string() } else { format!("{slug}-{n}") };
        let dir = instances.join(&id);
        match fs::create_dir(&dir) {
            Ok(()) => return Ok((id, dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(KpError::from_io("No se pudo crear la instancia", &e)),
        }
    }
    Err(invalid("No hay ningún identificador libre para la instancia"))
}

/// Borra `path` (carpeta de la papelera) en un hilo aparte, reintentando mientras esté en uso
/// (antivirus, JVM que aún cierra). Mejor esfuerzo: lo que no se pueda borrar queda para el próximo arranque.
fn spawn_purge(path: PathBuf) {
    let _ = std::thread::Builder::new().name("kindyr-trash".into()).spawn(move || {
        for _ in 0..30 {
            match fs::remove_dir_all(&path) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => std::thread::sleep(Duration::from_secs(1)),
            }
        }
    });
}

/// Lee `instance.json` de una carpeta de instancia y comprueba que el id coincide.
fn read_instance(dir: &Path, id: &str) -> KpResult<Instance> {
    let bytes = fs::read(dir.join(INSTANCE_FILE))
        .map_err(|e| invalid(format!("La instancia '{id}' no se puede leer: {e}")))?;
    let instance: Instance = serde_json::from_slice(&bytes)
        .map_err(|e| invalid(format!("instance.json de '{id}' es inválido: {e}")))?;
    if instance.id != id {
        return Err(invalid(format!("El id de '{id}' no coincide con su carpeta")));
    }
    Ok(instance)
}

impl InstanceStore {
    /// Las instancias se guardan en `<root>/instances/<id>/`. Al abrir el store se limpia en segundo
    /// plano la papelera de borrados anteriores (`<root>/.trash`), si la hay.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let store = Self { root: root.into() };
        store.purge_trash();
        store
    }

    fn trash_dir(&self) -> PathBuf {
        self.root.join(TRASH_DIR)
    }

    /// Borra en segundo plano lo que haya en la papelera (`<root>/.trash`). Lo que siga en uso se
    /// reintenta; si no se puede borrar, se queda para la siguiente vez.
    pub fn purge_trash(&self) {
        let Ok(rd) = fs::read_dir(self.trash_dir()) else {
            return;
        };
        for entry in rd.flatten() {
            spawn_purge(entry.path());
        }
    }

    /// Carpeta de datos del launcher (la que contiene `instances/`). Sirve p. ej. para medir el espacio libre.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn instances_dir(&self) -> PathBuf {
        self.root.join("instances")
    }

    /// Ruta de la carpeta de una instancia; rechaza ids que no sean un slug válido.
    fn instance_dir(&self, id: &str) -> KpResult<PathBuf> {
        if !is_valid_id(id) {
            return Err(invalid(format!("Id de instancia no válido: {id:?}")));
        }
        Ok(self.instances_dir().join(id))
    }

    /// Crea una instancia nueva. Si algo falla a mitad, borra la carpeta creada.
    pub fn create(
        &self,
        name: &str,
        mc_version: &str,
        loader: Loader,
        loader_version: Option<&str>,
        version_id: &str,
        memory_mb: u32,
    ) -> KpResult<Instance> {
        let name = validate_name(name)?;
        if !(MIN_MEMORY_MB..=MAX_MEMORY_MB).contains(&memory_mb) {
            return Err(invalid(format!(
                "La memoria debe estar entre {MIN_MEMORY_MB} y {MAX_MEMORY_MB} MB"
            )));
        }
        for (value, what) in [(mc_version, "versión de Minecraft"), (version_id, "id de versión")] {
            if !is_safe_component(value) {
                return Err(invalid(format!("{what} no válida: {value:?}")));
            }
        }
        if let Some(lv) = loader_version {
            if !is_safe_component(lv) {
                return Err(invalid(format!("versión del loader no válida: {lv:?}")));
            }
        }

        let instances = self.instances_dir();
        fs::create_dir_all(&instances)
            .map_err(|e| KpError::from_io("No se pudo crear la carpeta de instancias", &e))?;
        let (id, dir) = claim_dir(&instances, &slugify(&name))?;

        let instance = Instance {
            id,
            name,
            mc_version: mc_version.to_string(),
            loader,
            loader_version: loader_version.map(str::to_string),
            version_id: version_id.to_string(),
            created_at: now_ms(),
            memory_mb,
            ..Default::default()
        };
        match populate(&dir, &instance) {
            Ok(()) => Ok(instance),
            Err(e) => {
                let _ = fs::remove_dir_all(&dir);
                Err(e)
            }
        }
    }

    /// Lista las instancias, ordenadas por fecha de creación. Las de `instance.json` corrupto salen con
    /// `damaged = Some(motivo)`; las carpetas sin `instance.json` se omiten.
    pub fn list(&self) -> KpResult<Vec<Instance>> {
        let rd = match fs::read_dir(self.instances_dir()) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(KpError::from_io("No se pudo leer las instancias", &e)),
        };
        let mut out = Vec::new();
        for entry in rd.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else { continue };
            if !is_valid_id(&id) {
                continue;
            }
            match read_or_repair(&entry.path(), &id) {
                Ok(instance) => out.push(instance),
                // Archivo ausente: no es una instancia (carpeta ajena). Ilegible o corrupto y sin copia
                // de respaldo válida: se lista como dañada.
                Err(e) => {
                    if !entry.path().join(INSTANCE_FILE).exists() {
                        continue;
                    }
                    let mut stub = read_backup(&entry.path(), &id).unwrap_or_else(|| Instance {
                        id: id.clone(),
                        name: id.clone(),
                        created_at: fs::metadata(entry.path().join(INSTANCE_FILE))
                            .and_then(|m| m.created())
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0),
                        ..Default::default()
                    });
                    stub.damaged = Some(e.message.clone());
                    out.push(stub);
                }
            }
        }
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));
        Ok(out)
    }

    /// Lee una instancia. Si `instance.json` está corrupto se repara desde `instance.json.bak`; sin
    /// copia válida, o si no existe -> `InstanceInvalid`.
    pub fn get(&self, id: &str) -> KpResult<Instance> {
        let dir = self.instance_dir(id)?;
        read_or_repair(&dir, id)
    }

    /// Borra una instancia. La carpeta se aparta primero a la papelera (`<root>/.trash/<id>-<ts>`, un
    /// renombrado atómico dentro del mismo volumen), así que desaparece de la lista al instante; el
    /// borrado real se hace en segundo plano con reintentos. Si el renombrado falla (archivos en uso),
    /// no se toca nada y se devuelve un error claro.
    /// Una carpeta de juego externa (instancia adoptada) nunca se borra: solo se quitan los metadatos.
    pub fn delete(&self, id: &str) -> KpResult<()> {
        let dir = self.instance_dir(id)?;
        let meta = fs::symlink_metadata(&dir).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                invalid(format!("La instancia '{id}' no existe"))
            } else {
                KpError::from_io("No se pudo leer la instancia", &e)
            }
        })?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(invalid(format!("'{id}' no es una carpeta de instancia")));
        }
        // Si la carpeta externa estuviera dentro de la instancia, apartar la instancia la movería.
        let known = read_instance(&dir, id).ok().or_else(|| read_backup(&dir, id));
        if known.and_then(|i| i.external_game_dir).is_some_and(|ext| ext.starts_with(&dir)) {
            return Err(invalid("La carpeta de juego externa está dentro de la instancia: no se borra"));
        }
        let trash = self.trash_dir();
        fs::create_dir_all(&trash).map_err(|e| KpError::from_io("No se pudo crear la papelera de instancias", &e))?;
        let stamp = now_ms();
        let target = (0u32..)
            .map(|n| match n {
                0 => trash.join(format!("{id}-{stamp}")),
                n => trash.join(format!("{id}-{stamp}-{n}")),
            })
            .find(|p| !p.exists())
            .unwrap_or_else(|| trash.join(format!("{id}-{stamp}")));
        fs::rename(&dir, &target).map_err(|e| {
            KpError::new(ErrorCode::Io, "No se pudo eliminar: algún archivo está en uso. Cierra Minecraft e inténtalo de nuevo.")
                .with_detail(e.to_string())
        })?;
        spawn_purge(target);
        Ok(())
    }

    /// Carpeta de juego de la instancia: `external_game_dir` si la instancia lo define (adopción
    /// en sitio), si no `<root>/instances/<id>/minecraft`.
    /// Devuelve `InstanceInvalid` si el id no es válido.
    pub fn game_dir(&self, id: &str) -> KpResult<PathBuf> {
        let dir = self.instance_dir(id)?;
        let instance = match read_instance(&dir, id) {
            Ok(instance) => Some(instance),
            // Sin instance.json (instancia inexistente): carpeta por defecto, como siempre.
            Err(_) if !dir.join(INSTANCE_FILE).exists() => None,
            // Corrupto: se usa la copia de respaldo; si tampoco hay, se propaga el error en vez de
            // inventar la carpeta por defecto (los datos de una instancia externa no están ahí).
            Err(e) => Some(read_backup(&dir, id).ok_or(e)?),
        };
        if let Some(external) = instance.and_then(|i| i.external_game_dir).filter(|p| p.is_absolute()) {
            return Ok(external);
        }
        Ok(dir.join(GAME_DIR))
    }

    /// Crea la carpeta de una instancia adoptada: reserva un id libre derivado de `preferred`,
    /// escribe `instance.json` y luego ejecuta `finish` (copia/movimiento de datos). Si algo falla,
    /// borra solo la carpeta recién creada (nunca datos de origen: `finish` no borra el origen).
    pub(crate) fn adopt_with(
        &self,
        preferred: &str,
        build: impl FnOnce(&str) -> Instance,
        finish: impl FnOnce(&Path) -> KpResult<()>,
    ) -> KpResult<Instance> {
        let instances = self.instances_dir();
        fs::create_dir_all(&instances)
            .map_err(|e| KpError::from_io("No se pudo crear la carpeta de instancias", &e))?;
        let (id, dir) = claim_dir(&instances, preferred)?;
        let instance = build(&id);
        let result = serde_json::to_vec_pretty(&instance)
            .map_err(|e| invalid(format!("No se pudo serializar la instancia: {e}")))
            .and_then(|json| write_atomic(&dir.join(INSTANCE_FILE), &json))
            .and_then(|()| finish(&dir));
        match result {
            Ok(()) => Ok(instance),
            Err(e) => {
                let _ = fs::remove_dir_all(&dir);
                Err(e)
            }
        }
    }

    /// Estructura mínima de juego dentro de una carpeta de instancia nueva.
    pub(crate) fn create_game_skeleton(dir: &Path) -> KpResult<()> {
        let game = dir.join(GAME_DIR);
        for sub in GAME_SUBDIRS {
            fs::create_dir_all(game.join(sub))
                .map_err(|e| KpError::from_io("No se pudo crear la carpeta de juego", &e))?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- edición y duplicado

/// Copia recursiva de una carpeta. Omite enlaces simbólicos y, en la raíz, las carpetas de `skip_top`.
fn copy_dir_filtered(src: &Path, dst: &Path, skip_top: &[&str], top: bool) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if top && name.to_str().is_some_and(|n| skip_top.contains(&n)) {
            continue;
        }
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            continue;
        }
        let target = dst.join(&name);
        if ty.is_dir() {
            copy_dir_filtered(&entry.path(), &target, skip_top, false)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

impl InstanceStore {
    /// Carpeta de la instancia (`<root>/instances/<id>`), con el id validado.
    pub fn instance_path(&self, id: &str) -> KpResult<PathBuf> {
        self.instance_dir(id)
    }

    /// Lee la instancia, aplica `edit` y la guarda de forma atómica (actualiza `updated_at`).
    /// El id no se puede cambiar desde `edit`.
    pub fn update(&self, id: &str, edit: impl FnOnce(&mut Instance) -> KpResult<()>) -> KpResult<Instance> {
        let dir = self.instance_dir(id)?;
        let path = dir.join(INSTANCE_FILE);
        // Leer-modificar-escribir serializado por instancia (candado por ruta de instance.json).
        kp_types::atomic::with_path_lock(&path, || {
            let mut instance = read_instance(&dir, id)?;
            edit(&mut instance)?;
            instance.id = id.to_string();
            instance.damaged = None;
            instance.updated_at = Some(now_ms());
            let json = serde_json::to_vec_pretty(&instance)
                .map_err(|e| invalid(format!("No se pudo serializar la instancia: {e}")))?;
            write_atomic(&path, &json)?;
            Ok(instance)
        })
    }

    /// Duplica una instancia: copia su carpeta (sin `launcher-logs`) con un id nuevo y el nombre
    /// "<nombre> (copia)". Si la carpeta de juego es externa no se copia (la copia la comparte).
    pub fn duplicate(&self, id: &str) -> KpResult<Instance> {
        let src_dir = self.instance_dir(id)?;
        let source = read_instance(&src_dir, id)?;
        let instances = self.instances_dir();
        let mut base = format!("{}-copia", source.id);
        base.truncate(MAX_ID_LEN - 4);
        let (new_id, new_dir) = claim_dir(&instances, base.trim_end_matches('-'))?;
        let result = (|| -> KpResult<Instance> {
            copy_dir_filtered(&src_dir, &new_dir, &["launcher-logs"], true)
                .map_err(|e| KpError::from_io("No se pudo duplicar la instancia", &e))?;
            let mut name = format!("{} (copia)", source.name);
            while name.chars().count() > MAX_NAME_CHARS {
                name.remove(name.char_indices().nth_back(8).map(|(i, _)| i).unwrap_or(0));
            }
            let mut copy = source.clone();
            copy.id = new_id.clone();
            copy.name = name;
            copy.created_at = now_ms();
            copy.updated_at = Some(now_ms());
            copy.last_played_ms = None;
            copy.play_time_ms = None;
            // El icono de archivo apunta a la carpeta de la copia.
            if let Some(icon) = copy.icon.clone().filter(|i| !i.starts_with("fa:")) {
                let file = Path::new(&icon).file_name().map(|f| new_dir.join(f));
                copy.icon = file.filter(|f| f.exists()).map(|f| f.to_string_lossy().into_owned());
            }
            let json = serde_json::to_vec_pretty(&copy)
                .map_err(|e| invalid(format!("No se pudo serializar la instancia: {e}")))?;
            write_atomic(&new_dir.join(INSTANCE_FILE), &json)?;
            Ok(copy)
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&new_dir);
        }
        result
    }
}

/// Id válido para el store a partir de un id de origen: minúsculas, `[a-z0-9-]`, máx. 48.
pub(crate) fn derive_store_id(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(MAX_ID_LEN - 4); // margen para el sufijo `-N` de claim_dir
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "instancia".to_string()
    } else {
        out
    }
}

/// Crea las subcarpetas de juego y escribe `instance.json` (al final: su presencia indica
/// que la instancia está completa).
fn populate(dir: &Path, instance: &Instance) -> KpResult<()> {
    let game = dir.join(GAME_DIR);
    for sub in GAME_SUBDIRS {
        fs::create_dir_all(game.join(sub))
            .map_err(|e| KpError::from_io("No se pudo crear la carpeta de juego", &e))?;
    }
    let json = serde_json::to_vec_pretty(instance)
        .map_err(|e| invalid(format!("No se pudo serializar la instancia: {e}")))?;
    write_atomic(&dir.join(INSTANCE_FILE), &json)
}
