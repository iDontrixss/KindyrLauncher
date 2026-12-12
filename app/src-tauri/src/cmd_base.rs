// Comandos de la capa base (ajustes globales, versión, enlaces y carpetas, fondo de pantalla, descargas).
// Los usa adapter/base.js. Prefijo k_ para distinguirlos de los de main.rs. Los nombres son públicos
// para que el integrador los registre en el invoke_handler.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use tauri::{AppHandle, State};

use kp_core::kp_types::{ErrorCode, KpError};
use kp_core::Core;

use crate::AppState;

/// Ejecuta trabajo bloqueante (E/S de disco, `java -version`, DPAPI) en el pool de bloqueo de Tokio, fuera del
/// hilo de la ventana. Los comandos `fn` síncronos de Tauri 2 corren en el hilo principal: por eso los que hacen
/// E/S se convierten a `async` y pasan por aquí (STB-16). El núcleo (`Arc<Core>`) se clona antes de llamar.
pub(crate) async fn blocking<T, F>(work: F) -> Result<T, KpError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, KpError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))?
}

/// Hosts a los que se permite abrir enlaces, igual que `open-external-url` en Electron (`main/ipc/misc.js`).
const ALLOWED_EXTERNAL_HOSTS: &[&str] = &[
    "modrinth.com",
    "www.modrinth.com",
    "curseforge.com",
    "www.curseforge.com",
    "legacy.curseforge.com",
    "github.com",
    "www.github.com",
    "kindyrlauncher.pages.dev",
];

/// Host de una URL https válida y permitida, o error. Sin `url` como dependencia: validación explícita.
pub(crate) fn validate_external_url(url: &str) -> Result<(), KpError> {
    let invalid = || KpError::new(ErrorCode::InvalidMetadata, "URL inválida.");
    if url.len() > 2048 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(invalid());
    }
    let rest = url.strip_prefix("https://").ok_or_else(invalid)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Sin credenciales ni puerto: `usuario@host` o `host:puerto` no se aceptan.
    if authority.contains('@') || authority.contains(':') {
        return Err(invalid());
    }
    let host = authority.to_ascii_lowercase();
    if ALLOWED_EXTERNAL_HOSTS.contains(&host.as_str()) {
        Ok(())
    } else {
        Err(invalid())
    }
}

/// Ruta absoluta de un ejecutable de Windows a partir de `%SystemRoot%`. No se invoca por nombre: la búsqueda de
/// Rust mira antes el directorio de la aplicación que `System32`, y un `explorer.exe` plantado allí se ejecutaría.
/// `rel` es relativa a `%SystemRoot%` (p. ej. `explorer.exe` o `System32\rundll32.exe`).
#[cfg(windows)]
pub(crate) fn windows_exe(rel: &str) -> PathBuf {
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join(rel)
}

#[cfg(windows)]
pub(crate) fn spawn_open(target: &str, is_url: bool) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = if is_url {
        let mut c = Command::new(windows_exe(r"System32\rundll32.exe"));
        c.arg("url.dll,FileProtocolHandler").arg(target);
        c
    } else {
        let mut c = Command::new(windows_exe("explorer.exe"));
        c.arg(target);
        c
    };
    cmd.creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ())
}

#[cfg(target_os = "macos")]
pub(crate) fn spawn_open(target: &str, _is_url: bool) -> std::io::Result<()> {
    Command::new("open").arg(target).spawn().map(|_| ())
}

/// Programas para abrir una carpeta o un enlace en Linux, por orden de preferencia. `xdg-open` no viene en
/// instalaciones minimas (paquete `xdg-utils`): se prueban `gio open` (glib), `kde-open` y `gnome-open`.
#[cfg(all(unix, not(target_os = "macos")))]
const OPENERS: &[(&str, &[&str])] = &[("xdg-open", &[]), ("gio", &["open"]), ("kde-open", &[]), ("gnome-open", &[])];

