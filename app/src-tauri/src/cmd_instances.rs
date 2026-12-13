// Comandos de instancias y lanzamiento para la interfaz de Kindyr (adaptador app\ui-kindyr\adapter\instances.js).
// Devuelven datos con la forma que espera el renderer original; el envoltorio `{ok, ...}` lo pone el adaptador JS.
// Estado compartido: el mismo `AppState` de main.rs (su slot `running` serializa las operaciones largas).

use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kp_core::ext_instances::{default_memory_mb, IconChoice, LaunchPlan, LaunchRequest, LoaderVersionInfo};
use kp_core::kp_instance::{Instance, Loader};
use kp_core::kp_minecraft::OnlineAuth;
use kp_core::kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, Unit};
use kp_core::playlog::{self, PlaySession, SegmentTracker};
use kp_core::{Core, LoaderChoice};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::cmd_base::{blocking, format_bytes};
use crate::AppState;

/// Una partida de Minecraft lanzada desde este launcher (desde que se pide hasta que se cierra).
struct Session {
    /// Identificador único de la sesión (distinto aunque sea la misma instancia).
    id: u64,
    instance_id: String,
    /// Token para detenerla.
    cancel: CancelToken,
    /// PID de la JVM; `None` mientras aún arranca.
    pid: Option<u32>,
    /// Archivo de registro: 1 = `latest.log`, N = `latest-N.log`.
    log_slot: u32,
}

/// Partidas en curso (varias a la vez si el ajuste `allowMultipleGames` está activo).
static SESSIONS: Mutex<Vec<Session>> = Mutex::new(Vec::new());
static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);
/// El launcher se ocultó al arrancar un juego (`onGameLaunch` = hide): se muestra al cerrarse la última partida.
static HIDDEN_BY_GAME: AtomicBool = AtomicBool::new(false);

fn sessions() -> MutexGuard<'static, Vec<Session>> {
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner())
}

/// PIDs de las JVM de esta sesión del launcher (no son huérfanas).
fn session_pids() -> Vec<u32> {
    sessions().iter().filter_map(|s| s.pid).collect()
}

fn instance_has_session(instance_id: &str) -> bool {
    sessions().iter().any(|s| s.instance_id == instance_id)
}

/// Saca la sesión de la lista y devuelve cuántas quedan. Debe hacerse antes de avisar del cierre (`close`):
/// la interfaz consulta el estado al recibir el evento.
fn session_remove(session_id: u64) -> usize {
    let mut list = sessions();
    list.retain(|s| s.id != session_id);
    list.len()
}

/// ¿Se pidió cerrar esa sesión (su token está cancelado)? `false` si ya no está en la lista.
fn session_close_requested(session_id: u64) -> bool {
    sessions().iter().any(|s| s.id == session_id && s.cancel.is_cancelled())
}

fn session_set_pid(session_id: u64, pid: u32) {
    if let Some(s) = sessions().iter_mut().find(|s| s.id == session_id) {
        s.pid = Some(pid);
    }
}

/// Registra una sesión nueva de `instance_id` y devuelve `(id de sesión, archivo de registro libre)`: la primera de
/// la instancia escribe `latest.log` (la consola lo lee); las siguientes `latest-2.log`, `latest-3.log`… sin
/// truncar el de una sesión viva.
fn session_register(instance_id: &str, cancel: &CancelToken) -> (u64, u32) {
    let mut list = sessions();
    let id = SESSION_SEQ.fetch_add(1, Ordering::SeqCst);
    let slot = (1u32..).find(|n| !list.iter().any(|s| s.instance_id == instance_id && s.log_slot == *n)).unwrap_or(1);
    list.push(Session { id, instance_id: instance_id.to_string(), cancel: cancel.clone(), pid: None, log_slot: slot });
    (id, slot)
}

/// Guardia (RAII) de una sesión registrada: al soltarse (fin normal, error o pánico de la tarea) la saca de la lista
/// y, si era la última y el launcher se ocultó por el juego, lo vuelve a mostrar. Así una sesión no queda como
/// "en marcha" para siempre ni la ventana oculta.
struct SessionGuard {
    id: u64,
    app: Option<AppHandle>,
    done: AtomicBool,
}

impl SessionGuard {
    fn new(id: u64, app: Option<AppHandle>) -> Self {
        Self { id, app, done: AtomicBool::new(false) }
    }

    /// Cierra la sesión (idempotente) y devuelve cuántas quedan. Debe hacerse antes de avisar del cierre: la interfaz
    /// consulta el estado al recibir el evento.
    fn close(&self) -> usize {
        let remaining = session_remove(self.id);
        if self.done.swap(true, Ordering::SeqCst) {
            return remaining;
        }
        if remaining == 0 && HIDDEN_BY_GAME.swap(false, Ordering::SeqCst) {
            if let Some(ventana) = self.app.as_ref().and_then(|app| app.get_webview_window("main")) {
                let _ = ventana.show();
                let _ = ventana.unminimize();
                let _ = ventana.set_focus();
            }
        }
        remaining
    }
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        self.close();
    }
}

/// Ajuste `allowMultipleGames` (por defecto activado).
fn allow_multiple_games(core: &Core) -> bool {
    core.settings_get().ok().and_then(|s| s["allowMultipleGames"].as_bool()).unwrap_or(true)
}

fn log_file_name(slot: u32) -> String {
    if slot <= 1 {
        "latest.log".to_string()
    } else {
        format!("latest-{slot}.log")
    }
}
/// Instancias que se están preparando en segundo plano.
static PREPARING: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn preparing() -> MutexGuard<'static, Vec<String>> {
    PREPARING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Instancia marcada como "preparándose" (RAII): al soltarse, también por un pánico de la tarea, deja de estarlo.
struct PreparingGuard(String);

impl PreparingGuard {
    fn new(instance_id: &str) -> Self {
        preparing().push(instance_id.to_string());
        Self(instance_id.to_string())
    }
}

impl Drop for PreparingGuard {
    fn drop(&mut self) {
        preparing().retain(|i| i != &self.0);
    }
}

/// Las operaciones que reescriben la instancia (reparar, cambiar de versión, duplicar, borrar) no se hacen con el
/// juego abierto ni mientras se prepara: archivos bloqueados, `instance.json` que no corresponde a lo que corre,
/// copias de mundos en uso.
pub(crate) fn ensure_instance_idle(instance_id: &str) -> Result<(), KpError> {
    if instance_has_session(instance_id) {
        return Err(err(ErrorCode::InstanceInvalid, "La instancia se está ejecutando."));
    }
    if preparing().iter().any(|i| i == instance_id) {
        return Err(err(ErrorCode::InstanceInvalid, "La instancia se está preparando."));
    }
    Ok(())
}

fn err(code: ErrorCode, msg: &str) -> KpError {
    KpError::new(code, msg)
}

// ---------------------------------------------------------------- formato del renderer

/// Fecha ISO 8601 (UTC) desde milisegundos Unix.
fn iso(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3600, rem % 3600 / 60, rem % 60, ms % 1000)
}

fn loader_name(l: Loader) -> &'static str {
    match l {
        Loader::Vanilla => "vanilla",
        Loader::Fabric => "fabric",
        Loader::Quilt => "quilt",
        Loader::Forge => "forge",
        Loader::Neoforge => "neoforge",
    }
}

/// Instancia con los nombres de campo del launcher Electron.
fn view(i: &Instance) -> Value {
    let mut v = json!({
        "id": i.id,
        "name": i.name,
        "version": i.mc_version,
        "loader": loader_name(i.loader),
        "loaderVersion": i.loader_version.clone().unwrap_or_default(),
        "versionType": i.version_type.clone().unwrap_or_else(|| "release".into()),
        "type": i.kind.clone().unwrap_or_else(|| if i.loader == Loader::Vanilla { "vanilla".into() } else { "loader".into() }),
        "createdAt": iso(i.created_at),
        "updatedAt": iso(i.updated_at.unwrap_or(i.created_at)),
        "memoryMinMb": i.memory_min_mb,
        "memoryMaxMb": i.memory_mb,
        "javaHome": i.java_home.clone().unwrap_or_default(),
        "javaArgs": i.java_args.clone().unwrap_or_default(),
        "gpuPreference": i.gpu_preference.clone().unwrap_or_default(),
    });
    let obj = v.as_object_mut().expect("objeto");
    if let Some(icon) = &i.icon {
        match icon.strip_prefix("fa:") {
            Some(fa) => obj.insert("icon".into(), json!({ "fa": fa, "bg": i.icon_color.clone().unwrap_or_default() })),
            None => obj.insert("icon".into(), json!({ "file": icon })),
        };
    }
    for (key, value) in [
        ("source", &i.modpack_source),
        ("projectId", &i.modpack_project_id),
        ("slug", &i.modpack_slug),
        ("versionId", &i.modpack_version_id),
    ] {
        if let Some(value) = value {
            obj.insert(key.into(), json!(value));
        }
    }
    // EST-13: la UI avisa de un instance.json reparado desde su copia o dañado sin remedio.
    if i.repaired {
        obj.insert("repaired".into(), json!(true));
    }
    if let Some(reason) = &i.damaged {
        obj.insert("damaged".into(), json!(reason));
    }
    v
}

fn all_views(core: &Core) -> Result<Vec<Value>, KpError> {
    Ok(core.instances.list()?.iter().map(view).collect())
}

fn choice(loader: &str, loader_version: Option<String>) -> Result<LoaderChoice, KpError> {
    let lv = loader_version.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    if loader != "vanilla" && lv.is_none() {
        return Err(err(ErrorCode::InstanceInvalid, "Ese loader no es compatible con esa versión."));
    }
    Ok(match loader {
        "vanilla" => LoaderChoice::Vanilla,
        "fabric" => LoaderChoice::Fabric(lv),
        "quilt" => LoaderChoice::Quilt(lv),
        "forge" => LoaderChoice::Forge(lv),
        "neoforge" => LoaderChoice::NeoForge(lv),
        _ => return Err(err(ErrorCode::InstanceInvalid, "Loader inválido.")),
    })
}

