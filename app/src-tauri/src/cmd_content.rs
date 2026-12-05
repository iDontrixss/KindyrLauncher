// Comandos de contenido: mods, packs de recursos, shaders y datapacks de cada instancia, y las
// búsquedas y fichas de Modrinth y CurseForge que usa Descubrir. La lógica vive en kp-core (ext_content).

use kp_core::kp_curseforge::CfCategory;
use kp_core::kp_types::{CancelToken, ErrorCode, KpError};

use serde_json::Value;
use tauri::{AppHandle, State};

use crate::cmd_base::{blocking, local_abs_path, local_abs_path_ext};
use crate::{AppState, TauriJobSink, TauriSink};

#[tauri::command]
pub async fn k_content_list(state: State<'_, AppState>, instance_id: String) -> Result<Vec<Value>, KpError> {
    let core = state.core.clone();
    blocking(move || core.content_list(&instance_id)).await
}

/// Activa o desactiva un contenido (`kind`: mod, resourcepack, shader, datapack). Devuelve el nombre nuevo.
#[tauri::command]
pub async fn k_content_toggle(state: State<'_, AppState>, instance_id: String, kind: String, file: String) -> Result<String, KpError> {
    let core = state.core.clone();
    blocking(move || core.content_toggle(&instance_id, &kind, &file)).await
}

#[tauri::command]
pub async fn k_content_delete(state: State<'_, AppState>, instance_id: String, kind: String, file: String) -> Result<(), KpError> {
    let core = state.core.clone();
    blocking(move || core.content_delete(&instance_id, &kind, &file)).await
}

/// Copia rutas locales a la instancia. Devuelve `{ copied, skipped }`.
#[tauri::command]
pub async fn k_content_upload(state: State<'_, AppState>, instance_id: String, kind_hint: String, paths: Vec<String>) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || core.content_upload(&instance_id, &kind_hint, &paths)).await
}

// ---------- Modrinth ----------

/// Búsqueda para Descubrir. `project_type`: all (por defecto), mod, modpack, resourcepack, shader, datapack o plugin.
#[tauri::command]
pub async fn k_modrinth_discover(
    state: State<'_, AppState>,
    query: String,
    project_type: Option<String>,
    game_version: Option<String>,
    loader: Option<String>,
    category: Option<String>,
    sort: Option<String>,
    offset: Option<u32>,
    limit: Option<u32>,
) -> Result<Value, KpError> {
    state
        .core
        .modrinth_discover(
            &query,
            project_type.as_deref().unwrap_or("all"),
            game_version.as_deref(),
            loader.as_deref().unwrap_or(""),
            category.as_deref(),
            sort.as_deref().unwrap_or("relevance"),
            offset.unwrap_or(0),
            limit.unwrap_or(20),
        )
        .await
}

#[tauri::command]
pub async fn k_modrinth_project(state: State<'_, AppState>, project_id: String) -> Result<Value, KpError> {
    state.core.modrinth_project(&project_id).await
}

#[tauri::command]
pub async fn k_modrinth_versions(
    state: State<'_, AppState>,
    project_id: String,
    game_version: Option<String>,
    loader: Option<String>,
    version_type: Option<String>,
) -> Result<Value, KpError> {
    state
        .core
        .modrinth_versions(&project_id, game_version.as_deref(), loader.as_deref(), version_type.as_deref())
        .await
}

#[tauri::command]
pub async fn k_modrinth_version(state: State<'_, AppState>, version_id: String) -> Result<Value, KpError> {
    state.core.modrinth_version(&version_id).await
}

/// Instala un proyecto de Modrinth en la instancia (la última compatible, o `version_id` si se indica).
/// `kind`: mod (por defecto), resourcepack, shader, datapack o plugin. Devuelve `{ type, path, file, … }`.
/// No toma la operación global: se pueden instalar varios a la vez (el núcleo los coordina por instancia).
/// `job_id` marca los eventos de progreso de esta instalación para la interfaz.
#[tauri::command]
pub async fn k_modrinth_install(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    project_id: String,
    version_id: Option<String>,
    kind: Option<String>,
    game_version: Option<String>,
    version_type: Option<String>,
    job_id: Option<String>,
) -> Result<Value, KpError> {
    let cancel = CancelToken::new();
    state
        .core
        .modrinth_install(
            &instance_id,
            &project_id,
            version_id.as_deref(),
            kind.as_deref(),
            game_version.as_deref(),
            version_type.as_deref(),
            &TauriJobSink::new(app, job_id),
            &cancel,
        )
        .await
}

