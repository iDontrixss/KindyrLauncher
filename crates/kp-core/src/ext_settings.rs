//! Ajustes globales de Kindyr: `<root>/settings.json`, con las mismas claves y valores por defecto
//! que la versión Electron (`main/settings.js`). Las claves que no entiende se conservan al guardar,
//! para no pisar lo que escriben otras partes (p. ej. las rutas de Java).

use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{json, Map, Value};
use kp_types::{ErrorCode, KpError, KpResult};

use crate::Core;

/// Versión del formato de `settings.json` (igual que `SETTINGS_STORE_VERSION` de Electron).
pub const SETTINGS_STORE_VERSION: u64 = 1;
/// Descargas simultáneas: igual que `settings-save-resources` de Electron (`Number(x) || 6`, acotado a 1..20).
pub const DEFAULT_CONCURRENT_DOWNLOADS: u64 = 6;
pub const MIN_CONCURRENT_DOWNLOADS: f64 = 1.0;
pub const MAX_CONCURRENT_DOWNLOADS: f64 = 20.0;
/// Resolución por defecto del juego (`gameWidth`/`gameHeight`). 0 = la que decida el juego.
pub const GAME_MIN_WIDTH: u64 = 320;
pub const GAME_MAX_WIDTH: u64 = 7680;
pub const GAME_MIN_HEIGHT: u64 = 240;
pub const GAME_MAX_HEIGHT: u64 = 4320;
/// Qué hace el launcher cuando se abre el juego: `keep`, `minimize` u `hide` (vuelve al cerrar el juego).
pub const ON_GAME_LAUNCH_MODES: &[&str] = &["keep", "minimize", "hide"];
/// Máximo de binarios de Java aprobados que se recuerdan (igual que Electron).
pub const MAX_APPROVED_JAVA_BINARIES: usize = 20;
/// Cuentas offline guardadas en la lista de la interfaz.
pub const MAX_OFFLINE_ACCOUNTS: usize = 100;
/// Tope de los argumentos JVM globales guardados.
const MAX_JAVA_ARGS_BYTES: usize = 2048;
/// Tope de un fondo de pantalla (Electron: 15 MB imagen, 50 MB vídeo).
const MAX_BACKGROUND_IMAGE_BYTES: u64 = 15 * 1024 * 1024;
const MAX_BACKGROUND_VIDEO_BYTES: u64 = 50 * 1024 * 1024;
const BACKGROUND_IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const BACKGROUND_VIDEO_EXTS: &[&str] = &["mp4", "webm", "ogg", "mov", "avi", "mkv"];
/// Tope del parche de `settings_set` (serializado) y de cada cadena dentro de él (S6-10).
const MAX_PATCH_BYTES: usize = 64 * 1024;
const MAX_PATCH_STRING_BYTES: usize = 4096;
/// Aceptación de los términos: versión (≤ 16) y fecha ISO (≤ 40) que guarda la interfaz.
const MAX_TERMS_VERSION_LEN: usize = 16;
const MAX_TERMS_AT_LEN: usize = 40;
/// Versión vigente de los términos de uso: única fuente de verdad del lado Rust. Debe coincidir con
/// `TERMS_VERSION` de `common.js` (carpeta ui-kindyr; un test de la app lo comprueba). Al subirla, quien aceptó una
/// versión anterior vuelve a ver los términos y no puede jugar hasta aceptar la nueva.
pub const CURRENT_TERMS_VERSION: &str = "0.3";
/// `detail` estable del error que rechaza una acción por no haber aceptado los términos vigentes.
pub const TERMS_NOT_ACCEPTED_DETAIL: &str = "TERMS_NOT_ACCEPTED";
/// Claves que solo escribe el núcleo (Java aprobado/instalado y la clave de CurseForge cifrada): `settings_set`
/// las rechaza cuando vienen de la interfaz; el núcleo las escribe con `settings_set_internal`.
const INTERNAL_KEYS: &[&str] = &["javaInstalls", "approvedJavaBinaries", "curseforgeKeyProtected"];

/// Serializa las lecturas-modificaciones-escrituras de `settings.json`.
static SETTINGS_LOCK: Mutex<()> = Mutex::new(());
/// Raíces cuyo `settings.json` hubo que recuperar durante esta sesión (restaurado desde la copia, o reiniciado a
/// los valores por defecto si no había copia válida: segundo campo `true`). Solo la primera lectura tras el
/// daño lo ve; el arranque ya la consume, así que la interfaz necesita este recuerdo para avisar.
static RECOVERED_ROOTS: Mutex<Vec<(PathBuf, bool)>> = Mutex::new(Vec::new());

fn defaults() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("version".into(), json!(SETTINGS_STORE_VERSION));
    m.insert("javaInstalls".into(), json!({ "8": "", "17": "", "21": "", "25": "" }));
    m.insert("maxConcurrentDownloads".into(), json!(6));
    m.insert("discordEnabled".into(), json!(true));
    m.insert("approvedJavaBinaries".into(), json!([]));
    m.insert("autoInstallBaseDeps".into(), json!(true));
    m.insert("gameWidth".into(), json!(0));
    m.insert("gameHeight".into(), json!(0));
    m.insert("gameFullscreen".into(), json!(false));
    m.insert("onGameLaunch".into(), json!("keep"));
    m.insert("allowMultipleGames".into(), json!(true));
    m.insert("gpuPreference".into(), json!("auto"));
    m
}