fn parse_icon(icon: Option<Value>) -> IconChoice {
    let Some(Value::Object(map)) = icon else { return IconChoice::None };
    let text = |k: &str| map.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let (fa, bg, path) = (text("fa"), text("bg"), text("path"));
    if !fa.is_empty() || !bg.is_empty() {
        IconChoice::Preset { fa, bg }
    } else if !path.is_empty() {
        IconChoice::File(PathBuf::from(path))
    } else {
        IconChoice::None
    }
}

// ---------------------------------------------------------------- receptor de eventos -> launcher-status

/// Tope del registro de una sesión (`launcher-logs/latest*.log`): pasado este tamaño se deja de escribir.
const LOG_MAX_BYTES: u64 = 20 * 1024 * 1024;
/// Retraso del vaciado del búfer del registro: la consola de la interfaz lee el archivo y no debe quedarse sin las
/// últimas líneas de una ráfaga.
const LOG_FLUSH_DELAY: Duration = Duration::from_millis(250);

/// Registro de la sesión con búfer y tope de tamaño. Al llegar al tope escribe un aviso y no escribe más.
struct CappedLog<W: Write> {
    out: BufWriter<W>,
    written: u64,
    cap: u64,
    capped: bool,
}

impl<W: Write> CappedLog<W> {
    fn new(inner: W, cap: u64) -> Self {
        Self { out: BufWriter::with_capacity(32 * 1024, inner), written: 0, cap, capped: false }
    }

    fn write_line(&mut self, line: &str) {
        if self.capped {
            return;
        }
        let len = line.len() as u64 + 1;
        if self.written + len > self.cap {
            self.capped = true;
            let _ = writeln!(self.out, "[launcher] Registro truncado: se alcanzó el límite de {}. No se escribirán más líneas en este archivo.", format_bytes(self.cap));
            return;
        }
        let _ = writeln!(self.out, "{line}");
        self.written += len;
    }

    fn flush(&mut self) {
        let _ = self.out.flush();
    }
}

type SessionLog = Arc<Mutex<Option<CappedLog<File>>>>;

/// Traduce los eventos del núcleo al evento `launcher-status` del renderer
/// (`{type, message, instanceId}`) y, al lanzar, escribe `launcher-logs/latest.log`.
struct LauncherSink {
    app: AppHandle,
    instance_id: String,
    /// Sesión de juego a la que pertenecen los eventos (`None` en preparar, crear, etc.).
    session_id: Option<u64>,
    log: SessionLog,
    /// Hay un vaciado diferido del registro programado.
    flush_pending: Arc<AtomicBool>,
    last_progress: Mutex<Instant>,
    got_output: AtomicBool,
    /// Historial local de partidas: cuándo arrancó el juego y en qué mundos y servidores se está.
    play: Mutex<Option<(u64, SegmentTracker)>>,
    /// Minecraft llegó a estar en marcha: ha escrito su línea de arranque (`MARKER_GAME_STARTED`).
    game_started: AtomicBool,
    closed: AtomicBool,
}

/// Línea que Minecraft escribe al iniciar la sesión del jugador (antes de cargar el juego). Si no aparece,
/// una salida no-cero es un fallo de arranque y no un cierre de la partida.
const MARKER_GAME_STARTED: &str = "Setting user:";

impl LauncherSink {
    fn new(app: AppHandle, instance_id: &str, log: Option<File>) -> Self {
        Self {
            app,
            instance_id: instance_id.to_string(),
            session_id: None,
            log: Arc::new(Mutex::new(log.map(|f| CappedLog::new(f, LOG_MAX_BYTES)))),
            flush_pending: Arc::new(AtomicBool::new(false)),
            last_progress: Mutex::new(Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now)),
            got_output: AtomicBool::new(false),
            play: Mutex::new(None),
            game_started: AtomicBool::new(false),
            closed: AtomicBool::new(false),
        }
    }

    fn track_play(&self, line: &str) {
        let now = now_ms();
        let mut play = self.play.lock().unwrap_or_else(|e| e.into_inner());
        if play.is_none() && line.contains(MARKER_GAME_STARTED) {
            *play = Some((now, SegmentTracker::default()));
        }
        if let Some((_, tracker)) = play.as_mut() {
            tracker.line(line, now);
        }
    }

    fn with_session(mut self, session_id: u64) -> Self {
        self.session_id = Some(session_id);
        self
    }

    fn send(&self, mut payload: Value) {
        if let (Some(id), Some(obj)) = (self.session_id, payload.as_object_mut()) {
            obj.insert("sessionId".into(), json!(id));
        }
        let _ = self.app.emit("launcher-status", payload);
    }

    fn status(&self, kind: &str, message: impl Into<String>) {
        let message = message.into();
        self.send(json!({ "type": kind, "message": message, "instanceId": self.instance_id }));
    }

    fn write_log(&self, line: &str) {
        {
            let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
            let Some(log) = log.as_mut() else { return };
            log.write_line(line);
        }
        // El vaciado va diferido (como mucho uno cada `LOG_FLUSH_DELAY`): evita una escritura por línea sin que la
        // consola se quede sin las últimas líneas de una ráfaga.
        if !self.flush_pending.swap(true, Ordering::SeqCst) {
            let (log, pending) = (self.log.clone(), self.flush_pending.clone());
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(LOG_FLUSH_DELAY).await;
                pending.store(false, Ordering::SeqCst);
                if let Some(log) = log.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                    log.flush();
                }
            });
        }
    }

    /// Vacía el búfer del registro (al terminar la sesión).
    fn flush_log(&self) {
        if let Some(log) = self.log.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            log.flush();
        }
    }
}

impl EventSink for LauncherSink {
    fn emit(&self, event: Event) {
        match event {
            Event::StageStarted { stage } if stage == "launch" => {
                self.write_log("[launcher] Iniciando Minecraft");
                self.status("progress", "Iniciando Minecraft…");
            }
            Event::StageStarted { stage } => self.status("progress", format!("Preparando {stage}…")),
            Event::StageFinished { .. } => {}
            Event::Progress { stage, done, total, unit } => {
                let mut last = self.last_progress.lock().unwrap_or_else(|e| e.into_inner());
                if done < total && last.elapsed() < Duration::from_millis(250) {
                    return;
                }
                *last = Instant::now();
                let (message, unit_name) = match unit {
                    Unit::Bytes => (format!("Descargando {stage} {}/{} MB", done >> 20, total >> 20), "bytes"),
                    Unit::Files => (format!("Descargando {stage} {done}/{total}"), "files"),
                    Unit::Steps => (format!("{stage} {done}/{total}"), "steps"),
                };
                // `progress` estructurado: la UI calcula barra y porcentaje sin leer el texto.
                self.send(json!({
                    "type": "progress",
                    "message": message,
                    "instanceId": self.instance_id,
                    "progress": { "stage": stage, "done": done, "total": total, "unit": unit_name },
                }));
            }
            Event::Log { message, .. } => {
                self.write_log(&format!("[launcher] {message}"));
                self.status("debug", message);
            }
            Event::GameOutput { line } => {
                self.write_log(&line);
                self.track_play(&line);
                if line.contains(MARKER_GAME_STARTED) {
                    self.game_started.store(true, Ordering::SeqCst);
                }
                if !self.got_output.swap(true, Ordering::SeqCst) {
                    self.status("data", "Minecraft está arrancando.");
                    self.status("running", "Minecraft en ejecución.");
                }
            }
            Event::GameExited { code } => {
                self.closed.store(true, Ordering::SeqCst);
                // Si el cierre lo pidió el usuario (Cerrar Minecraft / cerrar el launcher), el código de salida es el
                // de la terminación forzada (1) y solo confunde: se dice "Minecraft cerrado".
                let requested = self.session_id.is_some_and(session_close_requested);
                let message = match code {
                    _ if requested => "Minecraft cerrado.".to_string(),
                    Some(c) => format!("Minecraft se cerró (código {c})."),
                    None => "Minecraft se cerró.".to_string(),
                };
                self.write_log(&format!("[launcher] {message}"));
                self.flush_log();
                // La sesión sale de la lista antes del aviso, para que `k_launcher_status` ya no la cuente.
                if let Some(id) = self.session_id {
                    session_remove(id);
                }
                self.status("close", message);
            }
        }
    }
}

// ---------------------------------------------------------------- lectura de listas

#[tauri::command]
pub(crate) async fn k_instances_list(state: State<'_, AppState>) -> Result<Vec<Value>, KpError> {
    let core = state.core.clone();
    blocking(move || all_views(&core)).await
}

/// Tope de versiones devueltas por `k_versions_list`. El manifiesto de Mojang ronda las 900 entradas (unos 150 KB en
/// JSON): se devuelven todas las que casan; con 120, y con snapshots, las releases antiguas quedaban fuera.
const MAX_VERSIONS: usize = 2000;

