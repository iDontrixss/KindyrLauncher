// Importación desde otros launchers para la interfaz de Kindyr (adaptador app\ui-kindyr\adapter\external.js).
// Espejo de external-launchers/ipc.js: los fallos vuelven como { ok: false, error } igual que en Electron.
// Progreso: evento "external-import-progress" con { importId, stage, doneBytes, totalBytes, current }, como mucho
// uno cada 100 ms (el primero, los cambios de etapa y el final siempre salen).
// Estado: lista de importaciones en curso (id -> token de cancelación), sin usar el slot `running` de AppState.
// Las rutas que llegan de la interfaz (`root_override`, `game_dir`, comprobación de carpeta) pasan por
// `local_abs_path`: sin rutas de red (UNC) ni de dispositivo.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use kp_core::ext_external::ExternalImportRequest;
use kp_core::kp_instance::external::{valid_dir, ExternalIcon, ExternalProgress, ImportSelection, LauncherInfo};
use kp_core::kp_types::{CancelToken, ErrorCode};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, State};

use crate::cmd_base::{blocking, local_abs_path};
use crate::AppState;

/// Importaciones en curso: (id, token).
static IMPORTS: Mutex<Vec<(String, CancelToken)>> = Mutex::new(Vec::new());

/// Separación mínima entre dos eventos de progreso de la copia.
const PROGRESS_MIN_GAP: Duration = Duration::from_millis(100);

fn imports() -> MutexGuard<'static, Vec<(String, CancelToken)>> {
    IMPORTS.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ImportPayload {
    import_id: String,
    launcher_id: String,
    game_dir: String,
    name: String,
    minecraft_version: String,
    loader: String,
    loader_version: Option<String>,
    selection: Option<Value>,
    /// Icono que ofreció el listado (`{ file }` o `{ dataUri }`), devuelto tal cual.
    icon: Option<Value>,
}