/// Resolución del juego guardada en `settings.json`, si están fijadas las dos medidas y son válidas.
/// Con 0 o ausentes devuelve `None` (la decide el juego). Recibe el objeto de ajustes efectivos.
pub fn configured_game_size(global: &Value) -> Option<(u32, u32)> {
    let w = global["gameWidth"].as_u64()?;
    let h = global["gameHeight"].as_u64()?;
    let ok = (GAME_MIN_WIDTH..=GAME_MAX_WIDTH).contains(&w) && (GAME_MIN_HEIGHT..=GAME_MAX_HEIGHT).contains(&h);
    ok.then_some((w as u32, h as u32))
}

fn io_err(msg: &str, e: std::io::Error) -> KpError {
    KpError::from_io(msg, &e)
}

/// Nombre de cuenta offline: 3-16 caracteres ASCII, letras, números o `_` (igual que la interfaz y el lanzamiento).
pub fn is_offline_name(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Tope de tamaño del parche (64 KiB serializado, cadenas de hasta 4 KiB, anidación ≤ 8): un parche enorme
/// inflaría `settings.json`, que se lee y reescribe entero (dos veces con la copia) en cada guardado.
fn check_patch_size(patch: &Map<String, Value>) -> KpResult<()> {
    fn walk(v: &Value, depth: usize) -> bool {
        match v {
            Value::String(s) => s.len() <= MAX_PATCH_STRING_BYTES,
            Value::Array(a) => depth < 8 && a.iter().all(|x| walk(x, depth + 1)),
            Value::Object(o) => depth < 8 && o.iter().all(|(k, x)| k.len() <= MAX_PATCH_STRING_BYTES && walk(x, depth + 1)),
            _ => true,
        }
    }
    let too_big = || KpError::new(ErrorCode::InvalidMetadata, "El parche de ajustes es demasiado grande.");
    if !patch.iter().all(|(k, v)| k.len() <= 256 && walk(v, 0)) {
        return Err(too_big());
    }
    let size = serde_json::to_vec(patch).map(|b| b.len()).unwrap_or(usize::MAX);
    if size > MAX_PATCH_BYTES {
        return Err(too_big());
    }
    Ok(())
}

impl Core {
    fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    fn settings_backup_path(&self) -> PathBuf {
        self.root.join("settings.json.bak")
    }

    /// Copia de respaldo del último `settings.json` escrito con éxito: sus bytes y su contenido, si es
    /// un objeto JSON válido.
    fn settings_backup(&self) -> Option<(Vec<u8>, Map<String, Value>)> {
        let bytes = std::fs::read(self.settings_backup_path()).ok()?;
        match serde_json::from_slice::<Value>(&bytes).ok()? {
            Value::Object(m) => Some((bytes, m)),
            _ => None,
        }
    }

    /// Anota que esta raíz se recuperó (con `reset` = no había copia válida y se parte de cero).
    fn mark_recovered(&self, reset: bool) {
        let mut roots = RECOVERED_ROOTS.lock().unwrap_or_else(|p| p.into_inner());
        match roots.iter_mut().find(|(root, _)| *root == self.root) {
            Some(slot) => slot.1 |= reset,
            None => roots.push((self.root.clone(), reset)),
        }
    }

    /// Restaura `settings.json` con los bytes de la copia (escritura atómica, mejor esfuerzo) y lo anota.
    fn restore_from_backup(&self, bytes: &[u8]) {
        let _ = kp_types::atomic::atomic_write(&self.settings_path(), bytes);
        eprintln!("[kindyr] ajustes restaurados desde settings.json.bak");
        self.mark_recovered(false);
    }

    /// Lee el objeto guardado (sin valores por defecto), reparando si hace falta. Devuelve además `true` si hubo
    /// que recuperar el archivo:
    /// * corrupto: se aparta como `settings.json.corrupt-<ts>` (cuarentena) y se restaura desde la copia
    ///   `settings.json.bak`; sin copia válida se parte de cero y se marca igualmente el aviso (reinicio);
    /// * ausente pero con copia válida (borrado por un antivirus o a mano): se restaura desde la copia.
    /// Debe llamarse con `SETTINGS_LOCK` tomado (puede escribir).
    fn settings_read_checked(&self) -> KpResult<(Map<String, Value>, bool)> {
        let path = self.settings_path();
        let raw = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return match self.settings_backup() {
                    Some((bytes, m)) => {
                        self.restore_from_backup(&bytes);
                        Ok((m, true))
                    }
                    None => Ok((Map::new(), false)),
                };
            }
            Err(e) => return Err(io_err("No se pudo leer la configuración", e)),
        };
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(m)) => Ok((m, false)),
            _ => {
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let quarantine = self.root.join(format!("settings.json.corrupt-{secs}"));
                let _ = std::fs::rename(&path, &quarantine);
                eprintln!("[kindyr] settings.json estaba corrupto; apartado en {}", quarantine.display());
                match self.settings_backup() {
                    Some((bytes, m)) => {
                        self.restore_from_backup(&bytes);
                        Ok((m, true))
                    }
                    None => {
                        // Sin copia válida: se continúa con los valores por defecto, pero la interfaz debe saberlo.
                        eprintln!("[kindyr] sin copia válida de los ajustes; se parte de los valores por defecto");
                        self.mark_recovered(true);
                        Ok((Map::new(), true))
                    }
                }
            }
        }
    }

    /// Lectura rápida sin candado: `Some` solo si `settings.json` existe y es un objeto JSON válido. Las escrituras
    /// son atómicas (temporal + rename), así que se ve el contenido antiguo o el nuevo, nunca uno a medias; un
    /// lector no espera los dos `fsync` de un `settings_set`. Cualquier otra cosa (ausente, corrupto, bloqueado)
    /// devuelve `None` y el llamador pasa por la ruta con candado, que repara.
    fn settings_peek(&self) -> Option<Map<String, Value>> {
        let raw = std::fs::read_to_string(self.settings_path()).ok()?;
        match serde_json::from_str::<Value>(&raw).ok()? {
            Value::Object(m) => Some(m),
            _ => None,
        }
    }

    /// Lo guardado (sin valores por defecto): lectura rápida sin candado y, si no es posible, con candado y reparación.
    fn settings_snapshot(&self) -> KpResult<Map<String, Value>> {
        if let Some(m) = self.settings_peek() {
            return Ok(m);
        }
        let _guard = SETTINGS_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        Ok(self.settings_read_checked()?.0)
    }

    /// Lee el objeto guardado (sin valores por defecto), con recuperación desde la copia de respaldo.
    /// Para uso dentro de una sección crítica (con `SETTINGS_LOCK` tomado).
    fn settings_read_raw(&self) -> KpResult<Map<String, Value>> {
        Ok(self.settings_read_checked()?.0)
    }

    /// Ajustes efectivos: valores por defecto, sobrescritos por lo guardado. Si el archivo se recuperó (restaurado
    /// desde la copia o reiniciado sin copia válida), incluye `settingsRecovered: true`, y `settingsReset: true`
    /// además si no había copia (se partió de los valores por defecto). También `recommendedMemoryMb` (RAM por
    /// defecto según el equipo). Los tres son de solo lectura: nunca se guardan.
    pub fn settings_get(&self) -> KpResult<Value> {
        let stored = self.settings_snapshot()?;
        let mut out = defaults();
        for (k, v) in stored {
            out.insert(k, v);
        }
        let recovery = RECOVERED_ROOTS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|(root, _)| *root == self.root)
            .map(|(_, reset)| *reset);
        if let Some(reset) = recovery {
            out.insert("settingsRecovered".into(), json!(true));
            if reset {
                out.insert("settingsReset".into(), json!(true));
            }
        }
        out.insert("recommendedMemoryMb".into(), json!(crate::ext_instances::default_memory_mb()));
        Ok(Value::Object(out))
    }

    /// Aplica un parcial (`patch`) de la interfaz y lo guarda de forma atómica. Devuelve los ajustes efectivos.
    /// Solo admite las claves conocidas (lista blanca) y rechaza las que escribe el núcleo.
    pub fn settings_set(&self, patch: Value) -> KpResult<Value> {
        self.settings_apply(patch, false)
    }

    /// Como `settings_set`, pero admite también las claves internas (`curseforgeKeyProtected`): solo para el
    /// código del núcleo, nunca para un parche que venga de la interfaz.
    pub(crate) fn settings_set_internal(&self, patch: Value) -> KpResult<Value> {
        self.settings_apply(patch, true)
    }

    fn settings_apply(&self, patch: Value, internal: bool) -> KpResult<Value> {
        let Value::Object(patch) = patch else {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "Los ajustes deben ser un objeto."));
        };
        check_patch_size(&patch)?;
        // Qué campos toca el parche: la coherencia (RAM mín/máx, resolución) solo se exige a lo que se cambia, para
        // que un valor ya guardado e incoherente no impida guardar otro ajuste (p. ej. el tema).
        let (mut touched_ram, mut touched_game) = (false, false);
        let _guard = SETTINGS_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let mut stored = self.settings_read_raw()?;
        if let Some(v) = stored.get("version").and_then(Value::as_u64) {
            if v > SETTINGS_STORE_VERSION {
                return Err(KpError::new(
                    ErrorCode::InvalidMetadata,
                    "Configuración de versión futura: no se sobrescribe. Actualiza Kindyr para migrar.",
                ));
            }
        }
        for (key, value) in patch {
            match key.as_str() {
                "maxConcurrentDownloads" => {
                    let raw = value.as_f64().or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()));
                    let n = raw
                        .filter(|n| n.is_finite() && *n != 0.0)
                        .unwrap_or(DEFAULT_CONCURRENT_DOWNLOADS as f64)
                        .clamp(MIN_CONCURRENT_DOWNLOADS, MAX_CONCURRENT_DOWNLOADS)
                        .round() as u64;
                    stored.insert(key, json!(n));
                }
                // Campos de solo lectura que añade `settings_get` (o que fija el núcleo): nunca se guardan.
                "settingsRecovered" | "settingsReset" | "recommendedMemoryMb" | "version" => {}
                // Clave de CurseForge cifrada: solo la escribe el núcleo (`cf_key_save`, vía `settings_set_internal`).
                "curseforgeKeyProtected" if internal => {
                    let ok = value.as_str().is_some_and(|s| s.len() <= MAX_PATCH_STRING_BYTES && s.bytes().all(|b| b.is_ascii_hexdigit()));
                    if !ok {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "La clave de CurseForge protegida no es válida."));
                    }
                    stored.insert(key, value);
                }
                // Solo las escriben las operaciones de Java (KL-05) y de CurseForge: nunca llegan desde la interfaz.
                k if INTERNAL_KEYS.contains(&k) => {
                    return Err(KpError::new(ErrorCode::InvalidMetadata, "Esa configuración solo la cambia el launcher."));
                }
                // H6 del pentest de 2026-11-14: `plan_launch` ya descarta un valor fuera de rango, pero
                // antes quedaba igual en settings.json (minRamMb:-1, maxRamMb:999999 se guardaban tal
                // cual). Mismo rango que la RAM de una instancia (KL-?, MIN/MAX_MEMORY_MB).
                "minRamMb" | "maxRamMb" => {
                    touched_ram = true;
                    let mb = value
                        .as_u64()
                        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|mb| (crate::ext_instances::MIN_MEMORY_MB..=crate::ext_instances::MAX_MEMORY_MB).contains(mb));
                    match mb {
                        Some(mb) => {
                            stored.insert(key, json!(mb));
                        }
                        None => {
                            return Err(KpError::new(
                                ErrorCode::InvalidMetadata,
                                format!(
                                    "RAM inválida: usa números {}-{}.",
                                    crate::ext_instances::MIN_MEMORY_MB,
                                    crate::ext_instances::MAX_MEMORY_MB
                                ),
                            ));
                        }
                    }
                }
                "discordEnabled" => {
                    let b = value
                        .as_bool()
                        .ok_or_else(|| KpError::new(ErrorCode::InvalidMetadata, "discordEnabled debe ser booleano."))?;
                    stored.insert(key, json!(b));
                }
                // Ajustes de la interfaz (T0.1, RUN-03): Rust es la fuente de verdad. Sin cuenta, todo se admite
                // y no se pide ningún nombre offline; el nombre solo se valida si viene uno.
                "minRam" | "maxRam" => {
                    let s = value.as_str().map(str::trim).unwrap_or_default();
                    if s.len() > 16 || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.') {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "Formato de RAM no válido."));
                    }
                    stored.insert(key, json!(s));
                }
                "language" | "theme" => {
                    let s = value.as_str().map(str::trim).unwrap_or_default();
                    let ok = !s.is_empty()
                        && s.len() <= 32
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
                    if !ok {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "Idioma o tema no válido."));
                    }
                    stored.insert(key, json!(s));
                }
                "javaArgs" => {
                    let s = value.as_str().unwrap_or_default();
                    if s.len() > MAX_JAVA_ARGS_BYTES || s.chars().any(|c| c.is_control()) {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "Argumentos de Java no válidos."));
                    }
                    stored.insert(key, json!(s.trim()));
                }
                // Resolución del juego: 0 = automática. Si se fija una medida, la otra también (comprobado abajo).
                "gameWidth" | "gameHeight" => {
                    touched_game = true;
                    let n = value
                        .as_u64()
                        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
                        .ok_or_else(|| KpError::new(ErrorCode::InvalidMetadata, "La resolución debe ser un número."))?;
                    let (min, max, what) = if key == "gameWidth" {
                        (GAME_MIN_WIDTH, GAME_MAX_WIDTH, "ancho")
                    } else {
                        (GAME_MIN_HEIGHT, GAME_MAX_HEIGHT, "alto")
                    };
                    if n != 0 && !(min..=max).contains(&n) {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, format!("El {what} debe estar entre {min} y {max} píxeles, o ser 0 para automático.")));
                    }
                    stored.insert(key, json!(n));
                }
                "onGameLaunch" => {
                    let s = value.as_str().unwrap_or_default();
                    if !ON_GAME_LAUNCH_MODES.contains(&s) {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "Comportamiento al jugar no válido."));
                    }
                    stored.insert(key, json!(s));
                }
                "gpuPreference" => {
                    let s = value.as_str().unwrap_or_default();
                    if !crate::gpu::GPU_PREFERENCES.contains(&s) {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "Opción de GPU no válida."));
                    }
                    stored.insert(key, json!(s));
                }
                "eagerPrepareOnCreate" | "prefsMigrated" | "autoInstallBaseDeps" | "gameFullscreen" | "allowMultipleGames" => {
                    let b = value
                        .as_bool()
                        .ok_or_else(|| KpError::new(ErrorCode::InvalidMetadata, format!("{key} debe ser booleano.")))?;
                    stored.insert(key, json!(b));
                }
                // Cuenta activa: "" (ninguna), "offline" o "microsoft". La cuenta Microsoft real vive en el almacén de cuentas.
                "accountType" => {
                    let s = value.as_str().unwrap_or_default();
                    if !matches!(s, "" | "offline" | "microsoft") {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "Tipo de cuenta no válido."));
                    }
                    stored.insert(key, json!(s));
                }
                // Nombre de la cuenta activa: vacío si no hay cuenta. Solo se valida el formato si hay nombre.
                "username" => {
                    let s = value.as_str().unwrap_or_default().trim();
                    if !s.is_empty() && !is_offline_name(s) {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "El nombre de cuenta debe tener 3-16 letras, números o _."));
                    }
                    stored.insert(key, json!(s));
                }
                "activeUuid" => {
                    let s = value.as_str().unwrap_or_default().trim().replace('-', "");
                    if !s.is_empty() && !(s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())) {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "UUID de cuenta no válido."));
                    }
                    stored.insert(key, json!(s.to_ascii_lowercase()));
                }
                // Cuentas offline conocidas (solo nombres). Se reemplaza la lista completa; sin duplicados (sin distinguir mayúsculas).
                "offlineAccounts" => {
                    let Some(items) = value.as_array() else {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "La lista de cuentas offline no es válida."));
                    };
                    if items.len() > MAX_OFFLINE_ACCOUNTS {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "Demasiadas cuentas offline."));
                    }
                    let mut names: Vec<String> = Vec::new();
                    for item in items {
                        let name = item.as_str().map(str::trim).unwrap_or_default();
                        if !is_offline_name(name) {
                            return Err(KpError::new(ErrorCode::InvalidMetadata, "El nombre de cuenta offline debe tener 3-16 letras, números o _."));
                        }
                        if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                            names.push(name.to_string());
                        }
                    }
                    stored.insert(key, json!(names));
                }
                // Aceptación de los términos de uso: versión (≤ 16) y fecha ISO (≤ 40). Vacío = sin aceptar.
                "termsAcceptedVersion" => {
                    let s = value.as_str().map(str::trim);
                    let ok = s.is_some_and(|s| {
                        s.len() <= MAX_TERMS_VERSION_LEN && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
                    });
                    if !ok {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "Versión de términos no válida."));
                    }
                    stored.insert(key, json!(s.unwrap_or_default()));
                }
                "termsAcceptedAt" => {
                    let s = value.as_str().map(str::trim);
                    let ok = s.is_some_and(|s| {
                        s.len() <= MAX_TERMS_AT_LEN && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'.' | b'-' | b'+'))
                    });
                    if !ok {
                        return Err(KpError::new(ErrorCode::InvalidMetadata, "Fecha de aceptación de términos no válida."));
                    }
                    stored.insert(key, json!(s.unwrap_or_default()));
                }
                // Lista blanca (S6-10): lo que no se conoce no se guarda.
                _ => {
                    return Err(KpError::new(
                        ErrorCode::InvalidMetadata,
                        format!("Ajuste desconocido: {}.", key.chars().take(40).collect::<String>()),
                    ));
                }
            }
        }
        // Coherencia de RAM y resolución solo si el parche toca esos campos (con lo que quedará guardado).
        if touched_ram {
            let min_mb = stored.get("minRamMb").and_then(Value::as_u64);
            let max_mb = stored.get("maxRamMb").and_then(Value::as_u64);
            if let (Some(min), Some(max)) = (min_mb, max_mb) {
                if min > max {
                    return Err(KpError::new(ErrorCode::InvalidMetadata, "La RAM minima no puede ser mayor que la maxima."));
                }
            }
        }
        if touched_game {
            let game_w = stored.get("gameWidth").and_then(Value::as_u64).unwrap_or(0);
            let game_h = stored.get("gameHeight").and_then(Value::as_u64).unwrap_or(0);
            if (game_w == 0) != (game_h == 0) {
                return Err(KpError::new(ErrorCode::InvalidMetadata, "Pon ancho y alto a la vez, o deja los dos en 0 para automático."));
            }
        }
        stored.insert("version".into(), json!(SETTINGS_STORE_VERSION));
        self.settings_write(&stored)?;
        let mut out = defaults();
        for (k, v) in stored {
            out.insert(k, v);
        }
        Ok(Value::Object(out))
    }

    /// Modifica `settings.json` desde el núcleo (rutas de Java y aprobaciones), con el mismo bloqueo y
    /// escritura atómica que `settings_set`, sin pasar por las claves que bloquea la interfaz.
    fn settings_mutate(&self, change: impl FnOnce(&mut Map<String, Value>)) -> KpResult<()> {
        let _guard = SETTINGS_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let mut stored = self.settings_read_raw()?;
        if let Some(v) = stored.get("version").and_then(Value::as_u64) {
            if v > SETTINGS_STORE_VERSION {
                return Err(KpError::new(
                    ErrorCode::InvalidMetadata,
                    "Configuración de versión futura: no se sobrescribe. Actualiza Kindyr para migrar.",
                ));
            }
        }
        change(&mut stored);
        stored.insert("version".into(), json!(SETTINGS_STORE_VERSION));
        self.settings_write(&stored)
    }

    /// Ruta de Java guardada para un major ("" si no hay ninguna).
    pub fn java_home_saved(&self, major: u32) -> KpResult<String> {
        let stored = self.settings_snapshot()?;
        Ok(stored
            .get("javaInstalls")
            .and_then(Value::as_object)
            .and_then(|m| m.get(&major.to_string()))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string())
    }

    /// Guarda (o borra, con "") la carpeta de Java de un major.
    pub fn java_set_home(&self, major: u32, home: &str) -> KpResult<()> {
        self.settings_mutate(|s| {
            let mut installs = s.get("javaInstalls").and_then(Value::as_object).cloned().unwrap_or_default();
            installs.insert(major.to_string(), json!(home));
            s.insert("javaInstalls".into(), Value::Object(installs));
        })
    }

    /// Binarios de Java aprobados por el usuario o por una selección nativa (rutas canónicas).
    pub fn java_approved(&self) -> KpResult<Vec<String>> {
        let stored = self.settings_snapshot()?;
        Ok(stored
            .get("approvedJavaBinaries")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default())
    }

    /// Aprueba un binario por su ruta canónica. Si la lista está llena, sale la más antigua.
    pub fn java_approve(&self, canonical: &str) -> KpResult<()> {
        self.settings_mutate(|s| {
            let mut list: Vec<String> = s
                .get("approvedJavaBinaries")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                .unwrap_or_default();
            list.retain(|item| item != canonical);
            list.push(canonical.to_string());
            if list.len() > MAX_APPROVED_JAVA_BINARIES {
                let excess = list.len() - MAX_APPROVED_JAVA_BINARIES;
                list.drain(..excess);
            }
            s.insert("approvedJavaBinaries".into(), json!(list));
        })
    }

    fn settings_write(&self, stored: &Map<String, Value>) -> KpResult<()> {
        std::fs::create_dir_all(&self.root).map_err(|e| io_err("No se pudo crear la carpeta de datos", e))?;
        let payload = serde_json::to_vec_pretty(stored)
            .map_err(|e| KpError::new(ErrorCode::Unknown, "No se pudo serializar la configuración.").with_detail(e.to_string()))?;
        // Escritura atómica con fsync (temporal único + sync_all + rename).
        kp_types::atomic::atomic_write(&self.settings_path(), &payload)
            .map_err(|e| io_err("No se pudo guardar la configuración", e))?;
        // Copia de respaldo del último ajuste válido escrito (mejor esfuerzo).
        let _ = kp_types::atomic::atomic_write(&self.settings_backup_path(), &payload);
        Ok(())
    }

    /// Ruta del fondo de pantalla guardado (`background.<ext>` en la raíz de datos), o vacío si no hay.
    pub fn background_path(&self) -> Option<PathBuf> {
        let entries = std::fs::read_dir(&self.root).ok()?;
        entries.filter_map(Result::ok).map(|e| e.path()).find(|p| {
            p.file_stem().and_then(|s| s.to_str()) == Some("background") && p.is_file()
        })
    }

    /// Copia `source` como fondo de pantalla, sustituyendo el anterior. Solo imagen o vídeo permitidos.
    pub fn background_set(&self, source: &std::path::Path) -> KpResult<PathBuf> {
        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let max = if BACKGROUND_IMAGE_EXTS.contains(&ext.as_str()) {
            MAX_BACKGROUND_IMAGE_BYTES
        } else if BACKGROUND_VIDEO_EXTS.contains(&ext.as_str()) {
            MAX_BACKGROUND_VIDEO_BYTES
        } else {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "Formato de fondo no admitido."));
        };
        let meta = std::fs::metadata(source).map_err(|e| io_err("No se pudo leer el fondo elegido", e))?;
        if !meta.is_file() || meta.len() > max {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "El fondo no es un archivo válido o supera el tamaño permitido."));
        }
        std::fs::create_dir_all(&self.root).map_err(|e| io_err("No se pudo crear la carpeta de datos", e))?;
        self.background_clear()?;
        let target = self.root.join(format!("background.{ext}"));
        std::fs::copy(source, &target).map_err(|e| io_err("No se pudo copiar el fondo", e))?;
        Ok(target)
    }

    /// Quita el fondo de pantalla guardado (todos los `background.*`).
    pub fn background_clear(&self) -> KpResult<()> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Ok(());
        };
        for entry in entries.filter_map(Result::ok) {
            let p = entry.path();
            if p.file_stem().and_then(|s| s.to_str()) == Some("background") && p.is_file() {
                std::fs::remove_file(&p).map_err(|e| io_err("No se pudo quitar el fondo anterior", e))?;
            }
        }
        Ok(())
    }
}