/// Versiones de Minecraft creables. Con un loader distinto de vanilla solo salen las versiones que ese
/// loader soporta, con su versión de loader más reciente (como `listCreatableInstances` de Kindyr).
#[tauri::command]
pub(crate) async fn k_versions_list(state: State<'_, AppState>, loader: String, include_snapshots: bool, query: String) -> Result<Vec<Value>, KpError> {
    let query: String = query.trim().to_lowercase().chars().take(80).collect();
    let loader: String = loader.trim().chars().take(32).collect();
    let loader = if loader.is_empty() { "vanilla".to_string() } else { loader };
    let list = state.core.list_versions().await?;
    // `None` = vanilla (sin filtro); `Some(mapa)` = versión de Minecraft -> versión de loader.
    let support = state.core.supported_minecraft_versions(&loader).await?;
    Ok(list
        .into_iter()
        .filter(|v| v.kind == "release" || (include_snapshots && v.kind == "snapshot"))
        .filter(|v| query.is_empty() || v.id.to_lowercase().contains(&query))
        .filter_map(|v| {
            let loader_version = match &support {
                None => String::new(),
                Some(map) => map.get(&v.id).filter(|lv| !lv.is_empty())?.clone(),
            };
            Some(json!({ "id": v.id, "type": v.kind, "releaseTime": v.release_time, "loader": loader, "loaderVersion": loader_version, "compatible": true }))
        })
        .take(MAX_VERSIONS)
        .collect())
}

#[tauri::command]
pub(crate) async fn k_loader_versions(state: State<'_, AppState>, loader: String, minecraft_version: String) -> Result<Vec<LoaderVersionInfo>, KpError> {
    state.core.loader_versions_for(&loader, &minecraft_version).await
}

#[tauri::command]
pub(crate) fn k_data_root(state: State<'_, AppState>) -> String {
    state.core.root.to_string_lossy().into_owned()
}

// ---------------------------------------------------------------- crear, editar, borrar

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreatePayload {
    version: String,
    #[serde(default)]
    version_type: Option<String>,
    #[serde(default)]
    loader: Option<String>,
    #[serde(default)]
    loader_version: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    icon: Option<Value>,
    /// Fabric API / QSL en esta creación. Ausente: se usa el ajuste global `autoInstallBaseDeps`.
    #[serde(default)]
    install_base_deps: Option<bool>,
}

#[tauri::command]
pub(crate) async fn k_instance_create(app: AppHandle, state: State<'_, AppState>, payload: CreatePayload) -> Result<Value, KpError> {
    let version = payload.version.trim().to_string();
    if version.is_empty() {
        return Err(err(ErrorCode::InstanceInvalid, "Elige una versión."));
    }
    let loader = payload.loader.clone().unwrap_or_default().trim().to_string();
    let loader = if loader.is_empty() { "vanilla".to_string() } else { loader };
    let loader_choice = choice(&loader, payload.loader_version.clone())?;
    let default_name = if loader == "vanilla" {
        format!("Minecraft {version}")
    } else {
        let mut c = loader.chars();
        format!("{}{} {version}", c.next().map(|f| f.to_ascii_uppercase()).unwrap_or('M'), c.as_str())
    };
    let name: String = payload.name.clone().unwrap_or_default().chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(48).collect();
    let name = if name.is_empty() { default_name } else { name };
    let version_type = payload.version_type.clone().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "release".into());
    // El icono se valida ANTES de descargar e instalar nada: un icono malo no debe costar la creación entera.
    let icon = {
        let icon = parse_icon(payload.icon.clone());
        blocking(move || validate_icon(&icon).map(|()| icon)).await?
    };

    let op = state.begin()?;
    let sink = LauncherSink::new(app, "", None);
    let created = state
        .core
        .create_instance_report_opts(&name, &version, loader_choice, default_memory_mb(), payload.install_base_deps, &sink, &op)
        .await;
    drop(op);
    // `warnings`: dependencias base (Fabric API / QSL) que no se pudieron instalar; la instancia se crea igual.
    let (instance, mut warnings) = created?;
    let kind = if loader == "vanilla" { "vanilla" } else { "loader" };
    let core = state.core.clone();
    // Escrituras de `instance.json`, copia del icono y listado: fuera del ejecutor async.
    blocking(move || {
        let updated = core.instances.update(&instance.id, |i| {
            i.version_type = Some(version_type);
            i.kind = Some(kind.into());
            Ok(())
        })?;
        let updated = if matches!(icon, IconChoice::None) {
            updated
        } else {
            match core.instance_set_icon(&updated.id, icon) {
                Ok(i) => i,
                // Ya validado antes; si aun así falla (el archivo desapareció), la instancia se conserva con un aviso.
                Err(e) => {
                    warnings.push(format!("No se pudo aplicar el icono: {}", e.message));
                    updated
                }
            }
        };
        Ok(json!({ "instance": view(&updated), "instances": all_views(&core)?, "warnings": warnings }))
    })
    .await
}

/// Extensiones y tamaño máximo del icono de archivo (mismas reglas que `instance_set_icon` del núcleo).
const ICON_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
const ICON_MAX_BYTES: u64 = 5 * 1024 * 1024;

/// Comprueba el icono elegido sin tocar la instancia (bloqueante: lee los metadatos del archivo). Replica la
/// validación que hace `instance_set_icon` del núcleo para poder hacerla antes de crear la instancia.
fn validate_icon(icon: &IconChoice) -> Result<(), KpError> {
    let invalid = |msg: &str| err(ErrorCode::InstanceInvalid, msg);
    match icon {
        IconChoice::None => Ok(()),
        IconChoice::Preset { fa, bg } => {
            if fa.is_empty() || !fa.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return Err(invalid("Ícono inválido."));
            }
            let hex = bg.strip_prefix('#').unwrap_or("");
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(invalid("Color de ícono inválido."));
            }
            Ok(())
        }
        IconChoice::File(path) => {
            let path = crate::cmd_base::local_abs_path(&path.to_string_lossy()).map_err(|_| invalid("El ícono debe estar en un disco local."))?;
            let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
            if !ICON_EXTS.contains(&ext.as_str()) {
                return Err(invalid("El ícono debe ser PNG, JPG, WebP o GIF."));
            }
            let meta = std::fs::metadata(&path).map_err(|e| KpError::from_io("No se pudo leer el ícono", &e))?;
            if !meta.is_file() {
                return Err(invalid("No es un archivo válido."));
            }
            if meta.len() > ICON_MAX_BYTES {
                return Err(invalid("El ícono supera los 5 MiB."));
            }
            Ok(())
        }
    }
}

#[tauri::command]
pub(crate) async fn k_instance_rename(state: State<'_, AppState>, id: String, name: String) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || Ok(json!({ "instance": view(&core.instance_rename(&id, &name)?) }))).await
}

#[tauri::command]
pub(crate) async fn k_instance_duplicate(state: State<'_, AppState>, id: String) -> Result<Value, KpError> {
    // Con el juego abierto Minecraft escribe en `saves/`: la copia saldría con mundos incoherentes.
    ensure_instance_idle(&id)?;
    let core = state.core.clone();
    let copy = tauri::async_runtime::spawn_blocking(move || core.instances.duplicate(&id))
        .await
        .map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))??;
    Ok(json!({ "instance": view(&copy), "instances": all_views(&state.core)? }))
}

/// Borra la instancia (mundos incluidos): `remove_dir_all` puede tardar segundos; va en un hilo bloqueante.
#[tauri::command]
pub(crate) async fn k_instance_remove(state: State<'_, AppState>, id: String) -> Result<Value, KpError> {
    ensure_instance_idle(&id)?;
    let core = state.core.clone();
    blocking(move || {
        core.instances.delete(&id)?;
        Ok(json!({ "instances": all_views(&core)? }))
    })
    .await
}

#[tauri::command]
pub(crate) async fn k_instance_set_icon(state: State<'_, AppState>, id: String, icon: Option<Value>) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || Ok(json!({ "instance": view(&core.instance_set_icon(&id, parse_icon(icon))?) }))).await
}

/// Tope del icono que se sirve por bytes a la interfaz. Debe ser igual al que admite el núcleo al subirlo (5 MiB,
/// `MAX_ICON_BYTES`): con un tope menor, una foto válida de 2 a 5 MiB se guardaba pero la interfaz la daba por
/// "sin imagen" y no se veía (ni en la vista previa ni en la tarjeta).
const ICON_SERVE_MAX_BYTES: u64 = 5 * 1024 * 1024;

/// Archivo de icono de una instancia a partir del valor guardado en `instance.json` (`icon`). Solo se usa el nombre
/// final: debe ser `icon.<ext>` de imagen y se busca siempre en la carpeta de la instancia, nunca en otra ruta.
/// `None` si no hay icono, es un preset (`fa:...`) o el nombre no encaja.
fn instance_icon_file(dir: &Path, stored: Option<&str>) -> Option<PathBuf> {
    let stored = stored?;
    if stored.starts_with("fa:") {
        return None;
    }
    let name = stored.rsplit(['/', '\\']).next()?;
    let lower = name.to_ascii_lowercase();
    let ext = lower.strip_prefix("icon.")?;
    ICON_EXTS.contains(&ext).then(|| dir.join(name))
}

/// ¿Empieza como PNG, JPEG, GIF o WebP?
fn looks_like_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
}

/// Lee un archivo de icono: regular (no enlace), de hasta `ICON_SERVE_MAX_BYTES` y con cabecera de imagen.
/// Vacío si no cumple algo (la interfaz entonces enseña la letra).
fn read_icon_file(path: &Path) -> Vec<u8> {
    let regular = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file());
    if !regular {
        return Vec::new();
    }
    let Ok(file) = File::open(path) else { return Vec::new() };
    let mut bytes = Vec::new();
    if file.take(ICON_SERVE_MAX_BYTES + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > ICON_SERVE_MAX_BYTES || !looks_like_image(&bytes) {
        return Vec::new();
    }
    bytes
}