/// Lanza el primer abridor disponible a partir de `from`. Devuelve su indice y el proceso hijo.
#[cfg(all(unix, not(target_os = "macos")))]
fn spawn_opener(from: usize, target: &str) -> std::io::Result<(usize, std::process::Child)> {
    let mut last = Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no hay xdg-open, gio, kde-open ni gnome-open"));
    for (i, (program, args)) in OPENERS.iter().enumerate().skip(from) {
        let mut cmd = Command::new(program);
        cmd.args(*args)
            .arg(target)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        // Dentro de un AppImage, el abridor (y el navegador que lance) no hereda las variables del AppRun.
        kp_core::kp_types::child_env::sanitize_command(&mut cmd);
        match cmd.spawn() {
            Ok(child) => return Ok((i, child)),
            Err(e) => last = Err(e),
        }
    }
    last
}

/// Abre `target` con el escritorio. Un hilo recoge al proceso hijo (sin zombis hasta que salga el launcher) y,
/// si el abridor falla enseguida, prueba el siguiente de `OPENERS`. Si sigue vivo pasados unos segundos (un
/// navegador que se queda en primer plano) no se reintenta: solo se espera a que termine.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn spawn_open(target: &str, _is_url: bool) -> std::io::Result<()> {
    const GRACE: std::time::Duration = std::time::Duration::from_secs(10);
    let (first, child) = spawn_opener(0, target)?;
    let target = target.to_string();
    let _ = std::thread::Builder::new().name("kindyr-open".into()).spawn(move || {
        let (mut index, mut child) = (first, child);
        loop {
            let started = std::time::Instant::now();
            let failed = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break !status.success(),
                    Ok(None) if started.elapsed() < GRACE => std::thread::sleep(std::time::Duration::from_millis(100)),
                    // Sigue vivo: se recoge sin reintentar.
                    Ok(None) => {
                        let _ = child.wait();
                        return;
                    }
                    Err(_) => return,
                }
            };
            if !failed {
                return;
            }
            match spawn_opener(index + 1, &target) {
                Ok((i, c)) => (index, child) = (i, c),
                Err(_) => return,
            }
        }
    });
    Ok(())
}

fn open_failed(e: std::io::Error) -> KpError {
    KpError::new(ErrorCode::Io, "No se pudo abrir.").with_detail(e.to_string())
}

/// Carpeta de descargas del usuario (`%USERPROFILE%\Downloads` o `$HOME/Downloads`).
fn user_downloads_dir() -> Result<PathBuf, KpError> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join("Downloads"))
        .ok_or_else(|| KpError::new(ErrorCode::Unknown, "No se encontró la carpeta de descargas."))
}

fn path_str(p: &Path) -> String {
    p.display().to_string()
}

/// Ajustes efectivos (`settings.json` sobre los valores por defecto de Kindyr).
#[tauri::command]
pub(crate) async fn k_settings_get(state: State<'_, AppState>) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || core.settings_get()).await
}

/// Guarda un parcial de ajustes, p. ej. `{ "maxConcurrentDownloads": 4 }` o `{ "discordEnabled": false }`.
#[tauri::command]
pub(crate) async fn k_settings_save(state: State<'_, AppState>, patch: Value) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || core.settings_set(patch)).await
}

/// Nombres de las GPU del equipo (para el ajuste de GPU). Lista vacía si no se pueden consultar.
#[tauri::command]
pub(crate) async fn k_gpu_list() -> Result<Vec<String>, KpError> {
    blocking(|| Ok(kp_core::gpu::list_gpus())).await
}

/// Versión de la aplicación (la de `tauri.conf.json` / Cargo).
#[tauri::command]
pub(crate) fn k_app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Abre un enlace https de Modrinth, CurseForge o GitHub en el navegador.
#[tauri::command]
pub(crate) fn k_open_external(url: String) -> Result<(), KpError> {
    validate_external_url(&url)?;
    spawn_open(&url, true).map_err(open_failed)
}

