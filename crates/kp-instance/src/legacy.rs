//! Lectura de solo lectura de las instancias que guarda la versión Electron actual.
//!
//! Formato deducido del CÓDIGO FUENTE del launcher Electron (no de datos reales del usuario).
//! Referencias relativas a `C:\KindyrLauncher\main\`:
//!
//! - Archivo: `<appData>/KindyrLauncher/instances.json`, un ARRAY JSON plano de objetos
//!   (`instances-store.js:52-54` ruta; `instances-store.js:84` `Array.isArray(data)`).
//!   Si no es un array, Electron lo trata como corrupto (`instances-store.js:85-88`).
//! - Carpeta de cada instancia: `<dataRoot>/instances/<id>/` (`instances-store.js:22-24`).
//! - Carpeta de juego: `<dataRoot>/instances/<id>/minecraft` (`instances-store.js:26-27`).
//!   Dentro: mods, plugins, datapacks, resourcepacks, shaderpacks, saves, logs
//!   (`instances-store.js:152`), y `launcher-logs` fuera de `minecraft` (`instances-store.js:155`).
//!
//! Campos de cada objeto (escritos por `instance-create.js:39-49` y por `ipc/import-pack.js:302-312`):
//!
//! - `id`: `instance-create.js:26-27` (`sanitizeInstanceId` de `util.js:56`: minúsculas,
//!   solo `[a-z0-9._-]`, máx. 60). Modpacks: `ipc/import-pack.js:49`. Ver `is_safe_id`.
//! - `name`: `instance-create.js:37` (sin control, máx. 48). Por defecto `Minecraft <v>` o
//!   `<Loader> <v>` (`instance-create.js:34-36`). Modpacks: `project.title` (`install/modrinth.js:219`).
//! - `version`: versión de Minecraft (`instance-create.js:42`; `import-pack.js:305`).
//!   Valor `"unknown"` cuando no se pudo detectar (`import-pack.js:289`, `:239`); se trata como ausente.
//! - `loader`: `instance-create.js:20` y `:254`. Valores: vanilla, fabric, forge, neoforge, quilt.
//! - `loaderVersion`: `instance-create.js:44`; vacío en vanilla (`import-pack.js:307`). Puede faltar
//!   en instancias no resueltas aún (`instance-create.js:130-144` la rellena después): entonces `None`.
//! - `memoryMinMb` / `memoryMaxMb`: `ipc/instances.js:208-213` (rango 512-32768) y `:234-235`.
//!   No existe un campo `memoryMb`. Se usa `memoryMaxMb`; `null` o ausente da `None`.
//! - `icon`: `instance-create.js:50-54` y `ipc/instances.js:184-186`. Forma `{ file: <ruta absoluta> }`
//!   o `{ fa, bg }` (preset). Forma legada: `file` con solo el nombre base, resuelto contra la
//!   carpeta de la instancia y descartado si no existe (`instances-store.js:106-121`).
//! - `projectId` / `slug`: modpacks de Modrinth (`install/modrinth.js:226-227`) y CurseForge
//!   (`install/curseforge.js:178-179`). Se borran al desvincular (`ipc/instances.js:295-297`).
//!   `modpack_project` usa `projectId` y, si falta, `slug`.
//! - `type`, `source`, `versionType`, `createdAt`, `updatedAt`, `versionId`, `javaHome`,
//!   `javaArgs`, `memoryMinMb`, `xmclVersionId`: se mapean para poder adoptarlas (`adopt.rs`).
//!   Electron no guarda resolución, grupo, última partida ni tiempo jugado.

use std::fs;
use std::path::{Path, PathBuf};

use kp_types::{ErrorCode, KpError, KpResult};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::instance::Loader;

/// Nombre del archivo dentro de la carpeta de datos de Electron (`instances-store.js:52-54`).
const LEGACY_FILE: &str = "instances.json";
/// Subcarpeta de instancias (`instances-store.js:23`).
const LEGACY_INSTANCES_DIR: &str = "instances";
/// Carpeta de juego dentro de cada instancia (`instances-store.js:27`).
const LEGACY_GAME_DIR: &str = "minecraft";
/// Límite de nombre (`instance-create.js:37`).
const LEGACY_MAX_NAME_CHARS: usize = 48;
/// Rango de memoria aceptado (`ipc/instances.js:211`).
const LEGACY_MIN_MEMORY_MB: u64 = 512;
const LEGACY_MAX_MEMORY_MB: u64 = 32768;
/// Límite de longitud de id razonable para aceptar (Electron genera como mucho 60, `util.js:57`).
const LEGACY_MAX_ID_LEN: usize = 128;

