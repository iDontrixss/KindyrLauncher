// Ventana Tauri del prototipo. Es una capa fina: toda la lógica vive en kp-core.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kp_core::accounts::AccountView;
use kp_core::kp_auth::PublicAccount;
use kp_core::kp_instance::Instance;
use kp_core::kp_java::JavaRuntime;
use kp_core::kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError};
use kp_core::Core;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri::{AppHandle, Emitter, Manager, State};

mod cmd_accounts;

mod cmd_base;
mod cmd_content;
mod cmd_instances;
mod cmd_external;
mod cmd_updater;
mod cmd_discord;
mod cmd_notices;
mod splash;

/// Reenvía los eventos del núcleo a la ventana.
struct TauriSink(AppHandle);
impl EventSink for TauriSink {
    fn emit(&self, event: Event) {
        let _ = self.0.emit("core-event", event);
    }
}

/// Como `TauriSink`, pero marca cada evento con el id del trabajo (`job`) que lo emite: varias instalaciones de
/// contenido corren a la vez y la interfaz tiene que repartir el avance entre sus tarjetas.
struct TauriJobSink {
    app: AppHandle,
    job: Option<String>,
}
impl TauriJobSink {
    fn new(app: AppHandle, job: Option<String>) -> Self {
        Self { app, job: job.filter(|j| !j.trim().is_empty()) }
    }
}
impl EventSink for TauriJobSink {
    fn emit(&self, event: Event) {
        match &self.job {
            None => {
                let _ = self.app.emit("core-event", event);
            }
            Some(job) => {
                let mut value = serde_json::to_value(&event).unwrap_or_default();
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("job".into(), serde_json::Value::String(job.clone()));
                }
                let _ = self.app.emit("core-event", value);
            }
        }
    }
}

struct AppState {
    /// Núcleo único: sus cuentas (`core.accounts`) son las mismas que usa la ventana y las skins.
    core: Arc<Core>,
    /// Operación exclusiva en curso (crear, preparar, lanzar, modpacks, actualizar: una a la vez). Instalar contenido
    /// (mods, packs de recursos, shaders, datapacks) NO la toma: varias instalaciones corren a la vez y conviven con
    /// el juego; se coordinan por instancia en el núcleo (`kp_content::gate`).
    running: OpSlot,
}

impl AppState {
    /// Toma la operación exclusiva. La guardia la libera al soltarse (también en un `?` temprano o un pánico).
    fn begin(&self) -> Result<OpGuard, KpError> {
        self.running.begin()
    }
}

/// Casilla de la operación exclusiva: el token de la operación en curso, si la hay.
#[derive(Clone, Default)]
struct OpSlot(Arc<Mutex<Option<CancelToken>>>);

impl OpSlot {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<CancelToken>> {
        // Un pánico con el candado tomado no debe dejar la casilla inutilizable.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn begin(&self) -> Result<OpGuard, KpError> {
        let mut slot = self.lock();
        if slot.is_some() {
            return Err(KpError::new(ErrorCode::Unknown, "Ya hay una operación en curso."));
        }
        let token = CancelToken::new();
        *slot = Some(token.clone());
        Ok(OpGuard { slot: self.clone(), token })
    }

    /// Libera la casilla solo si sigue siendo de `token` (el juego la suelta al arrancar la JVM y otra operación
    /// puede haberla tomado después).
    fn release_if(&self, token: &CancelToken) {
        let mut slot = self.lock();
        if slot.as_ref().is_some_and(|t| t.same(token)) {
            *slot = None;
        }
    }
}

/// Guardia de la operación exclusiva (RAII): al soltarse libera la casilla, así que un `?` temprano, un pánico o
/// una tarea cancelada no la dejan tomada hasta reiniciar. Se comporta como el `CancelToken` de la operación.
struct OpGuard {
    slot: OpSlot,
    token: CancelToken,
}

impl OpGuard {
    fn token(&self) -> &CancelToken {
        &self.token
    }

    /// Cierre que libera la operación antes de soltar la guardia (el juego la suelta al arrancar la JVM).
    /// Es idempotente y no toca una operación posterior de otro.
    fn releaser(&self) -> impl Fn() + Send + Sync + 'static {
        let (slot, token) = (self.slot.clone(), self.token.clone());
        move || slot.release_if(&token)
    }
}

impl std::ops::Deref for OpGuard {
    type Target = CancelToken;
    fn deref(&self) -> &CancelToken {
        &self.token
    }
}

impl Drop for OpGuard {
    fn drop(&mut self) {
        self.slot.release_if(&self.token);
    }
}

fn mark(label: &str) {
    if let Ok(p) = std::env::var("SPIKE_MARKS") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(p) {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
            let _ = writeln!(f, "{}", serde_json::json!({ "label": label, "t": t }));
        }
    }
}

#[tauri::command]
fn ui_mark(label: String) {
    mark(&label);
}

#[tauri::command]
async fn java_list(state: State<'_, AppState>) -> Result<Vec<JavaRuntime>, KpError> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.detect_java()).await.map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))
}

// ---------- Mods y modpacks ----------
// Instalar y descargar modpacks toman la operación global (guardia de `begin()`) como las instancias; buscar y listar son lecturas.