/// Abre la carpeta de datos de Kindyr en el explorador y devuelve su ruta.
#[tauri::command]
pub(crate) fn k_open_data_root(state: State<'_, AppState>) -> Result<String, KpError> {
    let root = state.core.root.clone();
    std::fs::create_dir_all(&root).map_err(|e| KpError::from_io("No se pudo crear la carpeta de datos", &e))?;
    spawn_open(&path_str(&root), false).map_err(open_failed)?;
    Ok(path_str(&root))
}

/// Bytes de un árbol de carpetas. No sigue enlaces (ni bucles ni salidas del árbol). Es bloqueante:
/// solo se llama desde `spawn_blocking`.
fn dir_bytes(root: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                total += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    total
}

/// Mismo formato que `formatBytes` de Electron (`main/util.js`).
pub(crate) fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".into();
    }
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let decimals = if value >= 10.0 || unit == 0 { 0 } else { 1 };
    format!("{:.*} {}", decimals, value, UNITS[unit])
}

/// Almacenamiento como `getStorageInfo` de Electron: tamaños de instancias, runtime y caché.
/// El recorrido va en un hilo bloqueante, no en el de la interfaz.
#[tauri::command]
pub(crate) async fn k_storage_info(state: State<'_, AppState>) -> Result<Value, KpError> {
    let root = state.core.root.clone();
    let (instances, runtime, cache) = tauri::async_runtime::spawn_blocking(move || {
        (dir_bytes(&root.join("instances")), dir_bytes(&root.join("runtime")), dir_bytes(&root.join("cache")))
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))?;
    let total = instances + runtime + cache;
    Ok(json!({
        "ok": true,
        "dataRoot": path_str(&state.core.root),
        "sizes": { "total": total, "instances": instances, "runtime": runtime, "cache": cache },
        "formatted": {
            "total": format_bytes(total),
            "instances": format_bytes(instances),
            "runtime": format_bytes(runtime),
            "cache": format_bytes(cache)
        }
    }))
}

/// Borra un árbol sin seguir enlaces (los enlaces se quitan tal cual). Profundidad máxima 64, como Electron.
/// Los errores se ignoran: igual que `removeDirTolerant` de Electron.
fn remove_tolerant(path: &Path, depth: u32) {
    if depth > 64 {
        return;
    }
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    let kind = meta.file_type();
    if kind.is_symlink() {
        let _ = fs::remove_file(path).or_else(|_| fs::remove_dir(path));
    } else if kind.is_dir() {
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                remove_tolerant(&entry.path(), depth + 1);
            }
        }
        let _ = fs::remove_dir(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

/// Vacía la caché y `runtime/_extract`, como `settings-purge-cache` de Electron. Las cachés en memoria
/// del núcleo (listas de versiones) no se vacían desde aquí: se renuevan al reiniciar.
#[tauri::command]
pub(crate) async fn k_cache_purge(state: State<'_, AppState>) -> Result<(), KpError> {
    // Toma la operación global: no se borra `cache` ni `runtime\_extract` mientras otra operación descarga o extrae.
    let _op = state.begin()?;
    let root = state.core.root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        remove_tolerant(&root.join("cache"), 0);
        remove_tolerant(&root.join("runtime").join("_extract"), 0);
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))
}