/// Icono de archivo de la instancia como bytes crudos (`ArrayBuffer` en la interfaz): WebView2 no deja cargar `file:///`
/// desde `tauri.localhost`. Solo sirve el archivo de icono registrado en la instancia (id validado por el núcleo).
/// Cuerpo vacío si la instancia no tiene icono de archivo o no es una imagen válida de hasta 5 MiB.
#[tauri::command]
pub(crate) async fn k_instance_icon_bytes(state: State<'_, AppState>, instance_id: String) -> Result<tauri::ipc::Response, KpError> {
    let core = state.core.clone();
    let bytes = blocking(move || {
        let instance = core.instances.get(&instance_id)?;
        let dir = core.instances.instance_path(&instance_id)?;
        Ok(instance_icon_file(&dir, instance.icon.as_deref()).map(|p| read_icon_file(&p)).unwrap_or_default())
    })
    .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// ¿Ruta válida para previsualizar un icono recién elegido? Absoluta, en disco local y con extensión de imagen.
fn picked_icon_path_ok(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if !path.is_absolute() || text.starts_with("\\\\") || text.starts_with("//") {
        return false;
    }
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    ICON_EXTS.contains(&ext.as_str())
}

/// Vista previa del icono que el usuario acaba de elegir con el diálogo (todavía no está en la instancia): mismos
/// límites que `k_instance_icon_bytes` (imagen real, archivo regular, 5 MiB). Vacío si no cumple.
#[tauri::command]
pub(crate) async fn k_icon_preview_bytes(path: String) -> Result<tauri::ipc::Response, KpError> {
    let bytes = blocking(move || {
        let path = PathBuf::from(path);
        Ok(if picked_icon_path_ok(&path) { read_icon_file(&path) } else { Vec::new() })
    })
    .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub(crate) async fn k_instance_set_channel(state: State<'_, AppState>, id: String, version_type: String) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || Ok(json!({ "instance": view(&core.instance_set_channel(&id, version_type.trim())?) }))).await
}

/// Valida la ruta de Java (`java -version`, con plazo): va en un hilo bloqueante.
#[tauri::command]
pub(crate) async fn k_instance_set_launch_opts(
    state: State<'_, AppState>,
    id: String,
    memory_min_mb: Option<u32>,
    memory_max_mb: Option<u32>,
    java_home: Option<String>,
    java_args: Option<String>,
    gpu_preference: Option<String>,
) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || {
        let mut i = core.instance_set_launch_opts(&id, memory_min_mb, memory_max_mb, java_home.as_deref().unwrap_or(""), java_args.as_deref().unwrap_or(""))?;
        // Ausente = no se toca; "" = volver a la de Ajustes.
        if let Some(gpu) = gpu_preference {
            i = core.instance_set_gpu(&id, &gpu)?;
        }
        Ok(json!({ "instance": view(&i) }))
    })
    .await
}

#[tauri::command]
pub(crate) async fn k_instance_change_version(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    version: String,
    loader: Option<String>,
    loader_version: Option<String>,
) -> Result<Value, KpError> {
    let version = version.trim().to_string();
    if version.is_empty() {
        return Err(err(ErrorCode::InstanceInvalid, "Elige una versión."));
    }
    let loader = loader.unwrap_or_default().trim().to_string();
    let loader = if loader.is_empty() { "vanilla".to_string() } else { loader };
    let loader_choice = choice(&loader, loader_version)?;
    let op = state.begin()?;
    // Con la operación tomada (así no hay carrera con un lanzamiento): no se cambia la versión con el juego abierto.
    ensure_instance_idle(&id)?;
    let sink = LauncherSink::new(app, &id, None);
    let result = state.core.instance_change_version(&id, &version, loader_choice, &sink, &op).await;
    drop(op);
    Ok(json!({ "instance": view(&result?) }))
}

/// Repara la instancia con una verificación completa por hash (JSON de versión, client.jar, librerías,
/// assets y natives); lo que no coincide se descarga de nuevo. Mundos y contenido no se tocan.
#[tauri::command]
pub(crate) async fn k_instance_repair(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Value, KpError> {
    state.core.instances.get(&id)?;
    let op = state.begin()?;
    // Con la operación tomada: no se repara (se borran natives y se vuelven a bajar jars) con el juego abierto.
    ensure_instance_idle(&id)?;
    let sink = LauncherSink::new(app, &id, None);
    let result = state.core.instance_repair(&id, &sink, &op).await;
    drop(op);
    Ok(json!({ "instance": view(&result?) }))
}

/// Revisa los mods ya instalados: `{ loaderUpdated?, problems: [..] }`. Si alguno pide un Fabric/Quilt Loader más nuevo
/// se sube el loader (solo con la instancia parada); `problems` es lo que seguirá impidiendo arrancar.
#[tauri::command]
pub(crate) async fn k_instance_fix_mods(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<kp_core::ModsCheck, KpError> {
    state.core.instances.get(&id)?;
    let op = state.begin()?;
    let allow_loader_change = ensure_instance_idle(&id).is_ok();
    let sink = LauncherSink::new(app, &id, None);
    state.core.instance_fix_mods(&id, allow_loader_change, &sink, &op).await
}

// ---------------------------------------------------------------- detalles

/// Detalle de la instancia: `instance`, `counts`, `mods`, `content`, `worlds` y `logs`
/// (misma forma que `get-instance-details` de Kindyr, sin el `ok`, que añade el adaptador).
#[tauri::command]
pub(crate) async fn k_instance_details(state: State<'_, AppState>, instance_id: String) -> Result<Value, KpError> {
    let instance = state.core.instances.get(&instance_id)?;
    let core = state.core.clone();
    let id = instance_id.clone();
    let mut details = tauri::async_runtime::spawn_blocking(move || core.instance_details(&id))
        .await
        .map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))??;
    if let Some(obj) = details.as_object_mut() {
        obj.insert("instance".into(), view(&instance));
    }
    Ok(details)
}

// ---------------------------------------------------------------- procesos huérfanos

/// JVM de sesiones anteriores que siguen vivas (bloqueante: consulta al SO). Las partidas de esta sesión
/// del launcher están registradas con su pid y no cuentan como huérfanas.
async fn orphan_list_blocking(core: Arc<Core>) -> Result<Vec<kp_core::ext_instances::OrphanStatus>, KpError> {
    // Los pids de esta sesión se leen dentro del hilo, justo después de leer el registro (sin carrera con un lanzamiento).
    tauri::async_runtime::spawn_blocking(move || core.orphan_list(&session_pids()))
        .await
        .map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))
}

/// JVM de sesiones anteriores que siguen vivas: `{ orphan: null | { instanceId, pid, validated, reason }, orphans: [..] }`
/// (`orphan` es el primero, por compatibilidad).
#[tauri::command]
pub(crate) async fn k_orphan_status(state: State<'_, AppState>) -> Result<Value, KpError> {
    let list = orphan_list_blocking(state.core.clone()).await?;
    Ok(json!({ "orphan": list.first(), "orphans": list }))
}

/// Mata las JVM huérfanas (todas, o solo las de `instanceId`) solo si el SO confirma que son las que se lanzaron
/// (pid + carpeta de juego + hora de inicio). Las partidas de esta sesión se cierran con `k_launcher_kill`.
#[tauri::command]
pub(crate) async fn k_orphan_kill(state: State<'_, AppState>, instance_id: Option<String>) -> Result<Value, KpError> {
    let core = state.core.clone();
    let killed = tauri::async_runtime::spawn_blocking(move || core.orphan_kill_filtered(instance_id.as_deref(), &session_pids()))
        .await
        .map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))??;
    Ok(json!({ "killed": killed }))
}

#[tauri::command]
pub(crate) async fn k_instance_unlink_modpack(state: State<'_, AppState>, id: String) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || Ok(json!({ "instance": view(&core.instance_unlink_modpack(&id)?) }))).await
}

// ---------------------------------------------------------------- preparar

/// Prepara en segundo plano (Minecraft + Java). El avance llega por `launcher-status`.
#[tauri::command]
pub(crate) async fn k_instance_prepare(app: AppHandle, state: State<'_, AppState>, instance_id: String) -> Result<Value, KpError> {
    let instance = {
        let core = state.core.clone();
        let id = instance_id.clone();
        blocking(move || core.instances.get(&id)).await?
    };
    if preparing().contains(&instance_id) {
        return Err(err(ErrorCode::Unknown, "Ya se está preparando esta instancia."));
    }
    if !sessions().is_empty() {
        return Err(err(ErrorCode::Unknown, "Minecraft se está iniciando, espera a que termine."));
    }
    // Las guardias viajan a la tarea: la operación global y la marca de "preparando" se sueltan solas al terminar,
    // también si el núcleo entra en pánico.
    let op = state.begin()?;
    let marca = PreparingGuard::new(&instance_id);
    let core = state.core.clone();
    tauri::async_runtime::spawn(async move {
        let sink = LauncherSink::new(app.clone(), &instance_id, None);
        sink.status("progress", format!("Preparando {}…", instance.name));
        let outcome = async {
            let resolved = core.prepare(&instance_id, &sink, &op).await?;
            sink.status("progress", format!("Descargando Java {}…", resolved.java_major.unwrap_or(8)));
            core.ensure_java(&resolved, &sink, &op).await?;
            Ok::<(), KpError>(())
        }
        .await;
        drop(marca);
        drop(op);
        match outcome {
            Ok(()) => sink.status("progress", format!("Instancia lista: {}", instance.name)),
            Err(e) => sink.status("error", format!("No se pudo preparar {}: {}", instance.name, e.message)),
        }
    });
    Ok(json!({ "preparing": true }))
}

#[tauri::command]
pub(crate) fn k_prepare_status() -> Vec<String> {
    preparing().clone()
}

// ---------------------------------------------------------------- lanzar