/// Descarga un archivo de Modrinth a una carpeta local (destino `downloads`). Devuelve `{ type, path, … }`.
#[tauri::command]
pub async fn k_modrinth_download(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    version_id: Option<String>,
    kind: Option<String>,
    game_version: Option<String>,
    loader: Option<String>,
    version_type: Option<String>,
    download_dir: String,
) -> Result<Value, KpError> {
    // Carpeta local y absoluta: sin rutas de red (UNC) ni de dispositivo.
    let download_dir = local_abs_path(&download_dir)?.to_string_lossy().into_owned();
    let cancel = state.begin()?;
    state
        .core
        .modrinth_download(
            &project_id,
            version_id.as_deref(),
            kind.as_deref(),
            game_version.as_deref(),
            loader.as_deref(),
            version_type.as_deref(),
            &download_dir,
            &TauriSink(app),
            &cancel,
        )
        .await
}

/// Instala un archivo de CurseForge de cualquier tipo en la instancia (`file_id` o el más nuevo compatible).
#[tauri::command]
pub async fn k_cf_install_content(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    mod_id: u64,
    file_id: Option<u64>,
    kind: Option<String>,
    game_version: Option<String>,
    job_id: Option<String>,
) -> Result<Value, KpError> {
    // Sin operación global: se pueden instalar varios a la vez (ver `k_modrinth_install`).
    let cancel = CancelToken::new();
    state
        .core
        .cf_install_content(&instance_id, mod_id, file_id, kind.as_deref(), game_version.as_deref(), &TauriJobSink::new(app, job_id), &cancel)
        .await
}

/// Descarga un archivo de CurseForge a una carpeta local (destino `downloads`).
#[tauri::command]
pub async fn k_cf_download(
    app: AppHandle,
    state: State<'_, AppState>,
    mod_id: u64,
    file_id: Option<u64>,
    kind: Option<String>,
    game_version: Option<String>,
    loader: Option<String>,
    download_dir: String,
) -> Result<Value, KpError> {
    // Carpeta local y absoluta: sin rutas de red (UNC) ni de dispositivo.
    let download_dir = local_abs_path(&download_dir)?.to_string_lossy().into_owned();
    let cancel = state.begin()?;
    state
        .core
        .cf_download(mod_id, file_id, kind.as_deref(), game_version.as_deref(), loader.as_deref(), &download_dir, &TauriSink(app), &cancel)
        .await
}

/// Sube un archivo arrastrado sin ruta: el cuerpo de la petición son los bytes en bruto y los datos van en
/// cabeceras (`x-instance-id`, `x-file-name`, ambos con `encodeURIComponent`). Devuelve `{ copied, skipped }`.
/// Los bytes llegan prestados de la petición, así que se copian para llevarlos a un hilo bloqueante.
#[tauri::command]
pub async fn k_content_upload_blob(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> Result<Value, KpError> {
    let header = |name: &str| -> String {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(percent_decode)
            .unwrap_or_default()
    };
    let (instance_id, name) = (header("x-instance-id"), header("x-file-name"));
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "Los bytes del archivo no llegaron en bruto."));
    };
    let bytes = bytes.clone();
    let core = state.core.clone();
    blocking(move || core.content_upload_blob(&instance_id, &name, &bytes)).await
}

/// Decodifica `%XX` (UTF-8); lo que no es una secuencia válida queda tal cual.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(b) = hex {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Contenido con una versión más nueva en Modrinth (cualquier tipo). Devuelve la lista `updates`.
#[tauri::command]
pub async fn k_content_check_updates(state: State<'_, AppState>, instance_id: String) -> Result<Vec<Value>, KpError> {
    state.core.content_updates(&instance_id).await
}

/// Actualiza un contenido de Modrinth a su última versión compatible. Devuelve `{ file, version, loaderUpdated, heldBack, ... }`.
/// Si un mod pide un Fabric/Quilt Loader más nuevo, se sube el loader de la instancia (misma versión de Minecraft) o se
/// instala la última versión del mod que funcione con el loader actual; el loader solo se toca con la instancia parada.
#[tauri::command]
pub async fn k_content_update(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    kind: String,
    file: String,
) -> Result<Value, KpError> {
    let cancel = state.begin()?;
    let allow_loader_change = crate::cmd_instances::ensure_instance_idle(&instance_id).is_ok();
    state.core.content_update_auto(&instance_id, &kind, &file, None, allow_loader_change, &TauriSink(app), &cancel).await
}

// ---------- CurseForge ----------