/// Concurrencia de descargas con la que arranca el núcleo: `maxConcurrentDownloads` de settings.json
/// (1..20, por defecto 6). Se lee antes de crear el núcleo, así que un cambio se aplica al reiniciar.
pub(crate) fn download_concurrency(root: &Path) -> usize {
    fs::read_to_string(root.join("settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("maxConcurrentDownloads").and_then(Value::as_f64))
        .filter(|n| n.is_finite() && *n != 0.0)
        .unwrap_or(6.0)
        .clamp(1.0, 20.0)
        .round() as usize
}

/// Firma de cabecera del formato del fondo (no basta con la extensión).
fn has_signature(ext: &str, b: &[u8]) -> bool {
    let at = |off: usize, sig: &[u8]| b.len() >= off + sig.len() && &b[off..off + sig.len()] == sig;
    match ext {
        "png" => at(0, &[0x89, b'P', b'N', b'G']),
        "jpg" | "jpeg" => at(0, &[0xFF, 0xD8, 0xFF]),
        "gif" => at(0, &b"GIF8"[..]),
        "webp" => at(0, &b"RIFF"[..]) && at(8, &b"WEBP"[..]),
        "mp4" | "mov" => at(4, &b"ftyp"[..]) || at(4, &b"moov"[..]) || at(4, &b"mdat"[..]) || at(4, &b"wide"[..]),
        "webm" | "mkv" => at(0, &[0x1A, 0x45, 0xDF, 0xA3]),
        "ogg" => at(0, &b"OggS"[..]),
        "avi" => at(0, &b"RIFF"[..]) && at(8, &b"AVI "[..]),
        _ => false,
    }
}

/// Base64 estándar (sin dependencias extra).
fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Fondo guardado, leído y comprobado (formato admitido, tamaño y firma de cabecera): `(extensión, mime, bytes)`,
/// o `None` si no hay fondo. Bloqueante: solo se llama desde `spawn_blocking`.
/// Límites: 15 MB imagen, 50 MB vídeo.
fn read_background(core: &Core) -> Result<Option<(String, &'static str, Vec<u8>)>, KpError> {
    let Some(path) = core.background_path() else {
        return Ok(None);
    };
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    const IMG: u64 = 15 * 1024 * 1024;
    const VID: u64 = 50 * 1024 * 1024;
    let (mime, limit) = match ext.as_str() {
        "png" => ("image/png", IMG),
        "jpg" | "jpeg" => ("image/jpeg", IMG),
        "webp" => ("image/webp", IMG),
        "gif" => ("image/gif", IMG),
        "mp4" => ("video/mp4", VID),
        "webm" => ("video/webm", VID),
        "ogg" => ("video/ogg", VID),
        "mov" => ("video/quicktime", VID),
        "avi" => ("video/x-msvideo", VID),
        "mkv" => ("video/x-matroska", VID),
        _ => return Err(KpError::new(ErrorCode::InvalidMetadata, "Formato de fondo no admitido.")),
    };
    let meta = fs::metadata(&path).map_err(|e| KpError::from_io("No se pudo leer el fondo", &e))?;
    if !meta.is_file() || meta.len() > limit {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "El fondo no es un archivo válido o supera el tamaño permitido."));
    }
    let bytes = fs::read(&path).map_err(|e| KpError::from_io("No se pudo leer el fondo", &e))?;
    if !has_signature(&ext, &bytes) {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "El archivo de fondo no coincide con su formato."));
    }
    Ok(Some((ext, mime, bytes)))
}

/// Fondo de pantalla como datos: `{ ext, mime, base64 }`, o `null` si no hay. La interfaz lo convierte en
/// un blob local (el protocolo `file:` no carga desde la ventana de Tauri). Límites: 15 MB imagen, 50 MB vídeo.
/// Se conserva por compatibilidad; la interfaz nueva usa `k_background_bytes` (sin base64 ni JSON).
#[tauri::command]
pub(crate) async fn k_background_data(state: State<'_, AppState>) -> Result<Value, KpError> {
    let core = state.core.clone();
    blocking(move || {
        Ok(match read_background(&core)? {
            None => Value::Null,
            Some((ext, mime, bytes)) => json!({ "ext": ext, "mime": mime, "base64": base64_encode(&bytes) }),
        })
    })
    .await
}