/// Barrera de los términos de uso: sin la versión vigente aceptada (`termsAcceptedVersion` en ajustes, ver
/// `kp_core::CURRENT_TERMS_VERSION`) no se arranca el juego, aunque la interfaz (modal u onboarding)
/// se haya saltado. Error: código `UNKNOWN` con `detail` `TERMS_NOT_ACCEPTED`. Si no se pueden leer los ajustes
/// también se rechaza. Solo guarda el lanzamiento: login, tema, idioma y ajustes siguen libres para el onboarding.
fn exigir_terminos(core: &Core) -> Result<(), KpError> {
    core.ensure_terms_accepted()
}

/// Huérfano que impide lanzar `instance_id`: el de la misma instancia (siempre) o, con `allowMultipleGames`
/// desactivado, el primero de cualquier otra.
fn orphan_blocking_launch<'a>(orphans: &'a [kp_core::ext_instances::OrphanStatus], instance_id: &str, allow_multiple: bool) -> Option<&'a kp_core::ext_instances::OrphanStatus> {
    orphans.iter().find(|o| o.instance_id == instance_id).or_else(|| if allow_multiple { None } else { orphans.first() })
}

/// Lanza en segundo plano y devuelve enseguida; el estado llega por `launcher-status`
/// (`starting`, `progress`, `data`, `running`, `close`, `error`). Con cuenta activa va en línea.
/// RAM (`minRam`/`maxRam`), Java (`javaHome`) y argumentos (`customArgs`) de la petición se validan con las
/// reglas de Kindyr (RAM 512M-32G, Java reconocido, lista de argumentos permitidos) antes de arrancar;
/// si no son válidos se devuelve el error enseguida. Vacío = los valores de la instancia.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn k_launcher_launch(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    username: Option<String>,
    min_ram: Option<String>,
    max_ram: Option<String>,
    java_home: Option<String>,
    custom_args: Option<String>,
) -> Result<Value, KpError> {
    let request = LaunchRequest {
        min_ram: min_ram.unwrap_or_default(),
        max_ram: max_ram.unwrap_or_default(),
        java_home: java_home.unwrap_or_default(),
        custom_args: custom_args.unwrap_or_default(),
    };
    // Lectura de instance.json y planificación (detección de Java con `java -version`): fuera del hilo de la ventana.
    let (instance, plan) = {
        let core = state.core.clone();
        let id = instance_id.clone();
        blocking(move || {
            // Primero la barrera de los términos: sin aceptar no se planifica ni se prepara nada.
            exigir_terminos(&core)?;
            let instance = core.instances.get(&id)?;
            let plan = core.plan_launch(&id, &request)?;
            Ok((instance, plan))
        })
        .await?
    };
    // `allowMultipleGames` permite varias instancias distintas a la vez, no la misma dos veces: dos JVM sobre la misma
    // carpeta se pisarían `options.txt`, `servers.dat` y los registros. (Se repite más abajo con la operación tomada.)
    if instance_has_session(&instance_id) {
        return Err(err(ErrorCode::InstanceInvalid, "Esa instancia ya está abierta. Ciérrala antes de volver a jugar (puedes abrir otras instancias a la vez)."));
    }
    // STB-24: una JVM de una sesión anterior sigue sobre esta carpeta.
    // - Si es de ESTA instancia se rechaza siempre, igual que una sesión propia: dos JVM sobre la misma carpeta se
    //   pisarían `options.txt`, `servers.dat` y los registros (la interfaz ofrece "Cerrar Minecraft" para el huérfano).
    // - Si es de otra y `allowMultipleGames` está desactivado, tampoco se lanza hasta que se cierre.
    // - Con `allowMultipleGames` activado y huérfanos de otras instancias no se bloquea: se avisa con una nota en la
    //   barra de estado.
    let allow_multiple = allow_multiple_games(&state.core);
    let orphans = orphan_list_blocking(state.core.clone()).await?;
    if let Some(blocking_orphan) = orphan_blocking_launch(&orphans, &instance_id, allow_multiple) {
        let name = state.core.instances.get(&blocking_orphan.instance_id).map(|i| i.name).unwrap_or(blocking_orphan.instance_id.clone());
        let message = if blocking_orphan.instance_id == instance_id {
            format!("Sigue abierto Minecraft de «{name}» de una sesión anterior del launcher (PID {}). Ciérralo con «Cerrar Minecraft» antes de volver a jugar.", blocking_orphan.pid)
        } else {
            format!("Sigue abierto Minecraft de «{name}» de una sesión anterior (PID {}). Ciérralo antes de volver a jugar.", blocking_orphan.pid)
        };
        return Err(err(ErrorCode::InstanceInvalid, &message));
    }
    let game_dir = {
        let core = state.core.clone();
        let id = instance_id.clone();
        blocking(move || Ok(core.instances.game_dir(&id).ok())).await?
    };
    // Con el juego en marcha la operación global se libera (para poder instalar mods o crear instancias),
    // así que aquí se evita lanzar un segundo Minecraft encima del primero si el ajuste está desactivado.
    if !allow_multiple && !sessions().is_empty() {
        return Err(err(ErrorCode::Unknown, "Ya hay un Minecraft abierto desde este launcher. Ciérralo antes de abrir otro."));
    }
    // Mientras otra JVM arranca, la operación global sigue serializando los lanzamientos.
    let op = match state.begin() {
        Ok(op) => op,
        Err(e) => {
            if sessions().iter().any(|s| s.pid.is_none()) {
                return Err(err(ErrorCode::Unknown, "Espera a que termine de iniciarse Minecraft."));
            }
            return Err(e);
        }
    };
    // Con la operación tomada no puede haber otro lanzamiento a medias: la comprobación de la misma instancia ya es firme.
    if instance_has_session(&instance_id) {
        return Err(err(ErrorCode::InstanceInvalid, "Esa instancia ya está abierta. Ciérrala antes de volver a jugar (puedes abrir otras instancias a la vez)."));
    }
    // Registra la sesión (id único y archivo de registro libre): la primera de la instancia escribe `latest.log`
    // (la consola lo lee); las siguientes `latest-2.log`, `latest-3.log`… sin truncar el de una sesión viva.
    // La guardia saca la sesión de la lista pase lo que pase (error, pánico de la tarea).
    let (session_id, log_slot) = session_register(&instance_id, op.token());
    let session = SessionGuard::new(session_id, Some(app.clone()));
    let log = state
        .core
        .instances
        .instance_path(&instance_id)
        .ok()
        .map(|d| d.join("launcher-logs"))
        .and_then(|dir| std::fs::create_dir_all(&dir).ok().map(|_| dir.join(log_file_name(log_slot))))
        .and_then(|p| File::create(p).ok());
    let sink = Arc::new(LauncherSink::new(app.clone(), &instance_id, log).with_session(session_id));
    if allow_multiple && !orphans.is_empty() {
        // Nota (sin bloquear el arranque) si quedan juegos de otras instancias de una sesión anterior del launcher.
        let _ = app.emit("launcher-status", json!({ "type": "note", "code": "orphans", "count": orphans.len(), "instanceId": instance_id, "message": "" }));
    }
    sink.status("starting", format!("Iniciando {}…", instance.name));
    if !plan.rejected.is_empty() {
        let message = format!("Argumentos ignorados (no permitidos): {}", plan.rejected.join(" ").chars().take(400).collect::<String>());
        sink.write_log(&format!("[launcher] {message}"));
        sink.status("debug", message);
    }
    let core = state.core.clone();
    let username = username.map(|u| u.trim().to_string()).unwrap_or_default();
    // Ajuste `onGameLaunch`: al arrancar la JVM, el launcher se minimiza, se oculta o no hace nada.
    // Con varias partidas, "minimize" minimiza al arrancar cada juego y "hide" oculta hasta cerrarse la última
    // (`HIDDEN_BY_GAME`).
    let modo = core.settings_get().ok().and_then(|s| s["onGameLaunch"].as_str().map(str::to_string)).unwrap_or_default();
    let app_al_arrancar = app.clone();
    let liberar_operacion = op.releaser();
    let al_arrancar = move || {
        // La JVM ya existe: la operación global queda libre mientras se juega (el cierre del juego se sigue por su sesión).
        liberar_operacion();
        let Some(ventana) = app_al_arrancar.get_webview_window("main") else {
            return;
        };
        match modo.as_str() {
            "minimize" => {
                let _ = ventana.minimize();
            }
            "hide" => {
                if ventana.hide().is_ok() {
                    HIDDEN_BY_GAME.store(true, Ordering::SeqCst);
                }
            }
            _ => {}
        }
    };
    tauri::async_runtime::spawn(async move {
        let started_at = SystemTime::now();
        // Los mods se anotan antes de arrancar: son los que carga esta partida.
        let mods = match &game_dir {
            Some(dir) if instance.loader != Loader::Vanilla => {
                let dir = dir.clone();
                blocking(move || Ok(playlog::active_mods(&dir))).await.unwrap_or_default()
            }
            _ => Vec::new(),
        };
        let account_key = OnceLock::new();
        let result = run_launch(&core, &instance, &username, &plan, sink.as_ref(), &op, session_id, &al_arrancar, &account_key).await;
        record_play(&core, &instance, account_key.get(), mods, game_dir.as_deref(), sink.as_ref());
        // Sale de la lista antes de avisar del cierre (la interfaz consulta el estado al recibir `close`) y, si era la
        // última partida y el launcher se ocultó por el juego, lo vuelve a mostrar.
        session.close();
        drop(op);
        let closed = sink.closed.load(Ordering::SeqCst);
        match result {
            Ok(_) if !closed => sink.status("close", "Minecraft se cerró."),
            Ok(_) => {}
            Err(e) if e.code == ErrorCode::Cancelled => {
                if !closed {
                    sink.status("close", "Minecraft detenido.");
                }
            }
            // Salida no-cero después de llegar a estar en marcha: es un cierre de la partida, ya notificado
            // con su código (`GameExited` -> "Minecraft se cerró (código X)."). Solo es un error si hay crash report.
            Err(e) if e.code == ErrorCode::GameCrashed && sink.game_started.load(Ordering::SeqCst) => {
                if let Some(report) = recent_crash_report(game_dir.as_deref(), started_at) {
                    sink.status("close", format!("Minecraft se cerró con un crash. Revisa crash-reports/{report}"));
                }
            }
            // Fallo de arranque: el juego nunca llegó a iniciar la sesión.
            Err(e) => {
                let message = match &e.detail {
                    Some(d) => format!("{} ({d})", e.message),
                    None => e.message.clone(),
                };
                sink.write_log(&format!("[launcher] {message}"));
                sink.status("error", message);
            }
        }
        // Fin de la sesión: lo que quede en el búfer del registro llega al archivo.
        sink.flush_log();
    });
    Ok(json!({}))
}