/// Una instancia tal como la guarda la versión Electron, ya normalizada. Solo lectura: nunca se escribe en la carpeta de origen.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyInstance {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub loader: Loader,
    pub loader_version: Option<String>,
    /// Carpeta del juego de esa instancia: `<dataRoot>/instances/<id>/minecraft`.
    pub game_dir: PathBuf,
    pub game_dir_exists: bool,
    pub memory_mb: Option<u32>,
    pub modpack_project: Option<String>,
    /// Ruta absoluta del icono de archivo, o `fa:<nombre>` para un preset de Font Awesome.
    pub icon: Option<String>,
    /// Color `#rrggbb` del preset de icono (`instance-create.js:53`).
    pub icon_color: Option<String>,
    /// `memoryMinMb` (`ipc/instances.js:234`).
    pub memory_min_mb: Option<u32>,
    /// `javaHome` por instancia (`ipc/instances.js:236`); vacío = automático.
    pub java_home: Option<String>,
    /// `javaArgs` por instancia (`ipc/instances.js:239`).
    pub java_args: Option<String>,
    /// `versionType` (`instance-create.js:43`).
    pub version_type: Option<String>,
    /// `type`: vanilla, loader o modpack (`instance-create.js:46`).
    pub kind: Option<String>,
    /// `source` del modpack: modrinth o curseforge (`install/modrinth.js:225`).
    pub source: Option<String>,
    pub modpack_slug: Option<String>,
    /// `versionId` del modpack (`install/modrinth.js:228`).
    pub modpack_version_id: Option<String>,
    /// Perfil de versión ya instalado por XMCL (`xmcl-tasks.js:307`): id real en `versions/`.
    pub xmcl_version_id: Option<String>,
    /// `createdAt` / `updatedAt` en ms Unix (ISO-8601 en Electron).
    pub created_at_ms: Option<u64>,
    pub updated_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyScan {
    pub instances: Vec<LegacyInstance>,
    /// Entradas que no se pudieron interpretar, con el motivo (sin abortar el resto).
    pub skipped: Vec<String>,
}

/// Lee `<electron_data_dir>/instances.json` y normaliza. Archivo inexistente -> Ok con listas vacías. JSON corrupto -> Err(InstanceInvalid). Loader desconocido o campos imprescindibles ausentes -> esa entrada va a `skipped`.
pub fn scan_legacy(electron_data_dir: &Path) -> KpResult<LegacyScan> {
    let file = electron_data_dir.join(LEGACY_FILE);
    let raw = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(LegacyScan::default()),
        Err(e) => return Err(KpError::from_io("No se pudo leer instances.json", &e)),
    };
    let data: Value = serde_json::from_slice(&raw)
        .map_err(|e| invalid(format!("instances.json es inválido: {e}")))?;
    let Value::Array(entries) = data else {
        return Err(invalid("instances.json no contiene una lista de instancias"));
    };

    let mut scan = LegacyScan::default();
    for (index, entry) in entries.iter().enumerate() {
        match normalize_entry(electron_data_dir, entry) {
            Ok(instance) => {
                if scan.instances.iter().any(|i| i.id == instance.id) {
                    scan.skipped.push(format!("entrada {index} ('{}'): id duplicado", instance.id));
                } else {
                    scan.instances.push(instance);
                }
            }
            Err(reason) => scan.skipped.push(format!("entrada {index}: {reason}")),
        }
    }
    Ok(scan)
}

fn invalid(msg: impl Into<String>) -> KpError {
    KpError::new(ErrorCode::InstanceInvalid, msg)
}

/// Id seguro para usarlo como nombre de carpeta: solo `[A-Za-z0-9._+-]`, sin `..`,
/// sin separadores ni `:`. Rechaza también `.` y `..` solos.
fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= LEGACY_MAX_ID_LEN
        && id != "."
        && !id.contains("..")
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
}

fn parse_loader(raw: &str) -> Option<Loader> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "vanilla" => Some(Loader::Vanilla),
        "fabric" => Some(Loader::Fabric),
        "quilt" => Some(Loader::Quilt),
        "forge" => Some(Loader::Forge),
        "neoforge" => Some(Loader::Neoforge),
        _ => None,
    }
}