/// Descarga la última versión del modpack (para la versión de Minecraft indicada) e importa una instancia nueva.
#[tauri::command]
async fn pack_install(app: AppHandle, state: State<'_, AppState>, project: String, mc_version: Option<String>, version_id: Option<String>, name: Option<String>) -> Result<Instance, KpError> {
    let cancel = state.begin()?;
    let sink = TauriSink(app);
    let mc_version = mc_version.filter(|v| !v.trim().is_empty());
    let version_id = version_id.filter(|v| !v.trim().is_empty());
    let name = name.filter(|n| !n.trim().is_empty());
    match state.core.download_modpack(&project, mc_version.as_deref(), version_id.as_deref(), &sink, &cancel).await {
        Ok(path) => state.core.import_mrpack(&path, name.as_deref(), &sink, &cancel).await,
        Err(e) => Err(e),
    }
}

// ---------- CurseForge ----------
// La clave la lee el núcleo del entorno (KINDYR_CURSEFORGE_KEY); la interfaz solo sabe si hay una.

#[tauri::command]
fn cf_available(state: State<'_, AppState>) -> bool {
    state.core.has_curseforge_key()
}

#[tauri::command]
async fn cf_install(app: AppHandle, state: State<'_, AppState>, instance_id: String, mod_id: u64, job_id: Option<String>) -> Result<kp_core::CfModInstall, KpError> {
    // Sin operación global: varias instalaciones a la vez (ver `AppState::running`).
    let cancel = CancelToken::new();
    state.core.cf_install(&instance_id, mod_id, &TauriJobSink::new(app, job_id), &cancel).await
}

/// Instala un modpack de CurseForge como instancia nueva (sin `file_id`, el archivo más nuevo).
#[tauri::command]
async fn cf_pack_install(app: AppHandle, state: State<'_, AppState>, mod_id: u64, file_id: Option<u64>, name: Option<String>) -> Result<Instance, KpError> {
    let cancel = state.begin()?;
    let name = name.filter(|n| !n.trim().is_empty());
    state.core.cf_install_modpack(mod_id, file_id, name.as_deref(), &TauriSink(app), &cancel).await
}

// ---------- Actualizaciones de mods y modpacks ----------

#[tauri::command]
async fn mods_check_updates(state: State<'_, AppState>, instance_id: String) -> Result<kp_core::ModUpdates, KpError> {
    state.core.mods_check_updates(&instance_id).await
}

/// `only` = ids de proyecto a actualizar; sin valor, se actualizan todos los que tengan versión nueva.
#[tauri::command]
async fn mods_apply_updates(app: AppHandle, state: State<'_, AppState>, instance_id: String, only: Option<Vec<String>>) -> Result<kp_core::kp_content::update::UpdateReport, KpError> {
    let cancel = state.begin()?;
    // El loader de la instancia solo se sube con la instancia parada (ver `mods_apply_updates_auto`).
    let allow_loader_change = cmd_instances::ensure_instance_idle(&instance_id).is_ok();
    state.core.mods_apply_updates_auto(&instance_id, only.as_deref(), allow_loader_change, &TauriSink(app), &cancel).await
}

// ---------- Cuentas ----------
// Los tokens no salen del backend: la interfaz solo recibe vistas sin secretos.

const LOGIN_WINDOW: &str = "ms-login";
/// Plazo máximo de espera del inicio de sesión de Microsoft (la ventana se cierra al vencer).
const LOGIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

#[tauri::command]
fn accounts_list(state: State<'_, AppState>) -> Result<Vec<AccountView>, KpError> {
    state.core.accounts.list()
}

#[tauri::command]
fn account_remove(state: State<'_, AppState>, id: String) -> Result<(), KpError> {
    state.core.accounts.remove(&id)
}

#[tauri::command]
fn account_set_active(state: State<'_, AppState>, id: String) -> Result<(), KpError> {
    state.core.accounts.set_active(&id)
}

