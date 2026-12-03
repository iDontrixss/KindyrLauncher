// Comandos de skins y Java para la interfaz (`window.kindyrAPI`, ver app/ui-kindyr/adapter/accounts.js).
// La lógica vive en kp-core (crates/kp-core/src/ext_accounts.rs). Las cuentas usan los comandos de main.rs.
// Los comandos son pub(crate) para que el integrador los registre en el invoke_handler.

use kp_core::kp_java::JavaRuntime;
use kp_core::kp_skins::{SavedSkin, SkinModel};
use kp_core::kp_types::{ErrorCode, KpError};
use tauri::{AppHandle, State};

use crate::{AppState, TauriSink};

/// Majors que ofrece la interfaz (igual que `JAVA_MAJORS` de Electron).
const JAVA_MAJORS: [u32; 4] = [25, 21, 17, 8];

fn check_major(major: u32) -> Result<u32, KpError> {
    if JAVA_MAJORS.contains(&major) {
        Ok(major)
    } else {
        Err(KpError::new(ErrorCode::Unknown, "Version de Java invalida."))
    }
}

/// Guarda una skin en la biblioteca local. `skin_bytes` es el PNG; si no llega, se descarga `skin_url`.
#[tauri::command]
pub(crate) async fn k_skin_save_local(
    state: State<'_, AppState>,
    skin_url: String,
    skin_name: String,
    skin_bytes: Option<Vec<u8>>,
) -> Result<SavedSkin, KpError> {
    state.core.skin_save_local(&skin_url, &skin_name, skin_bytes.as_deref()).await
}

/// Busca el perfil de Minecraft por nombre de usuario (3-16, `[A-Za-z0-9_]`). Devuelve `{ id, name }`.
#[tauri::command]
pub(crate) async fn k_skin_lookup_profile(
    state: State<'_, AppState>,
    username: String,
) -> Result<kp_core::kp_skins::ProfileLookup, KpError> {
    state.core.skin_lookup_profile(&username).await
}

/// Aplica una skin a la cuenta activa. `model`: "classic" o "slim". Sin `skin_bytes`, descarga `skin_url`.
#[tauri::command]
pub(crate) async fn k_skin_apply_online(
    state: State<'_, AppState>,
    skin_url: String,
    model: String,
    skin_bytes: Option<Vec<u8>>,
) -> Result<(), KpError> {
    state.core.skin_apply_online(&skin_url, SkinModel::from_label(&model), skin_bytes.as_deref()).await
}

/// Runtime de Java detectado para el major pedido (sin descargar).
#[tauri::command]
pub(crate) async fn k_java_detect(state: State<'_, AppState>, major: u32) -> Result<JavaRuntime, KpError> {
    let major = check_major(major)?;
    let core = state.core.clone();
    match tauri::async_runtime::spawn_blocking(move || core.java_for_major(major)).await {
        Ok(result) => result,
        Err(e) => Err(KpError::new(ErrorCode::Unknown, e.to_string())),
    }
}

/// Runtime de Java del major pedido; si no hay ninguno, descarga uno gestionado (operación cancelable).
#[tauri::command]
pub(crate) async fn k_java_install(app: AppHandle, state: State<'_, AppState>, major: u32) -> Result<JavaRuntime, KpError> {
    let major = check_major(major)?;
    let cancel = state.begin()?;
    state.core.java_install(major, &TauriSink(app), &cancel).await
}

// ---------- Java elegido por el usuario (KL-05) ----------
// Una ruta global solo se acepta si es de procedencia confiable: runtime gestionado, binario ya aprobado,
// carpeta elegida en el diálogo nativo (k_java_browse) o confirmada por el usuario en un diálogo nativo.
// La interfaz no puede aprobar nada por sí sola. Los diálogos se serializan, como en Electron.

static JAVA_APPROVAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Diálogo nativo de confirmación para ejecutar un Java que no es de procedencia confiable.
fn confirm_java(app: &AppHandle, executable: &str) -> bool {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    app.dialog()
        .message(format!(
            "{executable}\n\nAutorízalo solo si tú instalaste este Java. Kindyr ejecutará este archivo al iniciar el juego."
        ))
        .title("Autorizar Java")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Autorizar".into(), "Cancelar".into()))
        .blocking_show()
}

/// JAVA_HOME de un ejecutable `...\bin\java(w).exe` (su abuelo), como lo calcula `java_validate`.
fn executable_home(executable: &std::path::Path) -> std::path::PathBuf {
    executable.parent().and_then(std::path::Path::parent).unwrap_or(executable).to_path_buf()
}