/// Fondo de pantalla como bytes crudos (`ArrayBuffer` en la interfaz), con los mismos límites y comprobaciones que
/// `k_background_data`. Cuerpo vacío si no hay fondo. La extensión/ruta se pide con `k_background_get`.
#[tauri::command]
pub(crate) async fn k_background_bytes(state: State<'_, AppState>) -> Result<tauri::ipc::Response, KpError> {
    let core = state.core.clone();
    let bytes = blocking(move || Ok(read_background(&core)?.map(|(_, _, bytes)| bytes).unwrap_or_default())).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Ruta del fondo de pantalla guardado, o `null` si no hay ninguno.
#[tauri::command]
pub(crate) async fn k_background_get(state: State<'_, AppState>) -> Result<Option<String>, KpError> {
    let core = state.core.clone();
    blocking(move || Ok(core.background_path().map(|p| path_str(&p)))).await
}

/// Elige un fondo de pantalla con el diálogo nativo y lo copia. Todo en Rust: a diferencia del viejo
/// `k_background_set(source)`, la interfaz nunca puede mandar una ruta propia (H4 del pentest de
/// 2026-11-14 — cualquier ruta absoluta con cabecera de imagen/vídeo válida se copiaba y después
/// `k_background_data` devolvía el archivo entero en base64: un primitivo de lectura arbitraria).
/// Devuelve `{ ok, path }`, o `{ ok:false, cancelled:true }` si el usuario cierra el diálogo.
/// TODO(parity): Electron comprueba la duración de los vídeos con ffmpeg; aquí no se valida.
#[tauri::command]
pub(crate) async fn k_background_pick(app: AppHandle, state: State<'_, AppState>) -> Result<Value, KpError> {
    use tauri_plugin_dialog::DialogExt;
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<Value, KpError> {
        let Some(picked) = app
            .dialog()
            .file()
            .set_title("Elegir imagen o vídeo de fondo")
            .add_filter("Imagen o vídeo", &["png", "jpg", "jpeg", "webp", "gif", "mp4", "webm", "ogg", "mov", "avi", "mkv"])
            .blocking_pick_file()
        else {
            return Ok(json!({ "ok": false, "cancelled": true }));
        };
        let source = picked
            .into_path()
            .map_err(|e| KpError::new(ErrorCode::Io, "No se pudo leer el archivo elegido.").with_detail(e.to_string()))?;
        let saved = core.background_set(&source)?;
        Ok(json!({ "ok": true, "path": path_str(&saved) }))
    })
    .await
    .map_err(|e| KpError::new(ErrorCode::Unknown, e.to_string()))?
}

/// Quita el fondo de pantalla guardado.
#[tauri::command]
pub(crate) async fn k_background_clear(state: State<'_, AppState>) -> Result<(), KpError> {
    let core = state.core.clone();
    blocking(move || core.background_clear()).await
}

/// Carpeta de descargas del usuario y la carpeta por defecto de Kindyr dentro de ella.
#[tauri::command]
pub(crate) fn k_downloads_dir() -> Result<Value, KpError> {
    let downloads = user_downloads_dir()?;
    Ok(json!({
        "path": path_str(&downloads),
        "defaultPath": path_str(&downloads.join("KindyrLauncher")),
    }))
}

// ---------------------------------------------------------------- rutas que llegan del webview

/// Tope del texto de una ruta del webview (mismo orden que `valid_dir` del núcleo).
const MAX_PATH_TEXT: usize = 1024;

fn bad_path(message: &str) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, message)
}