/// Abre la página de inicio de sesión de Microsoft en una ventana aparte y espera a que la navegación
/// llegue a la URL de redirección. Esa ventana muestra contenido remoto y por eso no tiene ninguna
/// capability: no puede llamar a comandos de la aplicación.
#[tauri::command]
async fn account_login(app: AppHandle, state: State<'_, AppState>) -> Result<PublicAccount, KpError> {
    use tauri::{WebviewUrl, WebviewWindowBuilder, WindowEvent};
    if app.get_webview_window(LOGIN_WINDOW).is_some() {
        return Err(KpError::new(ErrorCode::Auth, "Ya hay un inicio de sesión abierto."));
    }
    let url = state.core.accounts.authorize_url().parse().map_err(|_| KpError::new(ErrorCode::Auth, "URL de inicio de sesión inválida."))?;
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, KpError>>();
    let tx = Arc::new(Mutex::new(Some(tx)));
    let core = state.core.clone();
    let nav_tx = tx.clone();
    let window = WebviewWindowBuilder::new(&app, LOGIN_WINDOW, WebviewUrl::External(url))
        .title("Iniciar sesión con Microsoft")
        .inner_size(520.0, 680.0)
        // Sin persistencia: las cookies de Microsoft no se quedan en el perfil de la aplicación.
        .incognito(true)
        .on_navigation(move |navigated| {
            match core.accounts.extract_code(navigated.as_str()) {
                Some(result) => {
                    if let Some(tx) = nav_tx.lock().unwrap().take() {
                        let _ = tx.send(result);
                    }
                    false // no hace falta cargar la página de redirección
                }
                None => true,
            }
        })
        .build()
        .map_err(|e| KpError::new(ErrorCode::Auth, "No se pudo abrir la ventana de inicio de sesión.").with_detail(e.to_string()))?;
    let close_tx = tx.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            if let Some(tx) = close_tx.lock().unwrap().take() {
                let _ = tx.send(Err(KpError::new(ErrorCode::Auth, "Inicio de sesión cancelado.")));
            }
        }
    });
    // Con plazo: una ventana abandonada no deja el comando colgado ni bloquea el siguiente intento.
    let outcome = match tokio::time::timeout(LOGIN_TIMEOUT, rx).await {
        Ok(received) => received.unwrap_or_else(|_| Err(KpError::new(ErrorCode::Auth, "Inicio de sesión interrumpido."))),
        Err(_) => Err(KpError::new(ErrorCode::Auth, "El inicio de sesión tardó demasiado. Inténtalo de nuevo.")),
    };
    let _ = window.close();
    let code = outcome?;
    state.core.accounts.finish_login(&code).await
}

// ---------- Microsoft Store ----------
// La Store actualiza sus paquetes: un actualizador propio instalaría una segunda copia fuera del paquete.
#[cfg(all(feature = "store", feature = "updater"))]
compile_error!("El build de Microsoft Store no lleva actualizador: usa --no-default-features --features store.");

/// Carpeta de datos del build de la Store, dentro del perfil del usuario. No puede ir en AppData: MSIX redirige lo
/// que se crea allí a una carpeta privada del paquete, que el Explorador y otros programas no ven en esa ruta.
const STORE_DATA_DIR_NAME: &str = ".kindyrlauncher";

/// Raíz de datos por defecto (sin `PROTO_ROOT`).
fn raiz_por_defecto(app: &AppHandle) -> tauri::Result<PathBuf> {
    if cfg!(feature = "store") {
        Ok(app.path().home_dir()?.join(STORE_DATA_DIR_NAME))
    } else {
        app.path().app_data_dir()
    }
}

// ---------- Actualizaciones ----------
// Patrón: comprobar -> descargar y dejar pendiente -> instalar al salir. La app nunca se reinicia sola.
// Solo existe en builds con la feature `updater` (las de release); así un build de desarrollo o un paquete
// gestionado por otro medio no lleva actualizador.

#[cfg(feature = "updater")]
struct PendingUpdate(Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>>);

/// Resultado del último `update_check` (para que `update_enqueue` no repita la consulta) y bandera de descarga
/// en curso (dos descargas a la vez se rechazan).
#[cfg(feature = "updater")]
#[derive(Default)]
struct CheckedUpdate {
    found: Mutex<Option<tauri_plugin_updater::Update>>,
    downloading: std::sync::atomic::AtomicBool,
}

/// Baja la bandera de descarga al soltarse (error, pánico o éxito).
#[cfg(feature = "updater")]
struct DownloadFlag<'a>(&'a std::sync::atomic::AtomicBool);

#[cfg(feature = "updater")]
impl Drop for DownloadFlag<'_> {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(feature = "updater")]
fn updater_error(e: tauri_plugin_updater::Error) -> KpError {
    KpError::new(ErrorCode::Network, "No se pudo comprobar o descargar la actualización.").with_detail(e.to_string())
}

/// ¿Hay una versión nueva? Devuelve `null` si no la hay o si este build no lleva actualizador.
#[tauri::command]
async fn update_check(app: AppHandle) -> Result<Option<serde_json::Value>, KpError> {
    #[cfg(feature = "updater")]
    {
        use tauri_plugin_updater::UpdaterExt;
        let update = app.updater().map_err(updater_error)?.check().await.map_err(updater_error)?;
        // Se recuerda para `update_enqueue`; sin actualización, se olvida la anterior.
        *app.state::<CheckedUpdate>().found.lock().unwrap_or_else(|e| e.into_inner()) = update.clone();
        return Ok(update.map(|u| serde_json::json!({ "version": u.version, "currentVersion": u.current_version })));
    }
    #[cfg(not(feature = "updater"))]
    {
        let _ = app;
        Ok(None)
    }
}