/// Texto no vacío de un campo. Acepta también números (algunos ids de CurseForge se guardaron así).
fn text_field(obj: &Map<String, Value>, key: &str) -> Option<String> {
    let text = match obj.get(key)? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Quita caracteres de control y recorta a 48 caracteres (`instance-create.js:37`).
fn clean_name(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(LEGACY_MAX_NAME_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}

fn normalize_entry(data_dir: &Path, entry: &Value) -> Result<LegacyInstance, String> {
    let obj = entry.as_object().ok_or("no es un objeto")?;

    let id = text_field(obj, "id").ok_or("falta 'id'")?;
    if !is_safe_id(&id) {
        return Err(format!("id no válido {id:?} (separadores o '..')"));
    }

    let mc_version = text_field(obj, "version")
        .filter(|v| v != "unknown")
        .ok_or_else(|| format!("'{id}': falta la versión de Minecraft"))?;

    let loader_raw = text_field(obj, "loader").ok_or_else(|| format!("'{id}': falta 'loader'"))?;
    let loader = parse_loader(&loader_raw)
        .ok_or_else(|| format!("'{id}': loader desconocido {loader_raw:?}"))?;

    // Vanilla siempre guarda loaderVersion vacío (import-pack.js:307): se ignora cualquier valor.
    let loader_version = if loader == Loader::Vanilla {
        None
    } else {
        text_field(obj, "loaderVersion")
    };

    let name = clean_name(&text_field(obj, "name").unwrap_or_default());
    let name = if name.is_empty() { id.clone() } else { name };

    let instance_dir = data_dir.join(LEGACY_INSTANCES_DIR).join(&id);
    let game_dir = instance_dir.join(LEGACY_GAME_DIR);
    let game_dir_exists = game_dir.is_dir();

    let memory_mb = obj
        .get("memoryMaxMb")
        .and_then(Value::as_u64)
        .filter(|mb| (LEGACY_MIN_MEMORY_MB..=LEGACY_MAX_MEMORY_MB).contains(mb))
        .map(|mb| mb as u32);

    let modpack_project = text_field(obj, "projectId").or_else(|| text_field(obj, "slug"));

    let icon = legacy_icon(obj.get("icon"), &instance_dir);

    Ok(LegacyInstance {
        id,
        name,
        mc_version,
        loader,
        loader_version,
        game_dir,
        game_dir_exists,
        memory_mb,
        modpack_project,
        icon,
        icon_color: obj
            .get("icon")
            .and_then(Value::as_object)
            .and_then(|i| i.get("bg"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|c| is_hex_color(c))
            .map(str::to_string),
        memory_min_mb: obj
            .get("memoryMinMb")
            .and_then(Value::as_u64)
            .filter(|mb| (LEGACY_MIN_MEMORY_MB..=LEGACY_MAX_MEMORY_MB).contains(mb))
            .map(|mb| mb as u32),
        java_home: text_field(obj, "javaHome"),
        java_args: text_field(obj, "javaArgs"),
        version_type: text_field(obj, "versionType"),
        kind: text_field(obj, "type"),
        source: text_field(obj, "source"),
        modpack_slug: text_field(obj, "slug"),
        modpack_version_id: text_field(obj, "versionId"),
        xmcl_version_id: text_field(obj, "xmclVersionId").filter(|v| crate::is_safe_component(v)),
        created_at_ms: text_field(obj, "createdAt").and_then(|s| parse_iso_ms(&s)),
        updated_at_ms: text_field(obj, "updatedAt").and_then(|s| parse_iso_ms(&s)),
    })
}

fn is_hex_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parsea `YYYY-MM-DDTHH:MM:SS[.mmm]Z` (lo que escribe `Date#toISOString`) a ms Unix.
fn parse_iso_ms(s: &str) -> Option<u64> {
    let b = s.trim().as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !(b[10] == b'T' || b[10] == b' ') {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        std::str::from_utf8(b.get(r)?).ok()?.parse::<i64>().ok()
    };
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    let millis = if b.get(19) == Some(&b'.') {
        let digits: String = b[20..].iter().take_while(|c| c.is_ascii_digit()).take(3).map(|&c| c as char).collect();
        format!("{digits:0<3}").parse::<i64>().ok()?
    } else {
        0
    };
    // Días desde 1970-01-01 (algoritmo civil de Howard Hinnant, dominio público).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let ms = ((days * 24 + hh) * 60 + mm) * 60 + ss;
    u64::try_from(ms * 1000 + millis).ok()
}

/// Icono: `{file}` absoluto tal cual (`instance-create.js:52`); `{file}` con solo el nombre base
/// se resuelve contra la carpeta de la instancia y se descarta si no existe
/// (`instances-store.js:106-121`); `{fa}` se devuelve como `fa:<nombre>` (`instance-create.js:53`).
fn legacy_icon(raw: Option<&Value>, instance_dir: &Path) -> Option<String> {
    let obj = raw?.as_object()?;
    if let Some(file) = obj.get("file").and_then(Value::as_str).filter(|f| !f.trim().is_empty()) {
        let path = Path::new(file.trim());
        if path.is_absolute() {
            return Some(path.to_string_lossy().into_owned());
        }
        let base = path.file_name()?;
        let candidate = instance_dir.join(base);
        return candidate.is_file().then(|| candidate.to_string_lossy().into_owned());
    }
    let fa = obj.get("fa").and_then(Value::as_str).map(str::trim).filter(|f| !f.is_empty())?;
    Some(format!("fa:{fa}"))
}