/// ¿Los ajustes efectivos recogen la aceptación de la versión vigente de los términos? Comparación exacta:
/// ausente, vacía, de otro tipo o de una versión anterior/posterior cuenta como no aceptada.
pub fn terms_accepted_in(settings: &Value) -> bool {
    settings["termsAcceptedVersion"].as_str() == Some(CURRENT_TERMS_VERSION)
}

/// Error que devuelve el núcleo cuando se pide jugar sin haber aceptado los términos vigentes.
/// Código `Unknown` (no hay uno propio en `ErrorCode`) y `detail` = `TERMS_NOT_ACCEPTED`: es lo estable.
pub fn terms_not_accepted_error() -> KpError {
    KpError::new(
        ErrorCode::Unknown,
        format!("Debes aceptar los términos de uso vigentes (versión {CURRENT_TERMS_VERSION}) antes de jugar."),
    )
    .with_detail(TERMS_NOT_ACCEPTED_DETAIL)
}

impl Core {
    /// ¿Están aceptados los términos vigentes? Lee `settings.json`; si no se puede leer, el error se propaga
    /// (ante la duda no se juega).
    pub fn terms_accepted(&self) -> KpResult<bool> {
        Ok(terms_accepted_in(&self.settings_get()?))
    }

    /// `Ok` solo si los términos vigentes están aceptados; si no, `terms_not_accepted_error`.
    pub fn ensure_terms_accepted(&self) -> KpResult<()> {
        if self.terms_accepted()? {
            Ok(())
        } else {
            Err(terms_not_accepted_error())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core_in(root: &std::path::Path) -> Core {
        Core::new(root, None, 2).expect("core de prueba")
    }

    #[test]
    fn sin_cuenta_se_guardan_los_ajustes_sin_pedir_nombre() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        let saved = core.settings_set(json!({
            "minRamMb": 3072,
            "maxRamMb": 4096,
            "minRam": "3G",
            "maxRam": "4G",
            "language": "en",
            "theme": "azure",
            "username": "",
            "accountType": ""
        }));
        assert!(saved.is_ok(), "guardar sin cuenta debe funcionar: {:?}", saved.err().map(|e| e.message));
        let s = core.settings_get().unwrap();
        assert_eq!(s["minRamMb"], json!(3072));
        assert_eq!(s["language"], json!("en"));
        assert_eq!(s["username"], json!(""));
    }

    #[test]
    fn ajustes_y_cuenta_sobreviven_a_reabrir_el_nucleo() {
        let dir = tempfile::tempdir().unwrap();
        {
            let core = core_in(dir.path());
            core.settings_set(json!({
                "minRamMb": 3072,
                "maxRamMb": 6144,
                "language": "en",
                "theme": "azure",
                "javaArgs": "-XX:+UseG1GC",
                "eagerPrepareOnCreate": false,
                "accountType": "offline",
                "username": "Alex_01",
                "offlineAccounts": ["Alex_01", "bea"],
                "prefsMigrated": true,
                "autoInstallBaseDeps": false
            }))
            .unwrap();
        }
        let core = core_in(dir.path());
        let s = core.settings_get().unwrap();
        assert_eq!(s["minRamMb"], json!(3072));
        assert_eq!(s["maxRamMb"], json!(6144));
        assert_eq!(s["language"], json!("en"));
        assert_eq!(s["theme"], json!("azure"));
        assert_eq!(s["javaArgs"], json!("-XX:+UseG1GC"));
        assert_eq!(s["eagerPrepareOnCreate"], json!(false));
        assert_eq!(s["accountType"], json!("offline"));
        assert_eq!(s["username"], json!("Alex_01"));
        assert_eq!(s["offlineAccounts"], json!(["Alex_01", "bea"]));
        assert_eq!(s["prefsMigrated"], json!(true));
        assert_eq!(s["autoInstallBaseDeps"], json!(false));
    }

    #[test]
    fn instalar_dependencias_base_viene_activado_y_valida_booleano() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        assert_eq!(core.settings_get().unwrap()["autoInstallBaseDeps"], json!(true));
        assert!(core.settings_set(json!({ "autoInstallBaseDeps": "si" })).is_err());
        assert_eq!(core.settings_get().unwrap()["autoInstallBaseDeps"], json!(true));
    }