/// Descarga la actualización (verificando su firma) y la deja pendiente para instalarla al salir.
#[tauri::command]
async fn update_enqueue(app: AppHandle) -> Result<u64, KpError> {
    #[cfg(feature = "updater")]
    {
        use kp_core::kp_types::Unit;
        use tauri_plugin_updater::UpdaterExt;
        // Ya descargada y pendiente: no se vuelve a consultar ni a bajar (el instalador no se duplica en memoria).
        let already = app.state::<PendingUpdate>().0.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, bytes)| bytes.len() as u64);
        if let Some(size) = already {
            return Ok(size);
        }
        let checked = app.state::<CheckedUpdate>();
        if checked.downloading.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Err(KpError::new(ErrorCode::Unknown, "Ya se está descargando la actualización."));
        }
        let _flag = DownloadFlag(&checked.downloading);
        // Se usa la comprobación previa (`update_check`); solo si no la hay se consulta de nuevo.
        let cached = checked.found.lock().unwrap_or_else(|e| e.into_inner()).take();
        let update = match cached {
            Some(update) => Some(update),
            None => app.updater().map_err(updater_error)?.check().await.map_err(updater_error)?,
        };
        let Some(update) = update else {
            return Err(KpError::new(ErrorCode::Unknown, "No hay ninguna actualización disponible."));
        };
        let progress_app = app.clone();
        let mut done: u64 = 0;
        let bytes = update
            .download(
                move |chunk, total| {
                    done += chunk as u64;
                    let _ = progress_app.emit("core-event", Event::Progress { stage: "update".into(), done, total: total.unwrap_or(0), unit: Unit::Bytes });
                },
                || {},
            )
            .await
            .map_err(updater_error)?;
        let size = bytes.len() as u64;
        *app.state::<PendingUpdate>().0.lock().unwrap_or_else(|e| e.into_inner()) = Some((update, bytes));
        return Ok(size);
    }
    #[cfg(not(feature = "updater"))]
    {
        let _ = app;
        Err(KpError::new(ErrorCode::Unknown, "Este build no incluye actualizador."))
    }
}

/// Al salir: si hay una actualización pendiente, lanza su instalador.
fn install_pending_update(app: &AppHandle) {
    #[cfg(feature = "updater")]
    {
        let pending = app.state::<PendingUpdate>().0.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((update, bytes)) = pending {
            legacy_log(app, &format!("instalando la actualización pendiente {}", update.version));
            // Sin relanzar: el usuario acaba de cerrar la aplicación (el plugin reabre la app por defecto en Windows).
            if let Err(e) = update.restart_after_install(false).install(bytes) {
                legacy_log(app, &format!("fallo al instalar la actualización: {e}"));
            }
        }
    }
    #[cfg(not(feature = "updater"))]
    let _ = app;
}

/// Nombre fijo de la carpeta de datos de la versión Electron (main\paths.js de Kindyr: %APPDATA%\KindyrLauncher).
/// No se deriva de productName, que ya no coincide con esa carpeta.
const LEGACY_DATA_DIR_NAME: &str = "KindyrLauncher";

/// Carpeta de datos de la versión Electron anterior: %APPDATA%\KindyrLauncher.
fn legacy_data_dir(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().data_dir().ok()?.join(LEGACY_DATA_DIR_NAME);
    dir.is_dir().then_some(dir)
}

/// Escribe en el registro compartido con la versión Electron (solo si esa carpeta existe).
fn legacy_log(app: &AppHandle, message: &str) {
    use std::io::Write;
    if let Some(dir) = legacy_data_dir(app) {
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(dir.join("bridge.log")) {
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = writeln!(f, "epoch {secs} [tauri {}] {message}", app.package_info().version);
        }
    }
}

/// Segundo arranque de la aplicación: el plugin de instancia única ya ha reenviado aquí sus argumentos y el
/// segundo proceso sale solo. Se enfoca la ventana principal (o el splash si la principal aún no se muestra).
fn enfocar_ventana(app: &AppHandle, _args: Vec<String>, _cwd: String) {
    let principal_visible = app.get_webview_window("main").map(|w| w.is_visible().unwrap_or(false)).unwrap_or(false);
    let etiqueta = if principal_visible { "main" } else { "splash" };
    if let Some(ventana) = app.get_webview_window(etiqueta) {
        let _ = ventana.unminimize();
        let _ = ventana.show();
        let _ = ventana.set_focus();
    }
}

/// Candado de la carpeta de datos. Vive en el estado de la aplicación: el sistema lo libera al salir o si el proceso muere.
#[allow(dead_code)]
struct DataRootLock(std::fs::File);

/// Nombre del archivo de candado dentro de la raíz de datos.
const DATA_LOCK_FILE: &str = ".kindyr.lock";

/// Toma un candado exclusivo sobre la raíz de datos. Falla si otro proceso ya la tiene abierta.
fn adquirir_candado_raiz(root: &std::path::Path) -> Result<std::fs::File, String> {
    std::fs::create_dir_all(root).map_err(|e| format!("No se pudo crear la carpeta de datos {}: {e}", root.display()))?;
    let ruta = root.join(DATA_LOCK_FILE);
    let archivo = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&ruta)
        .map_err(|e| format!("No se pudo abrir {}: {e}", ruta.display()))?;
    match archivo.try_lock() {
        Ok(()) => Ok(archivo),
        Err(std::fs::TryLockError::WouldBlock) => Err(format!(
            "Otra copia de Kindyr está usando esta carpeta de datos:\n{}\n\nCierra la otra copia antes de abrir esta.",
            root.display()
        )),
        Err(std::fs::TryLockError::Error(e)) => Err(format!("No se pudo bloquear {}: {e}", ruta.display())),
    }
}