/// Icono que la interfaz devuelve tal como lo ofreció el listado. Una ruta debe ser local y absoluta, como `game_dir`
/// (el núcleo vuelve a comprobarla y a mirar la cabecera de la imagen). Lo que no se entienda se ignora: un icono
/// nunca impide importar.
fn parse_icon(raw: Option<Value>) -> Option<ExternalIcon> {
    match serde_json::from_value::<ExternalIcon>(raw?).ok()? {
        ExternalIcon::File(path) => local_abs_path(&path).ok().map(|p| ExternalIcon::File(p.to_string_lossy().into_owned())),
        data @ ExternalIcon::DataUri(_) => Some(data),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CancelPayload {
    import_id: String,
}

/// `^[A-Za-z0-9_-]{1,64}$`
fn valid_import_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Importación registrada en `IMPORTS`: al soltarse (fin, error, cancelación o pánico) se da de baja sola.
struct ImportGuard(String);

impl Drop for ImportGuard {
    fn drop(&mut self) {
        imports().retain(|(k, _)| k.as_str() != self.0);
    }
}

/// Registra la importación; `None` si ese id ya está en curso.
fn register(id: &str, token: &CancelToken) -> Option<ImportGuard> {
    let mut list = imports();
    if list.iter().any(|(k, _)| k.as_str() == id) {
        return None;
    }
    list.push((id.to_string(), token.clone()));
    Some(ImportGuard(id.to_string()))
}

/// Limita la frecuencia de los eventos de progreso: uno cada `min` como máximo. Salen siempre los que no son de
/// copia (cambio de etapa, `done`) y el que completa los bytes, así que el último nunca se pierde.
struct ProgressThrottle {
    last: Mutex<Option<Instant>>,
    min: Duration,
}

impl ProgressThrottle {
    fn new(min: Duration) -> Self {
        Self { last: Mutex::new(None), min }
    }

    fn allow(&self, p: &ExternalProgress) -> bool {
        let always = p.stage != "copying" || (p.total_bytes > 0 && p.done_bytes >= p.total_bytes);
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let due = last.is_none_or(|t| now.duration_since(t) >= self.min);
        if always || due {
            *last = Some(now);
            true
        } else {
            false
        }
    }
}

/// Launchers soportados con sus raíces candidatas.
#[tauri::command]
pub(crate) async fn k_external_detect(state: State<'_, AppState>) -> Result<Vec<LauncherInfo>, kp_core::kp_types::KpError> {
    let core = state.core.clone();
    blocking(move || Ok(core.external_detect())).await
}

/// `{ ok, root, instances, error }` como `external-list`. Recorre las carpetas del launcher: va en un hilo bloqueante.
/// `root_override` (si viene) debe ser una ruta local absoluta.
#[tauri::command]
pub(crate) async fn k_external_list(state: State<'_, AppState>, launcher_id: String, root_override: Option<String>) -> Result<Value, kp_core::kp_types::KpError> {
    let root_override = match root_override.filter(|r| !r.trim().is_empty()) {
        None => None,
        Some(raw) => match local_abs_path(&raw) {
            Ok(path) => Some(path.to_string_lossy().into_owned()),
            Err(e) => return Ok(json!({ "ok": false, "root": null, "instances": [], "error": e.message })),
        },
    };
    let core = state.core.clone();
    blocking(move || {
        let listing = core.external_scan(&launcher_id, root_override.as_deref());
        Ok(json!({
            "ok": listing.error.is_none(),
            "root": listing.root,
            "instances": listing.instances,
            "error": listing.error,
        }))
    })
    .await
}

/// Comprueba que la carpeta elegida en el diálogo es local, absoluta y existe. `metadata` sobre una unidad de red
/// caída puede tardar: va en un hilo bloqueante y las rutas de red se rechazan antes de tocar el disco.
#[tauri::command]
pub(crate) async fn k_external_check_dir(path: String) -> Result<bool, kp_core::kp_types::KpError> {
    let Ok(local) = local_abs_path(&path) else {
        return Ok(false);
    };
    blocking(move || Ok(valid_dir(&local.to_string_lossy()).is_some())).await
}

/// Copia la carpeta de juego de otro launcher. Devuelve `{ ok: true, ... }`, `{ ok: false, cancelled: true }`
/// o `{ ok: false, error }`; nunca falla como error de comando, igual que en Electron.
#[tauri::command]
pub(crate) async fn k_external_import(app: AppHandle, state: State<'_, AppState>, payload: ImportPayload) -> Result<Value, kp_core::kp_types::KpError> {
    let id = payload.import_id.trim().to_string();
    if !valid_import_id(&id) {
        return Ok(json!({ "ok": false, "error": "Datos de importación no válidos." }));
    }
    // La carpeta de juego viene de la interfaz: solo se acepta una ruta local absoluta.
    let Ok(game_dir) = local_abs_path(&payload.game_dir) else {
        return Ok(json!({ "ok": false, "error": "Datos de importación no válidos." }));
    };
    let token = CancelToken::new();
    let Some(_registered) = register(&id, &token) else {
        return Ok(json!({ "ok": false, "error": "Importación ya en curso." }));
    };
    let req = ExternalImportRequest {
        launcher_id: payload.launcher_id,
        game_dir: game_dir.to_string_lossy().into_owned(),
        name: payload.name,
        minecraft_version: payload.minecraft_version,
        loader: payload.loader,
        loader_version: payload.loader_version,
        selection: ImportSelection::from_json(payload.selection.as_ref()),
        icon: parse_icon(payload.icon),
    };
    let emitter = app.clone();
    let import_id = id.clone();
    let throttle = ProgressThrottle::new(PROGRESS_MIN_GAP);
    let progress = move |p: ExternalProgress| {
        if !throttle.allow(&p) {
            return;
        }
        if let Ok(mut v) = serde_json::to_value(&p) {
            if let Some(o) = v.as_object_mut() {
                o.insert("importId".into(), json!(import_id));
            }
            let _ = emitter.emit("external-import-progress", v);
        }
    };
    let result = state.core.external_import(&req, &progress, &token).await;
    Ok(match result {
        Ok(done) => json!({
            "ok": true,
            "instanceId": done.instance_id,
            "name": done.name,
            "destDir": done.dest_dir,
            "minecraftRoot": done.minecraft_root,
            "copiedBytes": done.copied_bytes,
        }),
        Err(e) if e.code == ErrorCode::Cancelled => json!({ "ok": false, "cancelled": true, "error": "Importación cancelada." }),
        Err(e) => json!({ "ok": false, "error": e.message }),
    })
}

/// Cancela una importación en curso por su id.
#[tauri::command]
pub(crate) fn k_external_import_cancel(payload: CancelPayload) -> Value {
    let id = payload.import_id.trim().to_string();
    let token = imports().iter().find(|(k, _)| k.as_str() == id).map(|(_, t)| t.clone());
    match token {
        Some(t) => {
            t.cancel();
            json!({ "ok": true })
        }
        None => json!({ "ok": false, "error": "Importación no encontrada." }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    fn progress(stage: &str, done: u64, total: u64) -> ExternalProgress {
        ExternalProgress { stage: stage.into(), done_bytes: done, total_bytes: total, current: String::new() }
    }

    #[test]
    fn el_registro_rechaza_el_id_repetido_y_se_libera_al_soltar() {
        let token = CancelToken::new();
        let guardia = register("test-reg-1", &token).expect("primera");
        assert!(register("test-reg-1", &token).is_none(), "mismo id: ya en curso");
        assert!(register("test-reg-2", &token).is_some(), "otro id: entra (la guardia temporal se suelta enseguida)");
        drop(guardia);
        assert!(register("test-reg-1", &token).is_some(), "tras soltar vuelve a estar libre");
    }

    #[test]
    fn un_panico_da_de_baja_la_importacion() {
        let token = CancelToken::new();
        let resultado = catch_unwind(AssertUnwindSafe(|| {
            let _guardia = register("test-panico", &token).expect("registro");
            panic!("pánico simulado durante la importación");
        }));
        assert!(resultado.is_err());
        assert!(register("test-panico", &token).is_some(), "el id queda libre tras el pánico");
    }

    #[test]
    fn el_mutex_envenenado_no_rompe_los_comandos() {
        let _ = std::thread::spawn(|| {
            let _candado = IMPORTS.lock().unwrap();
            panic!("pánico con IMPORTS tomado");
        })
        .join();
        let token = CancelToken::new();
        assert!(register("test-envenenado", &token).is_some());
        assert_eq!(k_external_import_cancel(CancelPayload { import_id: "no-existe".into() })["ok"], json!(false));
    }

    #[test]
    fn el_progreso_se_limita_pero_el_ultimo_siempre_sale() {
        let t = ProgressThrottle::new(Duration::from_secs(3600));
        assert!(t.allow(&progress("copying", 0, 100)), "el primero sale");
        assert!(!t.allow(&progress("copying", 10, 100)), "dentro de la ventana no");
        assert!(!t.allow(&progress("copying", 50, 100)));
        assert!(t.allow(&progress("copying", 100, 100)), "el que completa los bytes sale siempre");
        assert!(t.allow(&progress("done", 100, 100)), "la etapa final sale siempre");
        assert!(!t.allow(&progress("copying", 5, 100)));
    }

    #[test]
    fn el_progreso_vuelve_a_salir_tras_la_pausa() {
        let t = ProgressThrottle::new(Duration::from_millis(30));
        assert!(t.allow(&progress("copying", 1, 100)));
        assert!(!t.allow(&progress("copying", 2, 100)));
        std::thread::sleep(Duration::from_millis(60));
        assert!(t.allow(&progress("copying", 3, 100)));
    }

    #[test]
    fn el_icono_de_la_interfaz_solo_se_acepta_si_es_local_o_incrustado() {
        let dir = std::env::temp_dir();
        let ruta = dir.join("icono.png").to_string_lossy().into_owned();
        assert_eq!(parse_icon(Some(json!({ "file": ruta }))), Some(ExternalIcon::File(ruta.clone())), "ruta local absoluta");
        assert_eq!(
            parse_icon(Some(json!({ "dataUri": "data:image/png;base64,AAEC" }))),
            Some(ExternalIcon::DataUri("data:image/png;base64,AAEC".into()))
        );
        // Rutas que no son locales y absolutas, y formas que no son un icono: se ignoran, nunca fallan.
        assert_eq!(parse_icon(Some(json!({ "file": r"\\servidor\recurso\a.png" }))), None, "ruta de red");
        assert_eq!(parse_icon(Some(json!({ "file": "icono.png" }))), None, "ruta relativa");
        assert_eq!(parse_icon(Some(json!({ "fa": "cube", "bg": "#aabbcc" }))), None, "un preset no es un icono de origen");
        assert_eq!(parse_icon(Some(json!("texto suelto"))), None);
        assert_eq!(parse_icon(Some(Value::Null)), None);
        assert_eq!(parse_icon(None), None);
    }

    #[test]
    fn mil_eventos_seguidos_dejan_pasar_muy_pocos() {
        let t = ProgressThrottle::new(Duration::from_secs(3600));
        let pasan = (0..1000u64).filter(|i| t.allow(&progress("copying", *i, 1_000_000))).count();
        assert_eq!(pasan, 1, "solo el primero dentro de una ventana larga");
    }

    #[test]
    fn id_de_importacion_valido() {
        assert!(valid_import_id("abc_DEF-123"));
        assert!(!valid_import_id(""));
        assert!(!valid_import_id("a b"));
        assert!(!valid_import_id(&"a".repeat(65)));
    }
}