/// Búsqueda para Descubrir. `class`: all (por defecto) o un tipo; `category_ids`: categorías oficiales.
#[tauri::command]
pub async fn k_cf_discover(
    state: State<'_, AppState>,
    query: String,
    class: Option<String>,
    sort: Option<String>,
    loader: Option<String>,
    game_version: Option<String>,
    category_ids: Option<Vec<u32>>,
    offset: Option<u32>,
    limit: Option<u32>,
) -> Result<Value, KpError> {
    let category_ids = category_ids.unwrap_or_default();
    state
        .core
        .cf_discover(
            &query,
            class.as_deref().filter(|c| *c != "all"),
            sort.as_deref().unwrap_or("relevance"),
            loader.as_deref().unwrap_or(""),
            game_version.as_deref(),
            &category_ids,
            offset.unwrap_or(0),
            limit.unwrap_or(18),
        )
        .await
}

#[tauri::command]
pub async fn k_cf_details(state: State<'_, AppState>, mod_id: u64) -> Result<Value, KpError> {
    state.core.cf_details(mod_id).await
}

#[tauri::command]
pub async fn k_cf_files(state: State<'_, AppState>, mod_id: u64, game_version: Option<String>, loader: Option<String>) -> Result<Value, KpError> {
    state
        .core
        .cf_files(mod_id, game_version.as_deref(), loader.as_deref().unwrap_or(""))
        .await
}

#[tauri::command]
pub async fn k_cf_categories(state: State<'_, AppState>) -> Result<Vec<CfCategory>, KpError> {
    state.core.cf_categories().await
}

/// Guarda la clave de CurseForge cifrada con DPAPI en `settings.json` y la pone en uso.
#[tauri::command]
pub async fn k_cf_set_key(state: State<'_, AppState>, key: String) -> Result<(), KpError> {
    let key = key.trim().to_string();
    let valid = key.len() >= 10 && key.len() <= 256 && !key.chars().any(|c| c.is_whitespace() || c.is_control());
    if !valid {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "API key inválida."));
    }
    let core = state.core.clone();
    blocking(move || core.cf_key_save(&key)).await
}

/// Carga al arrancar la clave de CurseForge guardada en `settings.json`. Devuelve si hay clave cargada.
#[tauri::command]
pub async fn k_cf_restore_key(state: State<'_, AppState>) -> Result<bool, KpError> {
    let core = state.core.clone();
    blocking(move || {
        let restored = core.cf_key_restore()?;
        // Sin clave guardada, "restaurar" descarta la puesta en sesión: vuelve a la de entorno o a la embebida.
        if !restored {
            core.set_curseforge_key(String::new());
        }
        Ok(restored)
    })
    .await
}

/// Busca el gemelo en Modrinth de un proyecto de CurseForge. `kind`: mod, resourcepack, shader, datapack…
#[tauri::command]
pub async fn k_cf_find_twin(state: State<'_, AppState>, slug: String, kind: String, title: String, author: String) -> Result<Value, KpError> {
    state.core.cf_find_twin(&slug, &kind, &title, &author).await
}

// ---------- Modpacks, versiones e identificación ----------

/// Importa un `.mrpack` o un modpack de CurseForge (`.zip`) como instancia nueva.
#[tauri::command]
pub async fn k_content_import_pack(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<Value, KpError> {
    // Archivo local y absoluto, `.mrpack` o `.zip` (modpack de CurseForge): sin rutas de red ni de dispositivo.
    let path = local_abs_path_ext(&path, &["mrpack", "zip"])?;
    let cancel = state.begin()?;
    state.core.import_pack_file(&path, &TauriSink(app), &cancel).await
}

/// Exporta la instancia como `.mrpack` en `dest` (ruta elegida con el diálogo de guardado).
/// Devuelve `{ name, written, skipped: [{ path, reason }] }` (los omitidos se avisan en la interfaz).
#[tauri::command]
pub async fn k_content_export_mrpack(state: State<'_, AppState>, instance_id: String, dest: String) -> Result<Value, KpError> {
    // Destino local y absoluto, con extensión `.mrpack` obligatoria: sin rutas de red ni de dispositivo.
    let dest = local_abs_path_ext(&dest, &["mrpack"])?;
    state.core.content_export_mrpack_report(&instance_id, &dest).await
}

/// Cambia la versión de un mod de Modrinth. Devuelve `{ file, version }`.
#[tauri::command]
pub async fn k_content_set_version(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
    kind: String,
    file: String,
    version_id: String,
) -> Result<Value, KpError> {
    let cancel = state.begin()?;
    state
        .core
        .content_set_version(&instance_id, &kind, &file, &version_id, &TauriSink(app), &cancel)
        .await
}

/// Identifica contenido subido a mano por hash contra Modrinth. Devuelve `{ identified, checked }`.
#[tauri::command]
pub async fn k_content_identify(state: State<'_, AppState>, instance_id: String, limit: Option<u32>) -> Result<Value, KpError> {
    state.core.content_identify(&instance_id, limit.unwrap_or(30)).await
}