/// Todo lo que hace falta antes de que la interfaz pueda llamar a un comando: legado, raíz de datos, candado,
/// núcleo, estado y ventana principal. El error (texto para el usuario) lo muestra `fallo_de_arranque`.
fn iniciar(app: &mut tauri::App) -> Result<(), String> {
    // Si existen datos de la versión Electron, se deja constancia de que siguen ahí.
    let handle = app.handle().clone();
    if let Some(dir) = legacy_data_dir(&handle) {
        let inherited = std::fs::read_to_string(dir.join("instances.json")).ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .map(|v| format!("presente (creado por {}; {} instancias)", v["createdBy"].as_str().unwrap_or("?"), v["instances"].as_array().map(|a| a.len()).unwrap_or(0)))
            .unwrap_or_else(|| "AUSENTE".into());
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
        legacy_log(&handle, &format!("arranque; exe={exe}; instances.json heredado: {inherited}"));
    }
    // Raíz de datos: PROTO_ROOT o la carpeta por defecto del tipo de build.
    let root = match std::env::var("PROTO_ROOT") {
        Ok(p) => PathBuf::from(p),
        Err(_) => raiz_por_defecto(app.handle()).map_err(|e| format!("No se pudo localizar la carpeta de datos de la aplicación:\n{e}"))?,
    };
    // Candado de la raíz: otro proceso con distinto identificador o ruta no debe escribir los mismos datos.
    // Sin candado no se debe tocar ningún dato.
    let candado = adquirir_candado_raiz(&root)?;
    app.manage(DataRootLock(candado));
    cmd_updater::registrar_version(&root, app.package_info().version.to_string());
    let concurrency = cmd_base::download_concurrency(&root);
    let core = Core::new(root, None, concurrency).map_err(|e| {
        let detalle = e.detail.as_deref().map(|d| format!("\n{d}")).unwrap_or_default();
        format!("No se pudo iniciar el núcleo de Kindyr:\n{}{detalle}", e.message)
    })?;
    core.set_embedded_curseforge_key_obfuscated(option_env!("KINDYR_CF_EMBEDDED_K").unwrap_or(""));
    app.manage(AppState { core: Arc::new(core), running: OpSlot::default() });
    // La ventana principal nace después del estado (no se crea desde tauri.conf.json): así ninguna página llama a
    // un comando sin `AppState` y se le puede poner el control de navegación.
    crear_ventana_principal(app)?;
    mark("app-ready");
    splash::start(&handle);
    Ok(())
}

/// Fallo de arranque: se ocultan las ventanas, se avisa con un diálogo nativo (en otro hilo, para no bloquear
/// el bucle de eventos, que tiene que seguir girando para dibujarlo) y se sale con código 1.
fn fallo_de_arranque(handle: &AppHandle, motivo: String) {
    for (_, ventana) in handle.webview_windows() {
        let _ = ventana.hide();
    }
    let aviso = handle.clone();
    std::thread::spawn(move || {
        let _ = aviso.dialog().message(motivo).title("Kindyr Launcher").kind(MessageDialogKind::Error).blocking_show();
        std::process::exit(1);
    });
}

/// Hay un diálogo "¿cerrar también el juego?" abierto: otro clic en cerrar no apila un segundo.
static PREGUNTA_CIERRE_ABIERTA: AtomicBool = AtomicBool::new(false);

/// Plazo para que las JVM salgan tras pedir su cierre antes de cerrar el launcher de todos modos.
const PLAZO_CIERRE_JUEGO: Duration = Duration::from_secs(8);

/// Cierre de la ventana principal con partidas en marcha: no se cierra de golpe ni se mata el juego sin avisar.
/// Se cancela el cierre, se pregunta con un diálogo nativo (sin bloquear el hilo de eventos: la respuesta llega por
/// callback) y se cierra después. Sí: se cierran las partidas con el mismo mecanismo que `k_launcher_kill` y se espera
/// a que salgan; No: el launcher sale dejando el juego abierto (la próxima sesión lo detecta como huérfano).
fn al_cerrar_ventana(window: &tauri::Window, event: &tauri::WindowEvent) {
    let tauri::WindowEvent::CloseRequested { api, .. } = event else { return };
    if window.label() != "main" || !cmd_instances::has_active_sessions() {
        return;
    }
    api.prevent_close();
    if PREGUNTA_CIERRE_ABIERTA.swap(true, Ordering::SeqCst) {
        return;
    }
    let ventana = window.clone();
    window
        .dialog()
        .message("Minecraft sigue abierto. ¿Cerrar también el juego?")
        .title("Kindyr Launcher")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::YesNo)
        .show(move |cerrar_juego| {
            tauri::async_runtime::spawn(async move {
                if cerrar_juego {
                    cmd_instances::kill_all_sessions_and_wait(PLAZO_CIERRE_JUEGO).await;
                }
                PREGUNTA_CIERRE_ABIERTA.store(false, Ordering::SeqCst);
                let _ = ventana.destroy();
            });
        });
}

/// Aviso nativo sin plugin ni ventana (para cuando ni siquiera se pudo construir la aplicación).
#[cfg(windows)]
fn mostrar_error_fatal(texto: &str) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(ventana: *mut core::ffi::c_void, texto: *const u16, titulo: *const u16, tipo: u32) -> i32;
    }
    const MB_OK_ICONERROR: u32 = 0x10;
    let ancho = |s: &str| std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (texto, titulo) = (ancho(texto), ancho("Kindyr Launcher"));
    // SAFETY: ambos buffers terminan en NUL y viven hasta que vuelve la llamada.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), texto.as_ptr(), titulo.as_ptr(), MB_OK_ICONERROR);
    }
}