/// Valida una ruta recibida del webview y la devuelve recortada: absoluta, de un disco local y sin trucos.
/// Rechaza vacías, con caracteres de control, UNC (`\\servidor\recurso`, que en Windows abre una conexión SMB con
/// autenticación automática), de dispositivo (`\\?\`, `\\.\`, `\??\`), no absolutas (relativas, `C:x`, `\x`),
/// con `..`, con `:` fuera de la letra de unidad (flujos alternativos) y con caracteres que Windows no admite
/// en un nombre (`<>"|?*`). No toca el disco: las comprobaciones de existencia son del llamador.
pub(crate) fn local_abs_path(raw: &str) -> Result<PathBuf, KpError> {
    let text = raw.trim();
    if text.is_empty() || text.len() > MAX_PATH_TEXT || text.chars().any(char::is_control) {
        return Err(bad_path("Ruta no válida."));
    }
    // En Linux y otros Unix una ruta válida es cualquier ruta absoluta sin `..`: `:`, `?`, `*`, `<`, `>`, `"`,
    // `|` y la barra invertida son caracteres legítimos de un nombre, y una letra de unidad no tiene sentido.
    if cfg!(not(windows)) {
        return unix_abs_path(text);
    }
    let bytes = text.as_bytes();
    let sep = |c: u8| c == b'\\' || c == b'/';
    if (bytes.len() >= 2 && sep(bytes[0]) && sep(bytes[1])) || text.starts_with(r"\??\") {
        return Err(bad_path("La ruta debe estar en un disco local (no se admiten rutas de red ni de dispositivo)."));
    }
    let with_drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && sep(bytes[2]);
    let absolute = with_drive || (cfg!(not(windows)) && bytes[0] == b'/');
    if !absolute {
        return Err(bad_path("La ruta debe ser absoluta."));
    }
    let tail = if with_drive { &text[2..] } else { text };
    if tail.contains(':') || tail.contains(['<', '>', '"', '|', '?', '*']) {
        return Err(bad_path("Ruta no válida."));
    }
    if text.split(['\\', '/']).any(|part| part == "..") {
        return Err(bad_path("Ruta no válida."));
    }
    Ok(PathBuf::from(text))
}

/// Validación de ruta en Unix (ver `local_abs_path`): absoluta y sin componentes `..`. Recibe el texto ya
/// recortado y sin caracteres de control.
#[cfg_attr(windows, allow(dead_code))]
fn unix_abs_path(text: &str) -> Result<PathBuf, KpError> {
    if !text.starts_with('/') {
        return Err(bad_path("La ruta debe ser absoluta."));
    }
    if text.split('/').any(|part| part == "..") {
        return Err(bad_path("Ruta no válida."));
    }
    Ok(PathBuf::from(text))
}

/// Como `local_abs_path`, y además exige que el archivo tenga una de las extensiones dadas (sin punto, sin
/// distinguir mayúsculas).
pub(crate) fn local_abs_path_ext(raw: &str, exts: &[&str]) -> Result<PathBuf, KpError> {
    let path = local_abs_path(raw)?;
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    if exts.iter().any(|allowed| ext == *allowed) {
        Ok(path)
    } else {
        let list = exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" o ");
        Err(bad_path(&format!("El archivo debe tener extensión {list}.")))
    }
}

#[cfg(test)]
mod ruta_tests {
    use super::*;

    #[test]
    fn rutas_unix_validas_se_aceptan_y_las_peligrosas_no() {
        for ok in ["/home/ana/Juegos", "/run/media/ana/Juegos:copia", "/home/ana/a?b*c", "/mnt/disco/x<y>z|w", "/tmp/a\\b", "//srv/x"] {
            assert_eq!(unix_abs_path(ok).expect(ok), PathBuf::from(ok), "debería aceptar {ok:?}");
        }
        for bad in ["relativa/ruta", "C:/Users/ana", "C:\\Users", "", "~/x", "/home/ana/../root", "/.."] {
            assert!(unix_abs_path(bad).is_err(), "debería rechazar {bad:?}");
        }
    }