    #[test]
    fn nombre_offline_solo_se_valida_si_viene_uno() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        assert!(core.settings_set(json!({ "username": "a b" })).is_err());
        assert!(core.settings_set(json!({ "username": "ab" })).is_err());
        assert!(core.settings_set(json!({ "offlineAccounts": ["valido", "no-valido"] })).is_err());
        assert!(core.settings_set(json!({ "username": "" })).is_ok());
    }

    #[test]
    fn lista_offline_sin_duplicados_sin_distinguir_mayusculas() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        core.settings_set(json!({ "offlineAccounts": ["Alex", "alex", "Bea"] })).unwrap();
        assert_eq!(core.settings_get().unwrap()["offlineAccounts"], json!(["Alex", "Bea"]));
    }

    #[test]
    fn rechaza_ram_fuera_de_rango_o_minimo_mayor_que_maximo() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        assert!(core.settings_set(json!({ "minRamMb": 100 })).is_err());
        assert!(core.settings_set(json!({ "maxRamMb": 999999 })).is_err());
        core.settings_set(json!({ "minRamMb": 2048, "maxRamMb": 4096 })).unwrap();
        assert!(core.settings_set(json!({ "minRamMb": 8192 })).is_err(), "min > max debe rechazarse");
        // Lo guardado no cambia tras un rechazo.
        assert_eq!(core.settings_get().unwrap()["minRamMb"], json!(2048));
    }

    #[test]
    fn rechaza_tipo_de_cuenta_uuid_y_valores_raros() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        assert!(core.settings_set(json!({ "accountType": "premium" })).is_err());
        assert!(core.settings_set(json!({ "activeUuid": "xyz" })).is_err());
        assert!(core.settings_set(json!({ "language": "es\u{7}" })).is_err());
        assert!(core.settings_set(json!({ "javaArgs": "-Xa\u{0}b" })).is_err());
        assert!(core.settings_set(json!({ "prefsMigrated": "si" })).is_err());
        core.settings_set(json!({ "activeUuid": "0123456789ABCDEF0123456789abcdef" })).unwrap();
        assert_eq!(core.settings_get().unwrap()["activeUuid"], json!("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn las_claves_de_java_siguen_siendo_solo_del_nucleo() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        assert!(core.settings_set(json!({ "javaInstalls": {} })).is_err());
        assert!(core.settings_set(json!({ "approvedJavaBinaries": [] })).is_err());
    }

    #[test]
    fn resolucion_del_juego_valida_rangos_y_pareja() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        assert_eq!(core.settings_get().unwrap()["gameWidth"], json!(0));
        assert!(core.settings_set(json!({ "gameWidth": 100, "gameHeight": 720 })).is_err(), "ancho bajo el mínimo");
        assert!(core.settings_set(json!({ "gameWidth": 1280, "gameHeight": 99999 })).is_err(), "alto sobre el máximo");
        assert!(core.settings_set(json!({ "gameWidth": 1280 })).is_err(), "un solo lado no basta");
        assert!(core.settings_set(json!({ "gameWidth": "abc", "gameHeight": 720 })).is_err());
        assert!(core.settings_get().unwrap()["gameWidth"] == json!(0), "un rechazo no cambia lo guardado");
        core.settings_set(json!({ "gameWidth": "1280", "gameHeight": 720 })).unwrap();
        let s = core.settings_get().unwrap();
        assert_eq!(s["gameWidth"], json!(1280));
        assert_eq!(s["gameHeight"], json!(720));
        assert_eq!(configured_game_size(&s), Some((1280, 720)));
        core.settings_set(json!({ "gameWidth": 0, "gameHeight": 0 })).unwrap();
        assert_eq!(configured_game_size(&core.settings_get().unwrap()), None);
    }

    #[test]
    fn pantalla_completa_y_comportamiento_al_jugar_validados() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        assert_eq!(core.settings_get().unwrap()["onGameLaunch"], json!("keep"));
        assert_eq!(core.settings_get().unwrap()["gameFullscreen"], json!(false));
        assert!(core.settings_set(json!({ "gameFullscreen": "si" })).is_err());
        assert!(core.settings_set(json!({ "onGameLaunch": "cerrar" })).is_err());
        assert!(core.settings_set(json!({ "onGameLaunch": "" })).is_err());
        core.settings_set(json!({ "gameFullscreen": true, "onGameLaunch": "hide" })).unwrap();
        let s = core.settings_get().unwrap();
        assert_eq!(s["gameFullscreen"], json!(true));
        assert_eq!(s["onGameLaunch"], json!("hide"));
    }

    #[test]
    fn varias_partidas_a_la_vez_es_un_booleano_activado_por_defecto() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        assert_eq!(core.settings_get().unwrap()["allowMultipleGames"], json!(true));
        assert!(core.settings_set(json!({ "allowMultipleGames": "no" })).is_err());
        assert!(core.settings_set(json!({ "allowMultipleGames": 0 })).is_err());
        assert_eq!(core.settings_get().unwrap()["allowMultipleGames"], json!(true), "un rechazo no cambia lo guardado");
        core.settings_set(json!({ "allowMultipleGames": false })).unwrap();
        assert_eq!(core.settings_get().unwrap()["allowMultipleGames"], json!(false));
        core.settings_set(json!({ "allowMultipleGames": true })).unwrap();
        assert_eq!(core.settings_get().unwrap()["allowMultipleGames"], json!(true));
    }

    #[test]
    fn la_gpu_general_se_valida_y_la_instancia_la_sustituye() {
        use crate::gpu::GpuPreference;
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        assert_eq!(core.settings_get().unwrap()["gpuPreference"], json!("auto"));
        assert!(core.settings_set(json!({ "gpuPreference": "rtx" })).is_err());
        assert!(core.settings_set(json!({ "gpuPreference": 2 })).is_err());
        core.settings_set(json!({ "gpuPreference": "high" })).unwrap();

        let id = core.instances.create("gpu", "1.21.1", Default::default(), None, "1.21.1", 2048).unwrap().id;
        let plan = || core.plan_launch(&id, &Default::default()).unwrap().gpu;
        assert_eq!(plan(), GpuPreference::High, "sin valor propio usa la general");
        core.instance_set_gpu(&id, "low").unwrap();
        assert_eq!(plan(), GpuPreference::Low);
        assert!(core.instance_set_gpu(&id, "otra").is_err());
        assert_eq!(plan(), GpuPreference::Low, "un rechazo no cambia lo guardado");
        core.instance_set_gpu(&id, "").unwrap();
        assert_eq!(plan(), GpuPreference::High);
    }

    #[test]
    fn terminos_vigentes_solo_con_la_version_exacta() {
        assert!(terms_accepted_in(&json!({ "termsAcceptedVersion": CURRENT_TERMS_VERSION })));
        assert!(!terms_accepted_in(&json!({})));
        assert!(!terms_accepted_in(&json!({ "termsAcceptedVersion": "" })));
        assert!(!terms_accepted_in(&json!({ "termsAcceptedVersion": "0.2" })));
        assert!(!terms_accepted_in(&json!({ "termsAcceptedVersion": "9.9" })));
        assert!(!terms_accepted_in(&json!({ "termsAcceptedVersion": 0.3 })));
        assert!(!terms_accepted_in(&json!({ "termsAcceptedVersion": null })));
    }

    #[test]
    fn ensure_terms_accepted_rechaza_hasta_aceptar_la_version_vigente() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path());
        // Sin nada guardado: rechazado, con código y detalle estables.
        let e = core.ensure_terms_accepted().unwrap_err();
        assert_eq!(e.code, ErrorCode::Unknown);
        assert_eq!(e.detail.as_deref(), Some(TERMS_NOT_ACCEPTED_DETAIL));
        assert!(e.message.contains(CURRENT_TERMS_VERSION), "el mensaje cita la versión: {}", e.message);
        assert!(!core.terms_accepted().unwrap());
        // Una versión anterior tampoco vale.
        core.settings_set(json!({ "termsAcceptedVersion": "0.2", "termsAcceptedAt": "2026-11-30T12:00:00.000Z" })).unwrap();
        assert!(core.ensure_terms_accepted().is_err());
        // La vigente sí.
        core.settings_set(json!({ "termsAcceptedVersion": CURRENT_TERMS_VERSION, "termsAcceptedAt": "2026-12-01T12:00:00.000Z" })).unwrap();
        assert!(core.terms_accepted().unwrap());
        core.ensure_terms_accepted().unwrap();
        // Vaciar la aceptación la revoca.
        core.settings_set(json!({ "termsAcceptedVersion": "" })).unwrap();
        assert!(core.ensure_terms_accepted().is_err());
    }
}

#[cfg(test)]
mod recovered_tests {
    use super::*;

    #[test]
    fn el_aviso_de_restauracion_sobrevive_a_la_primera_lectura() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::new(dir.path(), None, 2).expect("core de prueba");
        core.settings_set(json!({ "theme": "azure" })).unwrap();
        core.settings_set(json!({ "theme": "forest" })).unwrap(); // la copia es la última escritura válida
        std::fs::write(dir.path().join("settings.json"), b"{\"theme\": ").unwrap();
        // El arranque del backend lee primero y consume la restauración...
        assert!(core.settings_get().unwrap()["settingsRecovered"] == json!(true));
        // ...y la interfaz, que lee después, debe poder avisar igualmente.
        let ui = core.settings_get().unwrap();
        assert_eq!(ui["settingsRecovered"], json!(true));
        assert_eq!(ui["theme"], json!("forest"));
    }
}