#[cfg(not(windows))]
fn mostrar_error_fatal(texto: &str) {
    eprintln!("{texto}");
}

/// ¿Es una URL de la propia aplicación? (`tauri://localhost`, o `http(s)://tauri.localhost` en Windows).
fn es_url_de_la_app(url: &tauri::Url) -> bool {
    url.scheme() == "tauri" || (matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost"))
}

/// Abre en el navegador del sistema una URL https permitida (misma validación que `k_open_external`); el resto se ignora.
fn abrir_en_navegador(url: &str) {
    if cmd_base::validate_external_url(url).is_ok() {
        let _ = cmd_base::spawn_open(url, true);
    }
}

/// Crea la ventana principal desde su configuración (con `"create": false` en tauri.conf.json), sin permitir
/// que abra ventanas nuevas ni que navegue fuera de la aplicación: los enlaces https permitidos van al navegador
/// del sistema y todo lo demás se bloquea.
fn crear_ventana_principal(app: &tauri::App) -> Result<(), String> {
    use tauri::webview::NewWindowResponse;
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .ok_or_else(|| "Falta la ventana principal en tauri.conf.json.".to_string())?;
    let ventana = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)
        .map_err(|e| format!("No se pudo preparar la ventana principal:\n{e}"))?;
    // La interfaz oculta lo que no existe en la Store (actualizador propio y selector de GPU).
    #[cfg(feature = "store")]
    let ventana = ventana.initialization_script("window.__KINDYR_STORE__ = true;");
    ventana
        .on_navigation(|url| {
            if es_url_de_la_app(url) {
                return true;
            }
            abrir_en_navegador(url.as_str());
            false
        })
        .on_new_window(|url, _features| {
            abrir_en_navegador(url.as_str());
            NewWindowResponse::Deny
        })
        .build()
        .map_err(|e| format!("No se pudo crear la ventana principal:\n{e}"))?;
    Ok(())
}

/// Ajustes de entorno de WebKitGTK que hay que fijar antes de crear la ventana (decisión pura, comprobable
/// en cualquier sistema): con el controlador propietario de NVIDIA, WebKitGTK suele dejar la ventana en blanco
/// o cerrarse con "EGL_BAD_PARAMETER" / "Could not create GBM EGL display" al usar el renderizador DMABUF;
/// `WEBKIT_DISABLE_DMABUF_RENDERER=1` lo evita. Solo se fija si la persona no lo definió ya, y
/// `KINDYR_NO_WEBKIT_WORKAROUND` (cualquier valor) desactiva todo el apaño.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn ajustes_webkit(get: &dyn Fn(&str) -> Option<String>, nvidia: bool) -> Vec<(&'static str, &'static str)> {
    if get("KINDYR_NO_WEBKIT_WORKAROUND").is_some() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if nvidia && get("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        out.push(("WEBKIT_DISABLE_DMABUF_RENDERER", "1"));
    }
    out
}