/// Ejecutable de Java que corresponde a una ruta elegida (archivo `java`/`javaw` o carpeta con `bin\java`) y su ruta
/// canónica sin `\\?\` (la clave de las aprobaciones). Misma resolución que `java_validate`, sin ejecutar nada.
/// `None` si la ruta no es local y absoluta o no apunta a un Java.
fn java_candidate(raw: &str) -> Option<(std::path::PathBuf, String)> {
    use std::path::Path;
    let clean = crate::cmd_base::local_abs_path(raw.trim().trim_matches('"').trim()).ok()?;
    let allowed: &[&str] = if cfg!(windows) { &["javaw.exe", "java.exe"] } else { &["java"] };
    let executable = if clean.is_file() {
        let name = clean.file_name()?.to_string_lossy().to_ascii_lowercase();
        allowed.contains(&name.as_str()).then(|| clean.clone())?
    } else {
        let is_bin = clean.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("bin"));
        let home: &Path = if is_bin { clean.parent().unwrap_or(&clean) } else { &clean };
        allowed.iter().map(|n| home.join("bin").join(n)).find(|c| c.is_file())?
    };
    let canonical = std::fs::canonicalize(&executable).ok()?.to_string_lossy().into_owned();
    Some((executable, canonical.strip_prefix(r"\\?\").unwrap_or(&canonical).to_string()))
}

/// Elige con el diálogo nativo la carpeta de un Java. Si es válida, su binario queda aprobado
/// (igual que `settings-browse-java`). Devuelve la carpeta; la interfaz la guarda después con `k_java_set_path`.
#[tauri::command]
pub(crate) async fn k_java_browse(app: AppHandle, state: State<'_, AppState>) -> Result<serde_json::Value, KpError> {
    use tauri_plugin_dialog::DialogExt;
    let _queue = JAVA_APPROVAL.lock().await;
    let core = state.core.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || -> Result<Option<String>, KpError> {
        let Some(picked) = app.dialog().file().set_title("Seleccionar carpeta de Java").blocking_pick_folder() else {
            return Ok(None);
        };
        let dir = picked
            .into_path()
            .map_err(|e| KpError::new(ErrorCode::Io, "No se pudo leer la carpeta elegida.").with_detail(e.to_string()))?;
        let text = dir.display().to_string();
        let not_found = || KpError::new(ErrorCode::InvalidMetadata, format!("No se encontro un runtime Java compatible con {} en esa carpeta.", std::env::consts::OS));
        let validated = match core.java_validate(&text, None) {
            Ok(v) => v,
            // Carpeta elegida en el diálogo nativo (procedencia confiable) con un Java sin `release`: `java_validate` no
            // lo ejecuta mientras no esté aprobado, así que se aprueba primero y se valida después.
            Err(_) => {
                let (executable, canonical) = java_candidate(&text).ok_or_else(not_found)?;
                if core.java_is_trusted(&canonical)? || executable_home(&executable).join("release").is_file() {
                    return Err(not_found());
                }
                core.java_approve(&canonical)?;
                core.java_validate(&text, None).map_err(|_| not_found())?
            }
        };
        core.java_approve(&validated.canonical)?;
        Ok(Some(validated.home.display().to_string()))
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))??;
    Ok(match outcome {
        Some(home) => serde_json::json!({ "ok": true, "path": home }),
        None => serde_json::json!({ "ok": false, "cancelled": true }),
    })
}

/// Guarda (o quita, con ruta vacía) la carpeta de Java de un major. Una ruta no confiable pide confirmación
/// en un diálogo nativo; si se rechaza, no se guarda nada (igual que `settings-set-java-path`).
#[tauri::command]
pub(crate) async fn k_java_set_path(app: AppHandle, state: State<'_, AppState>, major: u32, path: String) -> Result<serde_json::Value, KpError> {
    let major = check_major(major)?;
    let clean = path.trim().to_string();
    let core = state.core.clone();
    if clean.is_empty() {
        core.java_set_home(major, "")?;
        return Ok(serde_json::json!({ "ok": true, "path": "", "valid": false }));
    }
    let _queue = JAVA_APPROVAL.lock().await;
    let saved = tauri::async_runtime::spawn_blocking(move || -> Result<Option<String>, KpError> {
        let validated = match core.java_validate(&clean, Some(major)) {
            Ok(v) => v,
            // Un Java sin archivo `release` y sin aprobar no se puede comprobar sin ejecutarlo (`java_validate` no lo
            // ejecuta): se pide confirmación nativa, se aprueba y entonces se valida (ya es confiable).
            Err(e) => {
                let Some((executable, canonical)) = java_candidate(&clean) else { return Err(e) };
                if core.java_is_trusted(&canonical)? || executable_home(&executable).join("release").is_file() {
                    return Err(e);
                }
                if !confirm_java(&app, &executable.display().to_string()) {
                    return Ok(None);
                }
                core.java_approve(&canonical)?;
                core.java_validate(&clean, Some(major))?
            }
        };
        if !core.java_is_trusted(&validated.canonical)? {
            if !confirm_java(&app, &validated.executable.display().to_string()) {
                return Ok(None);
            }
            core.java_approve(&validated.canonical)?;
        }
        let home = validated.home.display().to_string();
        core.java_set_home(major, &home)?;
        Ok(Some(home))
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))??;
    Ok(match saved {
        Some(home) => serde_json::json!({ "ok": true, "path": home, "valid": true }),
        None => serde_json::json!({ "ok": false, "cancelled": true, "error": "Ruta de Java no autorizada." }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_candidate_resuelve_carpeta_y_ejecutable_sin_ejecutar_nada() {
        let home = std::env::temp_dir().join(format!("kp-javacand-{}", std::process::id()));
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        let exe_name = if cfg!(windows) { "java.exe" } else { "java" };
        let exe = bin.join(exe_name);
        std::fs::write(&exe, b"no es un ejecutable").expect("exe");
        for entrada in [home.clone(), bin.clone(), exe.clone()] {
            let (found, canonical) = java_candidate(&entrada.display().to_string()).expect("candidato");
            assert!(found.ends_with(std::path::Path::new("bin").join(exe_name)), "{found:?}");
            assert!(!canonical.starts_with("//") && !canonical.contains("?"), "{canonical}");
            assert_eq!(executable_home(&found), home);
        }
        // No es un ejecutable de Java ni existe: sin candidato.
        let otro = home.join("otro.txt");
        std::fs::write(&otro, b"x").expect("otro");
        assert!(java_candidate(&otro.display().to_string()).is_none());
        assert!(java_candidate(&home.join("no-existe").display().to_string()).is_none());
        assert!(java_candidate("relativa").is_none());
        let _ = std::fs::remove_dir_all(&home);
    }
}