/// Nombre del crash report (`crash-reports/*.txt`) escrito desde `since`, si lo hay.
fn recent_crash_report(game_dir: Option<&Path>, since: SystemTime) -> Option<String> {
    let dir = game_dir?.join("crash-reports");
    let since = since.checked_sub(Duration::from_secs(5)).unwrap_or(since);
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".txt"))
        .filter(|e| e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= since))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .next()
}

/// Nombre offline como lo exige Kindyr: 3-16 caracteres, letras, números o guion bajo.
fn offline_name(username: &str) -> Result<String, KpError> {
    let name = username.trim();
    let ok = (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if ok {
        Ok(name.to_string())
    } else {
        Err(err(ErrorCode::InstanceInvalid, "El nombre offline debe tener 3-16 caracteres y solo letras, numeros o guion bajo."))
    }
}

#[allow(clippy::too_many_arguments)]
/// Guarda la partida en el historial local. Solo cuenta si el juego llegó a arrancar; un fallo al guardar no
/// afecta al cierre de la partida.
fn record_play(core: &Core, instance: &Instance, account: Option<&String>, mods: Vec<String>, game_dir: Option<&Path>, sink: &LauncherSink) {
    let Some((start, tracker)) = sink.play.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let Some(account) = account else { return };
    let end = now_ms();
    let mut segments = tracker.finish(end);
    if let Some(dir) = game_dir {
        playlog::name_worlds(&mut segments, &dir.join("saves"));
    }
    let loader = serde_json::to_value(instance.loader).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    let session = PlaySession {
        account: account.clone(),
        start,
        end,
        instance_id: instance.id.clone(),
        instance_name: instance.name.clone(),
        version: instance.mc_version.clone(),
        loader,
        mods,
        segments,
    };
    if let Err(e) = core.play_record(&session) {
        sink.write_log(&format!("[launcher] {}", e.message));
        sink.flush_log();
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
async fn run_launch(core: &Core, instance: &Instance, username: &str, plan: &LaunchPlan, sink: &dyn EventSink, cancel: &CancelToken, session_id: u64, al_arrancar: &(dyn Fn() + Sync), account_key: &OnceLock<String>) -> Result<(), KpError> {
    // Misma barrera que en `k_launcher_launch`: cubre a cualquier otro llamador de esta función.
    exigir_terminos(core)?;
    // La cuenta la elige la UI y se persiste en ajustes (`accountType`: "" | "offline" | "microsoft").
    // Solo "microsoft" usa la cuenta activa del almacén MS; "offline" (o sin cuenta) nunca la toca.
    // Sin conexión o con el almacén ilegible, una cuenta MS cae a offline con aviso (diseño de T0.3).
    let account_type = core.settings_get().ok().and_then(|s| s["accountType"].as_str().map(str::to_string)).unwrap_or_default();
    let launch = if account_type == "microsoft" {
        core.accounts.fresh_active_for_launch(sink).await?
    } else {
        kp_core::accounts::LaunchAccount { online: None, offline_name: None }
    };
    let account = launch.online;
    let auth = account.as_ref().map(|a| OnlineAuth { uuid: a.id.clone(), access_token: a.access_token.clone(), xuid: a.xuid.clone(), client_id: a.client_id.clone() });
    let name = match &account {
        Some(a) => a.name.clone(),
        None => {
            // Nombre de la petición (la UI pasa la cuenta offline elegida); si viene vacío, el guardado en ajustes.
            let saved = core.settings_get().ok().and_then(|s| s["username"].as_str().map(str::to_string)).unwrap_or_default();
            let requested = if username.trim().is_empty() { saved } else { username.to_string() };
            offline_name(launch.offline_name.as_deref().unwrap_or(&requested))?
        }
    };
    // La misma clave que usa la interfaz para las estadísticas por cuenta.
    let _ = account_key.set(if account_type == "microsoft" {
        let uuid = account
            .as_ref()
            .map(|a| a.id.clone())
            .or_else(|| core.settings_get().ok().and_then(|s| s["activeUuid"].as_str().map(str::to_string)))
            .unwrap_or_default()
            .replace('-', "")
            .to_lowercase();
        if uuid.is_empty() { format!("msname:{}", name.to_lowercase()) } else { format!("ms:{uuid}") }
    } else {
        format!("offline:{}", name.to_lowercase())
    });
    // Al crearse la JVM se anota su PID: si el launcher se cierra con el juego abierto, la próxima sesión lo reconoce.
    let spawned = AtomicU32::new(0);
    let notify = |pid: u32| {
        spawned.store(pid, Ordering::SeqCst);
        // Primero el pid en la sesión (así no se confunde con un huérfano) y luego en el registro.
        session_set_pid(session_id, pid);
        core.orphan_save(instance, pid);
        al_arrancar();
    };
    let result = core
        .launch_planned(&instance.id, &name, auth.as_ref(), plan, sink, cancel, None, Duration::from_secs(3), Some(&notify))
        .await
        .map(|_| ());
    // Cada sesión borra solo su entrada del registro.
    let pid = spawned.load(Ordering::SeqCst);
    if pid != 0 {
        core.orphan_remove(pid);
    }
    result
}

/// ¿Hay partidas de este launcher en marcha o arrancando?
pub(crate) fn has_active_sessions() -> bool {
    !sessions().is_empty()
}

/// Cierra todas las partidas con el mismo mecanismo que `k_launcher_kill` y espera (hasta `timeout`) a que salgan de
/// la lista, que es cuando la JVM ya ha terminado. `true` si no queda ninguna.
pub(crate) async fn kill_all_sessions_and_wait(timeout: Duration) -> bool {
    k_launcher_kill(None);
    let deadline = Instant::now() + timeout;
    while has_active_sessions() {
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    true
}

/// Detiene partidas: con `instanceId`, las de esa instancia; sin él, todas. `true` si había alguna.
#[tauri::command]
pub(crate) fn k_launcher_kill(instance_id: Option<String>) -> bool {
    let tokens: Vec<CancelToken> = sessions()
        .iter()
        .filter(|s| instance_id.as_deref().is_none_or(|id| s.instance_id == id))
        .map(|s| s.cancel.clone())
        .collect();
    for token in &tokens {
        token.cancel();
    }
    !tokens.is_empty()
}

/// `{ running, instanceId (la última lanzada), sessions: [{ sessionId, instanceId }], counts: { instanceId: n } }`.
#[tauri::command]
pub(crate) fn k_launcher_status() -> Value {
    let list = sessions();
    let mut counts = serde_json::Map::new();
    for s in list.iter() {
        let n = counts.get(&s.instance_id).and_then(Value::as_u64).unwrap_or(0) + 1;
        counts.insert(s.instance_id.clone(), json!(n));
    }
    json!({
        "running": !list.is_empty(),
        "instanceId": list.last().map(|s| s.instance_id.clone()),
        "sessions": list.iter().map(|s| json!({ "sessionId": s.id, "instanceId": s.instance_id, "started": s.pid.is_some() })).collect::<Vec<_>>(),
        "counts": counts,
    })
}

// ---------------------------------------------------------------- carpetas y consola

fn open_in_explorer(path: &Path) -> Result<(), KpError> {
    std::fs::create_dir_all(path).map_err(|e| KpError::from_io("No se pudo crear la carpeta", &e))?;
    open_dir(path)
}

#[cfg(windows)]
fn open_dir(path: &Path) -> Result<(), KpError> {
    let mut cmd = std::process::Command::new(crate::cmd_base::windows_exe("explorer.exe"));
    cmd.arg(path).spawn().map(|_| ()).map_err(|e| KpError::from_io("No se pudo abrir la carpeta", &e))
}

#[cfg(target_os = "macos")]
fn open_dir(path: &Path) -> Result<(), KpError> {
    let mut cmd = std::process::Command::new("open");
    cmd.arg(path).spawn().map(|_| ()).map_err(|e| KpError::from_io("No se pudo abrir la carpeta", &e))
}

/// En Linux se usa el abridor comun de `cmd_base` (xdg-open con respaldo, entorno saneado y sin zombis).
#[cfg(all(not(windows), not(target_os = "macos")))]
fn open_dir(path: &Path) -> Result<(), KpError> {
    crate::cmd_base::spawn_open(&path.to_string_lossy(), false).map_err(|e| KpError::from_io("No se pudo abrir la carpeta", &e))
}

#[tauri::command]
pub(crate) async fn k_instance_open_folder(state: State<'_, AppState>, instance_id: String) -> Result<(), KpError> {
    let core = state.core.clone();
    blocking(move || {
        core.instances.get(&instance_id)?;
        open_in_explorer(&core.instances.instance_path(&instance_id)?)
    })
    .await
}

#[tauri::command]
pub(crate) async fn k_instance_open_target(state: State<'_, AppState>, instance_id: String, target: String) -> Result<(), KpError> {
    let core = state.core.clone();
    blocking(move || {
        core.instances.get(&instance_id)?;
        let root = core.instances.instance_path(&instance_id)?;
        let game = core.instances.game_dir(&instance_id)?;
        let path = match target.as_str() {
            "root" => root,
            "minecraft" => game,
            "mods" | "plugins" | "datapacks" | "resourcepacks" | "shaderpacks" | "saves" | "logs" => game.join(&target),
            "launcherLogs" => root.join("launcher-logs"),
            _ => return Err(err(ErrorCode::InstanceInvalid, "Carpeta no válida.")),
        };
        open_in_explorer(&path)
    })
    .await
}

const CONSOLE_TAIL_BYTES: u64 = 256 * 1024;
const CONSOLE_CHUNK_BYTES: u64 = 512 * 1024;

/// Lectura incremental por byte de un log: misma lógica que `read-instance-console` de Electron.
fn read_log(path: &Path, from_byte: u64, size_only: bool) -> Result<Value, KpError> {
    let Ok(meta) = std::fs::metadata(path) else {
        return Ok(json!({ "exists": false, "text": "", "nextByte": 0, "size": 0, "reset": true }));
    };
    let size = meta.len();
    if size_only {
        return Ok(json!({ "exists": true, "text": "", "nextByte": size, "size": size, "reset": false }));
    }
    let reset = from_byte > size;
    let base = if reset { 0 } else { from_byte };
    let mut start = base;
    if start == 0 && size > CONSOLE_TAIL_BYTES {
        start = size - CONSOLE_TAIL_BYTES;
    }
    if size - start > CONSOLE_CHUNK_BYTES {
        start = size - CONSOLE_CHUNK_BYTES;
    }
    if start >= size {
        return Ok(json!({ "exists": true, "text": "", "nextByte": size, "size": size, "reset": reset }));
    }
    let mut f = File::open(path).map_err(|e| KpError::from_io("No se pudo leer el registro", &e))?;
    f.seek(SeekFrom::Start(start)).map_err(|e| KpError::from_io("No se pudo leer el registro", &e))?;
    let mut buf = Vec::new();
    f.take(size - start).read_to_end(&mut buf).map_err(|e| KpError::from_io("No se pudo leer el registro", &e))?;
    // No partir una línea a la mitad al recortar por el inicio.
    let bytes: &[u8] = if start > base {
        match buf.iter().position(|b| *b == b'\n') {
            Some(nl) => &buf[nl + 1..],
            None => &[],
        }
    } else {
        &buf
    };
    let text = String::from_utf8_lossy(bytes).into_owned();
    Ok(json!({ "exists": true, "text": text, "nextByte": size, "size": size, "reset": reset }))
}

/// Consola del launcher: `launcher-logs/latest.log` de la instancia.
/// La interfaz sondea esta llamada: va en un hilo bloqueante para no atascar la ventana.
#[tauri::command]
pub(crate) async fn k_instance_read_console(state: State<'_, AppState>, instance_id: String, from_byte: Option<u64>, size_only: Option<bool>) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || {
        core.instances.get(&instance_id)?;
        let path = core.instances.instance_path(&instance_id)?.join("launcher-logs").join("latest.log");
        read_log(&path, from_byte.unwrap_or(0), size_only.unwrap_or(false))
    })
    .await
}

/// `logs/latest.log` que escribe Minecraft en su carpeta de juego.
#[tauri::command]
pub(crate) async fn k_instance_read_minecraft_log(state: State<'_, AppState>, instance_id: String, from_byte: Option<u64>, size_only: Option<bool>) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || {
        core.instances.get(&instance_id)?;
        let path = core.instances.game_dir(&instance_id)?.join("logs").join("latest.log");
        read_log(&path, from_byte.unwrap_or(0), size_only.unwrap_or(false))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    #[test]
    fn la_sesion_se_libera_al_soltar_la_guardia() {
        let token = CancelToken::new();
        let (id, slot) = session_register("test-sesion-drop", &token);
        assert_eq!(slot, 1);
        assert!(instance_has_session("test-sesion-drop"));
        {
            let guardia = SessionGuard::new(id, None);
            assert!(instance_has_session("test-sesion-drop"), "la guardia no la quita mientras vive");
            drop(guardia);
        }
        assert!(!instance_has_session("test-sesion-drop"), "al soltarse la guardia la sesión sale de la lista");
    }

    #[test]
    fn un_panico_saca_la_sesion_de_la_lista() {
        let token = CancelToken::new();
        let resultado = catch_unwind(AssertUnwindSafe(|| {
            let (id, _) = session_register("test-sesion-panico", &token);
            let _guardia = SessionGuard::new(id, None);
            panic!("pánico simulado en la tarea de lanzamiento");
        }));
        assert!(resultado.is_err());
        assert!(!instance_has_session("test-sesion-panico"), "tras el pánico la instancia deja de contar como en marcha");
    }

    #[test]
    fn close_es_idempotente_y_devuelve_las_restantes() {
        let token = CancelToken::new();
        let (a, _) = session_register("test-sesion-close", &token);
        let (b, _) = session_register("test-sesion-close", &token);
        let ga = SessionGuard::new(a, None);
        let gb = SessionGuard::new(b, None);
        let con_a = ga.close();
        assert_eq!(ga.close(), con_a, "cerrar dos veces no cambia nada");
        assert!(instance_has_session("test-sesion-close"), "queda la otra");
        gb.close();
        assert!(!instance_has_session("test-sesion-close"));
    }

    #[test]
    fn la_misma_instancia_recibe_archivos_de_registro_distintos() {
        let token = CancelToken::new();
        let (a, slot_a) = session_register("test-sesion-slots", &token);
        let (b, slot_b) = session_register("test-sesion-slots", &token);
        assert_eq!((slot_a, slot_b), (1, 2));
        assert_eq!(log_file_name(slot_a), "latest.log");
        assert_eq!(log_file_name(slot_b), "latest-2.log");
        drop(SessionGuard::new(a, None));
        let (c, slot_c) = session_register("test-sesion-slots", &token);
        assert_eq!(slot_c, 1, "el hueco liberado se reutiliza");
        drop(SessionGuard::new(b, None));
        drop(SessionGuard::new(c, None));
    }

    #[test]
    fn la_marca_de_preparando_se_quita_sola() {
        {
            let _marca = PreparingGuard::new("test-prep-1");
            assert!(preparing().iter().any(|i| i == "test-prep-1"));
        }
        assert!(!preparing().iter().any(|i| i == "test-prep-1"));
        let resultado = catch_unwind(AssertUnwindSafe(|| {
            let _marca = PreparingGuard::new("test-prep-2");
            panic!("pánico simulado preparando");
        }));
        assert!(resultado.is_err());
        assert!(!preparing().iter().any(|i| i == "test-prep-2"), "el pánico tampoco deja la marca");
    }

    #[test]
    fn reparar_cambiar_version_y_duplicar_se_rechazan_con_el_juego_abierto() {
        let token = CancelToken::new();
        assert!(ensure_instance_idle("test-idle").is_ok());
        let (id, _) = session_register("test-idle", &token);
        let guardia = SessionGuard::new(id, None);
        let e = ensure_instance_idle("test-idle").expect_err("con partida abierta se rechaza");
        assert!(e.message.contains("ejecutando"), "{}", e.message);
        assert!(ensure_instance_idle("test-idle-otra").is_ok(), "otra instancia no se ve afectada");
        drop(guardia);
        assert!(ensure_instance_idle("test-idle").is_ok());
        let _marca = PreparingGuard::new("test-idle");
        let e = ensure_instance_idle("test-idle").expect_err("preparándose también se rechaza");
        assert!(e.message.contains("preparando"), "{}", e.message);
    }

    #[test]
    fn el_registro_se_corta_en_el_tope_y_avisa_una_vez() {
        let mut log = CappedLog::new(Vec::<u8>::new(), 40);
        log.write_line("0123456789"); // 11 bytes
        log.write_line("abcdefghij"); // 22
        log.write_line("klmnopqrst"); // 33
        log.write_line("uvwxyz0123"); // 44 > 40: aviso y corte
        log.write_line("no debe salir");
        log.write_line("tampoco");
        log.flush();
        let texto = String::from_utf8(log.out.get_ref().clone()).expect("utf8");
        assert!(texto.starts_with("0123456789\nabcdefghij\nklmnopqrst\n"), "{texto}");
        assert!(!texto.contains("uvwxyz"), "la línea que pasa el tope no se escribe");
        assert!(!texto.contains("no debe salir") && !texto.contains("tampoco"));
        assert_eq!(texto.matches("Registro truncado").count(), 1, "el aviso sale una sola vez: {texto}");
    }

    #[test]
    fn el_registro_usa_bufer_y_vacia_con_flush() {
        let mut log = CappedLog::new(Vec::<u8>::new(), LOG_MAX_BYTES);
        log.write_line("hola");
        assert!(log.out.get_ref().is_empty(), "sin flush la línea sigue en el búfer (no hay una escritura por línea)");
        log.flush();
        assert_eq!(log.out.get_ref().as_slice(), b"hola\n");
    }

    #[test]
    fn el_icono_se_valida_antes_de_crear() {
        assert!(validate_icon(&IconChoice::None).is_ok());
        let preset = |fa: &str, bg: &str| IconChoice::Preset { fa: fa.into(), bg: bg.into() };
        assert!(validate_icon(&preset("cube", "#aabbcc")).is_ok());
        assert!(validate_icon(&preset("", "#aabbcc")).is_err());
        assert!(validate_icon(&preset("cu be", "#aabbcc")).is_err());
        assert!(validate_icon(&preset("cube", "aabbcc")).is_err());
        assert!(validate_icon(&preset("cube", "#abc")).is_err());
        // Archivos: UNC, relativos, extensión mala, inexistente, demasiado grande.
        assert!(validate_icon(&IconChoice::File(PathBuf::from(r"\\servidor\recurso\i.png"))).is_err());
        assert!(validate_icon(&IconChoice::File(PathBuf::from("icono.png"))).is_err());
        let dir = std::env::temp_dir().join(format!("kp-icon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let png = dir.join("ok.png");
        std::fs::write(&png, b"x").expect("png");
        assert!(validate_icon(&IconChoice::File(png.clone())).is_ok());
        let exe = dir.join("mal.exe");
        std::fs::write(&exe, b"x").expect("exe");
        assert!(validate_icon(&IconChoice::File(exe)).is_err());
        assert!(validate_icon(&IconChoice::File(dir.join("no-existe.png"))).is_err());
        let grande = dir.join("grande.png");
        std::fs::write(&grande, vec![0u8; (ICON_MAX_BYTES + 1) as usize]).expect("grande");
        assert!(validate_icon(&IconChoice::File(grande)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_icono_servido_es_solo_el_de_la_carpeta_de_la_instancia() {
        let dir = Path::new("instancias").join("mi-instancia");
        let es = |stored: Option<&str>| instance_icon_file(&dir, stored);
        // Lo normal: ruta absoluta guardada por el núcleo; solo cuenta el nombre y se busca en la carpeta de la instancia.
        assert_eq!(es(Some(r"C:\datos\instances\otra\icon.png")), Some(dir.join("icon.png")));
        assert_eq!(es(Some("icon.webp")), Some(dir.join("icon.webp")));
        assert_eq!(es(Some("/x/y/ICON.JPG")), Some(dir.join("ICON.JPG")));
        // Sin icono, preset, o un nombre que no es el icono registrado.
        assert_eq!(es(None), None);
        assert_eq!(es(Some("fa:cube")), None);
        assert_eq!(es(Some(r"C:\Windows\win.ini")), None);
        assert_eq!(es(Some("C:/datos/instance.json")), None);
        assert_eq!(es(Some("icon.exe")), None);
        assert_eq!(es(Some("icon.png:secreto")), None);
        assert_eq!(es(Some("mi-icon.png")), None);
        assert_eq!(es(Some("../icon.png/..")), None);
        assert_eq!(es(Some("")), None);
        assert_eq!(es(Some(r"C:\carpeta\")), None);
    }

    #[test]
    fn el_icono_servido_exige_imagen_regular_y_tope() {
        let dir = std::env::temp_dir().join(format!("kp-iconbytes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let png = dir.join("icon.png");
        let mut datos = b"\x89PNG\r\n\x1a\n".to_vec();
        datos.extend_from_slice(&[1, 2, 3]);
        std::fs::write(&png, &datos).expect("png");
        assert_eq!(read_icon_file(&png), datos);
        // Una cabecera que no es de imagen no se sirve aunque se llame icon.png.
        let falso = dir.join("falso.png");
        std::fs::write(&falso, b"MZ no soy una imagen").expect("falso");
        assert!(read_icon_file(&falso).is_empty());
        // Sobre el tope de 5 MiB no se sirve; justo en el tope sí.
        let mut justo = b"GIF89a".to_vec();
        justo.resize(ICON_SERVE_MAX_BYTES as usize, 0);
        let justo_ruta = dir.join("justo.gif");
        std::fs::write(&justo_ruta, &justo).expect("justo");
        assert_eq!(read_icon_file(&justo_ruta).len() as u64, ICON_SERVE_MAX_BYTES);
        let mut grande = b"GIF89a".to_vec();
        grande.resize(ICON_SERVE_MAX_BYTES as usize + 1, 0);
        let grande_ruta = dir.join("grande.gif");
        std::fs::write(&grande_ruta, &grande).expect("grande");
        assert!(read_icon_file(&grande_ruta).is_empty());
        // Inexistente o carpeta: vacío, sin error.
        assert!(read_icon_file(&dir.join("no-existe.png")).is_empty());
        assert!(read_icon_file(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconoce_las_cabeceras_de_imagen() {
        assert!(looks_like_image(b"\x89PNG\r\n\x1a\nxx"));
        assert!(looks_like_image(&[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(looks_like_image(b"GIF87a.."));
        assert!(looks_like_image(b"RIFF\x10\0\0\0WEBPVP8 "));
        assert!(!looks_like_image(b"RIFF\x10\0\0\0WAVEfmt "));
        assert!(!looks_like_image(b"<svg"));
        assert!(!looks_like_image(b""));
    }

    #[test]
    fn la_vista_previa_solo_admite_rutas_locales_de_imagen() {
        assert!(picked_icon_path_ok(Path::new(r"C:\fotos\a.png")));
        assert!(!picked_icon_path_ok(Path::new(r"\\servidor\recurso\a.png")));
        assert!(!picked_icon_path_ok(Path::new("a.png")));
        assert!(!picked_icon_path_ok(Path::new(r"C:\fotos\a.exe")));
        assert!(!picked_icon_path_ok(Path::new(r"C:\fotos\sin-extension")));
    }

    fn huerfano(instance_id: &str, pid: u32) -> kp_core::ext_instances::OrphanStatus {
        kp_core::ext_instances::OrphanStatus { instance_id: instance_id.into(), pid, validated: true, reason: String::new() }
    }

    #[test]
    fn un_huerfano_de_la_misma_instancia_siempre_bloquea() {
        let lista = [huerfano("a", 10), huerfano("b", 20)];
        // allowMultipleGames activado (valor por defecto): solo bloquea el de la propia instancia.
        assert_eq!(orphan_blocking_launch(&lista, "b", true).map(|o| o.pid), Some(20));
        assert!(orphan_blocking_launch(&lista, "c", true).is_none());
        assert!(orphan_blocking_launch(&[], "a", true).is_none());
        // Desactivado: cualquier huérfano bloquea, pero el de la misma instancia es el que se nombra.
        assert_eq!(orphan_blocking_launch(&lista, "b", false).map(|o| o.pid), Some(20));
        assert_eq!(orphan_blocking_launch(&lista, "c", false).map(|o| o.pid), Some(10));
        assert!(orphan_blocking_launch(&[], "a", false).is_none());
    }

    #[test]
    fn el_cierre_pedido_se_reconoce_por_el_token_de_la_sesion() {
        let token = CancelToken::new();
        let (id, _) = session_register("inst-cierre-test", &token);
        assert!(!session_close_requested(id));
        token.cancel();
        assert!(session_close_requested(id));
        session_remove(id);
        assert!(!session_close_requested(id), "una sesión que ya no está no cuenta");
    }
    // ---- Términos de uso (barrera del lanzamiento)

    /// Núcleo de prueba en una carpeta temporal propia.
    fn core_terminos(nombre: &str) -> Core {
        let root = std::env::temp_dir().join(format!("kindyr-terminos-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Core::new(&root, None, 1).expect("core de prueba")
    }

    #[test]
    fn sin_aceptar_los_terminos_el_lanzamiento_se_rechaza() {
        let core = core_terminos("sin-aceptar");
        let e = exigir_terminos(&core).expect_err("sin ajustes de aceptación no se juega");
        assert_eq!(e.code, ErrorCode::Unknown);
        assert_eq!(e.detail.as_deref(), Some(kp_core::TERMS_NOT_ACCEPTED_DETAIL));
        assert!(e.message.contains("términos"), "mensaje claro: {}", e.message);
        // Una versión anterior o una cadena vacía tampoco valen.
        core.settings_set(json!({ "termsAcceptedVersion": "0.2", "termsAcceptedAt": "2026-11-30T12:00:00.000Z" })).unwrap();
        assert!(exigir_terminos(&core).is_err());
        core.settings_set(json!({ "termsAcceptedVersion": "" })).unwrap();
        assert!(exigir_terminos(&core).is_err());
    }

    #[test]
    fn con_la_version_vigente_la_barrera_deja_pasar() {
        let core = core_terminos("aceptados");
        core.settings_set(json!({
            "termsAcceptedVersion": kp_core::CURRENT_TERMS_VERSION,
            "termsAcceptedAt": "2026-12-01T12:00:00.000Z"
        }))
        .unwrap();
        exigir_terminos(&core).expect("con los términos vigentes aceptados se pasa la barrera");
    }

    /// Valor de `TERMS_VERSION` declarado en `ui-kindyr/common.js` (const/let/var con cadena entre comillas).
    fn terms_version_de_la_interfaz() -> String {
        let ruta = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("ui-kindyr").join("common.js");
        let js = std::fs::read_to_string(&ruta).unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", ruta.display()));
        let mut valores = js.lines().filter_map(|linea| {
            let resto = linea.trim_start();
            let resto = ["const ", "let ", "var "].iter().find_map(|k| resto.strip_prefix(k))?;
            let resto = resto.strip_prefix("TERMS_VERSION")?.trim_start().strip_prefix('=')?.trim_start();
            let comilla = resto.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
            let cuerpo = &resto[1..];
            Some(cuerpo[..cuerpo.find(comilla)?].to_string())
        });
        let valor = valores.next().expect("common.js debe declarar TERMS_VERSION con una cadena literal");
        assert!(valores.next().is_none(), "TERMS_VERSION está declarada más de una vez en common.js");
        valor
    }

    #[test]
    fn la_version_de_terminos_de_js_y_de_rust_coinciden() {
        assert_eq!(
            terms_version_de_la_interfaz(),
            kp_core::CURRENT_TERMS_VERSION,
            "TERMS_VERSION (ui-kindyr/common.js) y CURRENT_TERMS_VERSION (kp-core/src/ext_settings.rs) deben cambiarse juntas"
        );
    }
}