/// Aplica `ajustes_webkit` en Linux. Debe llamarse al principio de `main`, antes de que haya más hilos
/// (modificar el entorno no es seguro con otros hilos leyéndolo).
#[cfg(target_os = "linux")]
fn aplicar_ajustes_webkit() {
    let nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists() || std::path::Path::new("/sys/module/nvidia").exists();
    for (k, v) in ajustes_webkit(&|k| std::env::var(k).ok(), nvidia) {
        std::env::set_var(k, v);
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    aplicar_ajustes_webkit();
    mark("process-start");
    // La instancia única va primero: el segundo arranque debe salir antes de tocar nada.
    // Con PROTO_ROOT (pruebas con raíces aisladas) no se usa la instancia única global, que se
    // identifica por el identifier y bloquearía cualquier otra copia del sistema; el candado de la
    // raíz (`adquirir_candado_raiz`) sigue impidiendo que dos procesos compartan la misma carpeta.
    let builder = tauri::Builder::default();
    let builder = if std::env::var_os("PROTO_ROOT").is_none() {
        builder.plugin(tauri_plugin_single_instance::init(enfocar_ventana))
    } else {
        builder
    };
    let builder = builder.plugin(tauri_plugin_dialog::init()).on_page_load(splash::on_page_load).on_window_event(al_cerrar_ventana);
    #[cfg(feature = "updater")]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(PendingUpdate(Mutex::new(None)))
        .manage(CheckedUpdate::default());
    let app = builder
        .setup(|app| {
            let handle = app.handle().clone();
            // Cualquier fallo de arranque se muestra con un diálogo nativo y sale con código 1 (sin consola no habría aviso).
            if let Err(motivo) = iniciar(app) {
                fallo_de_arranque(&handle, motivo);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ui_mark, java_list, update_check, update_enqueue, pack_install,
            cf_available, cf_install, cf_pack_install, mods_check_updates, mods_apply_updates,
            accounts_list, account_remove, account_set_active, account_login,
            // Comandos k_* de los adaptadores de la interfaz de Kindyr
            cmd_accounts::k_skin_save_local, cmd_accounts::k_skin_lookup_profile, cmd_accounts::k_skin_apply_online, cmd_accounts::k_java_detect, cmd_accounts::k_java_install, cmd_accounts::k_java_browse, cmd_accounts::k_java_set_path,
            cmd_base::k_settings_get, cmd_base::k_settings_save, cmd_base::k_gpu_list, cmd_base::k_app_version, cmd_base::k_open_external, cmd_base::k_open_data_root,
            cmd_base::k_storage_info, cmd_base::k_background_get, cmd_base::k_background_pick, cmd_base::k_background_clear, cmd_base::k_downloads_dir,
            cmd_base::k_cache_purge, cmd_base::k_background_data, cmd_base::k_background_bytes,
            cmd_content::k_content_list, cmd_content::k_content_toggle, cmd_content::k_content_delete, cmd_content::k_content_upload,
            cmd_content::k_modrinth_discover, cmd_content::k_modrinth_project, cmd_content::k_modrinth_versions, cmd_content::k_modrinth_version,
            cmd_content::k_modrinth_install, cmd_content::k_cf_discover, cmd_content::k_cf_details, cmd_content::k_cf_files,
            cmd_content::k_cf_categories, cmd_content::k_cf_set_key,
            cmd_content::k_cf_restore_key, cmd_content::k_cf_find_twin, cmd_content::k_content_import_pack,
            cmd_content::k_content_export_mrpack, cmd_content::k_content_set_version, cmd_content::k_content_identify,
            cmd_content::k_modrinth_download, cmd_content::k_cf_install_content, cmd_content::k_cf_download,
            cmd_content::k_content_upload_blob, cmd_content::k_content_check_updates, cmd_content::k_content_update,
            cmd_instances::k_instances_list, cmd_instances::k_versions_list, cmd_instances::k_loader_versions, cmd_instances::k_data_root,
            cmd_instances::k_instance_create, cmd_instances::k_instance_rename, cmd_instances::k_instance_duplicate, cmd_instances::k_instance_remove,
            cmd_instances::k_instance_set_icon, cmd_instances::k_instance_icon_bytes, cmd_instances::k_icon_preview_bytes, cmd_instances::k_instance_set_channel, cmd_instances::k_instance_set_launch_opts,
            cmd_instances::k_instance_change_version, cmd_instances::k_instance_repair, cmd_instances::k_instance_fix_mods, cmd_instances::k_instance_unlink_modpack,
            cmd_instances::k_instance_prepare, cmd_instances::k_prepare_status, cmd_instances::k_launcher_launch, cmd_instances::k_launcher_kill,
            cmd_instances::k_launcher_status, cmd_instances::k_instance_open_folder, cmd_instances::k_instance_open_target,
            cmd_instances::k_instance_read_console, cmd_instances::k_instance_read_minecraft_log,
            cmd_instances::k_instance_details, cmd_instances::k_orphan_status, cmd_instances::k_orphan_kill,
            cmd_external::k_external_detect, cmd_external::k_external_list, cmd_external::k_external_check_dir,
            cmd_external::k_external_import, cmd_external::k_external_import_cancel,
            // Actualizador (cmd_updater.rs): historial de versiones
            cmd_updater::k_updater_previous_versions,
            // Avisos de recuperación al arrancar (cmd_notices.rs)
            cmd_notices::k_recovery_notices,
            // Discord Rich Presence (cmd_discord.rs)
            cmd_discord::k_discord_state, cmd_discord::k_discord_set_activity, cmd_discord::k_discord_clear
        ])
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            mostrar_error_fatal(&format!("No se pudo iniciar Kindyr Launcher:\n\n{e}"));
            std::process::exit(1);
        }
    };
    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            cmd_discord::shutdown();
            install_pending_update(handle);
        }
    });
}

#[cfg(test)]
mod webkit_tests {
    use super::ajustes_webkit;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k: &str| m.get(k).cloned()
    }

    #[test]
    fn con_nvidia_desactiva_dmabuf() {
        assert_eq!(ajustes_webkit(&env(&[]), true), vec![("WEBKIT_DISABLE_DMABUF_RENDERER", "1")]);
    }

    #[test]
    fn sin_nvidia_no_toca_nada() {
        assert!(ajustes_webkit(&env(&[]), false).is_empty());
    }

    #[test]
    fn respeta_el_valor_del_usuario_y_la_variable_de_desactivacion() {
        assert!(ajustes_webkit(&env(&[("WEBKIT_DISABLE_DMABUF_RENDERER", "0")]), true).is_empty());
        assert!(ajustes_webkit(&env(&[("KINDYR_NO_WEBKIT_WORKAROUND", "1")]), true).is_empty());
    }
}

#[cfg(test)]
mod config_tests {
    use serde_json::Value;

    fn conf() -> Value {
        serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json válido")
    }

    /// Con el valor por defecto (true), Tauri se queda con los archivos soltados y en Windows el arrastre HTML5
    /// de la interfaz (mods en el hub de contenido, skins) no recibe nada.
    #[test]
    fn la_ventana_principal_deja_el_arrastre_a_la_interfaz() {
        let c = conf();
        let main = c["app"]["windows"].as_array().unwrap().iter().find(|w| w["label"] == "main").expect("ventana main");
        assert_eq!(main["dragDropEnabled"], Value::Bool(false));
    }