    #[test]
    fn acepta_rutas_absolutas_de_disco_local() {
        for ok in [r"C:\Users\ana\Downloads", "C:/Users/ana/Downloads", r"  D:\juegos\mod.mrpack  ", r"c:\a b\c.zip"] {
            assert!(local_abs_path(ok).is_ok(), "debería aceptar {ok:?}");
        }
        assert_eq!(local_abs_path(r"  D:\x\y  ").expect("ok"), PathBuf::from(r"D:\x\y"), "devuelve la ruta recortada");
    }

    #[test]
    fn rechaza_unc_dispositivo_y_prefijos_nt() {
        for bad in [
            r"\\servidor\recurso\a.mrpack",
            "//servidor/recurso/a.mrpack",
            r"\\?\C:\Users\ana",
            r"\\.\pipe\discord-ipc-0",
            r"\\.\C:\x",
            r"\??\C:\x",
            r"\/servidor\x",
            "/\\servidor/x",
        ] {
            assert!(local_abs_path(bad).is_err(), "debería rechazar {bad:?}");
        }
    }

    #[test]
    fn rechaza_rutas_no_absolutas() {
        for bad in ["", "   ", "descargas", r"descargas\mods", r".\x", r"..\x", "C:", "C:x", r"C:descargas\x", r"\Windows", "/etc/passwd"] {
            // En Unix `/etc/passwd` es absoluta; el launcher es de Windows y allí no lo es.
            if cfg!(not(windows)) && bad == "/etc/passwd" {
                continue;
            }
            assert!(local_abs_path(bad).is_err(), "debería rechazar {bad:?}");
        }
    }

    #[test]
    fn rechaza_caracteres_y_componentes_peligrosos() {
        for bad in [
            "C:\\a\0b",
            "C:\\a\nb",
            r"C:\a\..\b",
            "C:/a/../b",
            r"C:\a\b:flujo",
            r"C:\a\b?c",
            r"C:\a\b*",
            r"C:\a|b",
            r"C:\a<b>",
        ] {
            assert!(local_abs_path(bad).is_err(), "debería rechazar {bad:?}");
        }
        let largo = format!(r"C:\{}", "a".repeat(MAX_PATH_TEXT));
        assert!(local_abs_path(&largo).is_err(), "demasiado larga");
    }

    #[test]
    fn la_extension_es_obligatoria_donde_se_pide() {
        assert!(local_abs_path_ext(r"C:\x\pack.mrpack", &["mrpack"]).is_ok());
        assert!(local_abs_path_ext(r"C:\x\PACK.MRPACK", &["mrpack"]).is_ok(), "sin distinguir mayúsculas");
        assert!(local_abs_path_ext(r"C:\x\pack.zip", &["mrpack", "zip"]).is_ok());
        assert!(local_abs_path_ext(r"C:\x\pack.exe", &["mrpack", "zip"]).is_err());
        assert!(local_abs_path_ext(r"C:\x\pack", &["mrpack"]).is_err(), "sin extensión");
        assert!(local_abs_path_ext(r"C:\x\pack.mrpack.exe", &["mrpack"]).is_err());
        assert!(local_abs_path_ext(r"\srv\x\pack.mrpack", &["mrpack"]).is_err(), "UNC aunque la extensión valga");
    }

    #[test]
    fn la_lista_de_hosts_incluye_el_sitio_y_valida_https() {
        assert!(validate_external_url("https://kindyrlauncher.pages.dev/es/").is_ok());
        assert!(validate_external_url("https://modrinth.com/mod/sodium").is_ok());
        assert!(validate_external_url("http://modrinth.com/").is_err());
        assert!(validate_external_url("https://modrinth.com.evil.example/").is_err());
        assert!(validate_external_url("https://usuario@modrinth.com/").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn los_ejecutables_del_sistema_van_con_ruta_absoluta() {
        let explorer = windows_exe("explorer.exe");
        assert!(explorer.is_absolute(), "{explorer:?}");
        assert!(explorer.ends_with("explorer.exe"));
        assert!(windows_exe(r"System32\rundll32.exe").is_absolute());
    }
}