    /// `releases/latest` de GitHub nunca apunta a una pre-release, y las betas se publican así. El primer endpoint
    /// es el canal fijo que mantiene `.github/workflows/publish-update.yml`.
    #[test]
    fn el_updater_consulta_primero_el_canal_fijo() {
        let c = conf();
        let eps = c["plugins"]["updater"]["endpoints"].as_array().unwrap();
        assert_eq!(eps[0], "https://github.com/iDontrixss/KindyrLauncher/releases/download/updater/latest.json");
        assert!(eps.iter().all(|e| e.as_str().unwrap().starts_with("https://github.com/iDontrixss/KindyrLauncher/")));
    }
}

#[cfg(test)]
mod estado_tests {
    use super::*;

    fn state() -> AppState {
        let dir = std::env::temp_dir().join(format!("kp-est-state-{}", std::process::id()));
        AppState { core: Arc::new(Core::new(dir, None, 2).expect("core")), running: OpSlot::default() }
    }

    #[test]
    fn releaser_solo_libera_la_operacion_propia() {
        let st = state();
        let juego = st.begin().expect("primera operacion");
        assert!(st.begin().is_err(), "una a la vez");
        // El juego suelta la operacion al arrancar la JVM: otra operacion (instalar un mod) puede entrar.
        let suelta_juego = juego.releaser();
        suelta_juego();
        let instalacion = st.begin().expect("la instalacion entra mientras se juega");
        // Al cerrarse el juego no debe liberar la operacion ajena (ni al llamar otra vez, ni al soltar la guardia).
        suelta_juego();
        assert!(st.begin().is_err(), "la instalacion sigue en curso");
        drop(juego);
        assert!(st.begin().is_err(), "soltar la guardia del juego tampoco toca la ajena");
        drop(instalacion);
        assert!(st.begin().is_ok());
    }
}

#[cfg(test)]
mod guardia_tests {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    #[test]
    fn la_guardia_libera_al_soltarse() {
        let slot = OpSlot::default();
        let guardia = slot.begin().expect("primera");
        assert!(slot.begin().is_err());
        drop(guardia);
        assert!(slot.begin().is_ok());
    }

    #[test]
    fn un_return_temprano_libera() {
        fn operacion(slot: &OpSlot) -> Result<(), KpError> {
            let _op = slot.begin()?;
            Err(KpError::new(ErrorCode::Unknown, "falla a mitad"))
        }
        let slot = OpSlot::default();
        assert!(operacion(&slot).is_err());
        assert!(slot.begin().is_ok(), "el `?` temprano no deja la operacion tomada");
    }

    #[test]
    fn un_panico_libera_la_operacion() {
        let slot = OpSlot::default();
        let resultado = catch_unwind(AssertUnwindSafe(|| {
            let _op = slot.begin().expect("toma");
            panic!("pánico simulado dentro de la operacion");
        }));
        assert!(resultado.is_err());
        assert!(slot.begin().is_ok(), "tras el pánico la casilla vuelve a estar libre");
    }

    #[test]
    fn un_panico_con_el_candado_tomado_no_envenena_la_casilla() {
        let slot = OpSlot::default();
        let interior = slot.0.clone();
        let _ = std::thread::spawn(move || {
            let _candado = interior.lock().unwrap();
            panic!("pánico con el candado tomado");
        })
        .join();
        assert!(slot.begin().is_ok(), "la casilla sigue usable aunque el mutex esté envenenado");
    }

    #[test]
    fn la_guardia_se_comporta_como_el_token() {
        let slot = OpSlot::default();
        let guardia = slot.begin().expect("toma");
        let token: &CancelToken = &guardia;
        assert!(token.same(guardia.token()));
        let copia = guardia.token().clone();
        guardia.token().cancel();
        assert!(copia.check().is_err(), "cancelar la guardia cancela el token compartido");
    }
}

#[cfg(test)]
mod navegacion_tests {
    use super::es_url_de_la_app;

    fn url(s: &str) -> tauri::Url {
        tauri::Url::parse(s).expect("url")
    }

    #[test]
    fn solo_las_urls_de_la_app_navegan_dentro() {
        assert!(es_url_de_la_app(&url("tauri://localhost/index.html")));
        assert!(es_url_de_la_app(&url("http://tauri.localhost/index.html")));
        assert!(es_url_de_la_app(&url("https://tauri.localhost/sections/x.html#a")));
        assert!(!es_url_de_la_app(&url("https://modrinth.com/mod/sodium")));
        assert!(!es_url_de_la_app(&url("https://tauri.localhost.evil.example/")));
        assert!(!es_url_de_la_app(&url("https://evil.example/tauri.localhost")));
        assert!(!es_url_de_la_app(&url("http://localhost/")));
        assert!(!es_url_de_la_app(&url("file:///C:/Windows/win.ini")));
        assert!(!es_url_de_la_app(&url("blob:http://tauri.localhost/1234")));
        assert!(!es_url_de_la_app(&url("data:text/html,hola")));
    }
}
