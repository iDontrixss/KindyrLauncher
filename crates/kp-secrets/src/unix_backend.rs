//! Origen de la clave de cifrado en Linux y otros Unix (sin DPAPI).
//!
//! Diseño, de mejor a peor protección:
//! 1. **Llavero del sistema (Secret Service: GNOME Keyring, KWallet, KeePassXC...)**: una clave AES-256
//!    aleatoria vive en el llavero y los datos se cifran con AES-256-GCM. Se accede con la herramienta
//!    `secret-tool` (paquete `libsecret-tools`) porque no hay ningún cliente de Secret Service entre las
//!    dependencias disponibles sin red. Sin la herramienta, sin D-Bus de sesión o con el llavero bloqueado
//!    sin respuesta, se pasa al punto 2.
//! 2. **Archivo de clave**: `<carpeta de datos>/.kindyr-keys/master.key` (carpeta 0700, archivo 0600) con
//!    la clave aleatoria. Aquí la protección depende SOLO de los permisos del sistema de archivos: quien
//!    pueda leer la carpeta de datos como este usuario (o como root) puede descifrar. Es el mismo nivel
//!    que ofrece la mayoría de launchers de Linux; protege de copias accidentales del `accounts.dat` suelto
//!    pero no de malware que corra como el usuario.
//!
//! `KINDYR_NO_KEYRING=1` fuerza el punto 2 (útil en CI y entornos sin llavero). El esquema usado queda
//! escrito en el blob, así que un blob se descifra siempre con la clave con la que se cifró.

use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use kp_types::{KpError, KpResult};

use crate::auth;
use crate::soft::{self, SCHEME_FILE, SCHEME_KEYRING};

const KEY_DIR_NAME: &str = ".kindyr-keys";
const KEY_FILE_NAME: &str = "master.key";
/// Plazo para `secret-tool` (un llavero bloqueado puede mostrar un diálogo de desbloqueo).
const KEYRING_TIMEOUT: Duration = Duration::from_secs(30);

/// Carpeta de datos por defecto (la misma que usa Tauri en Linux): `$XDG_DATA_HOME` o `~/.local/share`,
/// más `com.kindyr.launcher`. Solo para `protect`/`unprotect` sin carpeta explícita.
pub(crate) fn default_key_dir() -> PathBuf {
    let abs = |v: std::ffi::OsString| Some(PathBuf::from(v)).filter(|p| p.is_absolute());
    let base = std::env::var_os("XDG_DATA_HOME")
        .and_then(abs)
        .or_else(|| std::env::var_os("HOME").and_then(abs).map(|h| h.join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("com.kindyr.launcher")
}

fn io_err(what: &str, e: &std::io::Error) -> KpError {
    KpError::from_io(what, e)
}

/// Bytes aleatorios del sistema (`/dev/urandom`).
pub(crate) fn random_bytes<const N: usize>() -> KpResult<[u8; N]> {
    let mut buf = [0u8; N];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .map_err(|e| io_err("No se pudo obtener aleatoriedad del sistema", &e))?;
    Ok(buf)
}

// ------------------------------------------------------------ archivo de clave

fn key_file_path(dir: &Path) -> PathBuf {
    dir.join(KEY_DIR_NAME).join(KEY_FILE_NAME)
}

fn ensure_private_dir(path: &Path) -> KpResult<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|e| io_err("No se pudo crear la carpeta de la clave de cifrado", &e))?;
    // Si ya existía con otros permisos, se aprietan (mejor esfuerzo).
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    Ok(())
}

fn read_key_file(path: &Path) -> KpResult<Option<[u8; 32]>> {
    let raw = match std::fs::read(path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_err("No se pudo leer la clave de cifrado", &e)),
    };
    let key: [u8; 32] = raw.as_slice().try_into().map_err(|_| auth("El archivo de la clave de cifrado está dañado."))?;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    Ok(Some(key))
}

/// Lee la clave del archivo; con `create` la genera si no existe (modo 0600 desde el primer byte).
fn file_key(dir: &Path, create: bool) -> KpResult<Option<[u8; 32]>> {
    let path = key_file_path(dir);
    if let Some(k) = read_key_file(&path)? {
        return Ok(Some(k));
    }
    if !create {
        return Ok(None);
    }
    ensure_private_dir(path.parent().unwrap_or(dir))?;
    let key = random_bytes::<32>()?;
    match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path) {
        Ok(mut f) => {
            f.write_all(&key)
                .and_then(|_| f.sync_all())
                .map_err(|e| {
                    let _ = std::fs::remove_file(&path);
                    io_err("No se pudo guardar la clave de cifrado", &e)
                })?;
            Ok(Some(key))
        }
        // Otro hilo o proceso la creó justo antes: se usa esa.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => read_key_file(&path),
        Err(e) => Err(io_err("No se pudo crear la clave de cifrado", &e)),
    }
}

// ------------------------------------------------------------------ llavero

enum Keyring {
    Found([u8; 32]),
    /// El llavero responde y no hay clave guardada.
    Missing,
    /// Sin `secret-tool`, sin D-Bus, bloqueado, caducado o respuesta inesperada.
    Unavailable,
}

fn keyring_enabled() -> bool {
    std::env::var_os("KINDYR_NO_KEYRING").is_none()
}

/// Clave ya obtenida del llavero en este proceso (evita lanzar `secret-tool` en cada guardado).
static KEYRING_CACHE: Mutex<Option<[u8; 32]>> = Mutex::new(None);
/// Una vez que el llavero no responde, no se vuelve a intentar en este proceso (evita esperas repetidas).
static KEYRING_DEAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct ToolOut {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Ejecuta `secret-tool` con plazo. `None` si no existe, no arranca o se agota el plazo.
fn run_secret_tool(args: &[&str], stdin: Option<&[u8]>) -> Option<ToolOut> {
    let mut cmd = Command::new("secret-tool");
    cmd.args(args)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Dentro de un AppImage, que secret-tool no cargue bibliotecas empaquetadas.
    kp_types::child_env::sanitize_command(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    if let (Some(data), Some(mut si)) = (stdin, child.stdin.take()) {
        if si.write_all(data).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        // Se cierra aquí para que `store` vea el fin de la entrada.
        drop(si);
    }
    let deadline = Instant::now() + KEYRING_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    if let Some(o) = child.stdout.take() {
        let _ = o.take(4096).read_to_end(&mut stdout);
    }
    if let Some(e) = child.stderr.take() {
        let _ = e.take(4096).read_to_end(&mut stderr);
    }
    Some(ToolOut { code: status.code(), stdout, stderr })
}

const ATTRS: [&str; 4] = ["service", "kindyr-launcher", "kind", "secrets-master-key"];

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn hex_decode_32(s: &str) -> Option<[u8; 32]> {
    let s = s.trim();
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn keyring_lookup() -> Keyring {
    if KEYRING_DEAD.load(std::sync::atomic::Ordering::Relaxed) {
        return Keyring::Unavailable;
    }
    if let Some(k) = *KEYRING_CACHE.lock().unwrap_or_else(|e| e.into_inner()) {
        return Keyring::Found(k);
    }
    let mut args = vec!["lookup"];
    args.extend_from_slice(&ATTRS);
    let Some(out) = run_secret_tool(&args, None) else {
        KEYRING_DEAD.store(true, std::sync::atomic::Ordering::Relaxed);
        return Keyring::Unavailable;
    };
    if out.code == Some(0) {
        return match hex_decode_32(&String::from_utf8_lossy(&out.stdout)) {
            Some(k) => {
                *KEYRING_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(k);
                Keyring::Found(k)
            }
            None => Keyring::Unavailable,
        };
    }
    // `secret-tool lookup` sin coincidencia sale con 1 y sin escribir nada; cualquier otro fallo (sin D-Bus,
    // llavero cerrado) escribe un mensaje por stderr. Solo en el primer caso se crea una clave nueva.
    if out.code == Some(1) && out.stdout.is_empty() && out.stderr.iter().all(|b| b.is_ascii_whitespace()) {
        Keyring::Missing
    } else {
        Keyring::Unavailable
    }
}

fn keyring_store(key: &[u8; 32]) -> bool {
    let mut args = vec!["store", "--label=KindyrLauncher"];
    args.extend_from_slice(&ATTRS);
    // No se rellena la caché aquí: `keyring_key_for_encrypt` relee la clave del llavero para confirmarla.
    matches!(run_secret_tool(&args, Some(hex_encode(key).as_bytes())), Some(o) if o.code == Some(0))
}

/// Clave del llavero para cifrar: la existente o una nueva guardada allí. `None` si no se puede usar.
fn keyring_key_for_encrypt() -> Option<[u8; 32]> {
    match keyring_lookup() {
        Keyring::Found(k) => Some(k),
        Keyring::Missing => {
            let k = random_bytes::<32>().ok()?;
            // Se comprueba que quedó guardada: si no, no se usa (el blob sería irrecuperable).
            if keyring_store(&k) && matches!(keyring_lookup(), Keyring::Found(f) if f == k) {
                Some(k)
            } else {
                None
            }
        }
        Keyring::Unavailable => None,
    }
}

// ------------------------------------------------------------------ API interna

/// Cifra. `use_keyring = false` fuerza el archivo de clave en `dir` (tests y `KINDYR_NO_KEYRING`).
pub(crate) fn protect_with(dir: &Path, use_keyring: bool, plain: &[u8]) -> KpResult<Vec<u8>> {
    let keyring = if use_keyring { keyring_key_for_encrypt() } else { None };
    let (scheme, key) = match keyring {
        Some(k) => (SCHEME_KEYRING, k),
        None => {
            let k = file_key(dir, true)?.ok_or_else(|| auth("No se pudo obtener la clave de cifrado."))?;
            (SCHEME_FILE, k)
        }
    };
    soft::seal(&key, scheme, random_bytes::<12>()?, plain)
}

/// Descifra con la clave que indique el propio blob.
pub(crate) fn unprotect_with(dir: &Path, blob: &[u8]) -> KpResult<Vec<u8>> {
    let key = match soft::scheme_of(blob)? {
        SCHEME_KEYRING => match keyring_lookup() {
            Keyring::Found(k) => k,
            // `Io` y no `Auth`: un llavero bloqueado o sin D-Bus suele ser pasajero, y con `Auth` el gestor de
            // cuentas apartaría `accounts.dat` como dañado (ver `read_for_write` en kp-core).
            _ => {
                return Err(KpError::new(
                    kp_types::ErrorCode::Io,
                    "No se pudo leer la clave de cifrado del llavero del sistema (¿está bloqueado o falta secret-tool?).",
                ))
            }
        },
        SCHEME_FILE => file_key(dir, false)?
            .ok_or_else(|| auth("Falta el archivo de la clave de cifrado; los datos guardados no se pueden leer."))?,
        _ => return Err(auth("Esquema de cifrado desconocido.")),
    };
    soft::open(&key, blob)
}

pub(crate) fn protect_in(dir: &Path, plain: &[u8]) -> KpResult<Vec<u8>> {
    protect_with(dir, keyring_enabled(), plain)
}

pub(crate) fn unprotect_in(dir: &Path, blob: &[u8]) -> KpResult<Vec<u8>> {
    unprotect_with(dir, blob)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta_con_archivo_de_clave() {
        let d = tempfile::tempdir().unwrap();
        let blob = protect_with(d.path(), false, b"secreto-ABC").unwrap();
        assert!(!blob.windows(11).any(|w| w == b"secreto-ABC"));
        assert_eq!(unprotect_with(d.path(), &blob).unwrap(), b"secreto-ABC");
        // Se reutiliza la misma clave: un segundo cifrado también se descifra.
        let blob2 = protect_with(d.path(), false, b"otro").unwrap();
        assert_eq!(unprotect_with(d.path(), &blob2).unwrap(), b"otro");
        assert_ne!(blob, blob2);
    }

    #[test]
    fn permisos_0600_en_archivo_y_0700_en_carpeta() {
        let d = tempfile::tempdir().unwrap();
        protect_with(d.path(), false, b"x").unwrap();
        let kf = key_file_path(d.path());
        let fmode = std::fs::metadata(&kf).unwrap().permissions().mode() & 0o777;
        let dmode = std::fs::metadata(kf.parent().unwrap()).unwrap().permissions().mode() & 0o777;
        assert_eq!(fmode, 0o600);
        assert_eq!(dmode, 0o700);
    }

    #[test]
    fn archivo_de_clave_con_permisos_flojos_se_aprieta() {
        let d = tempfile::tempdir().unwrap();
        protect_with(d.path(), false, b"x").unwrap();
        let kf = key_file_path(d.path());
        std::fs::set_permissions(&kf, std::fs::Permissions::from_mode(0o644)).unwrap();
        let blob = protect_with(d.path(), false, b"y").unwrap();
        assert_eq!(unprotect_with(d.path(), &blob).unwrap(), b"y");
        assert_eq!(std::fs::metadata(&kf).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn sin_archivo_de_clave_no_se_descifra_ni_se_crea_otro() {
        let d = tempfile::tempdir().unwrap();
        let blob = protect_with(d.path(), false, b"x").unwrap();
        std::fs::remove_file(key_file_path(d.path())).unwrap();
        assert!(unprotect_with(d.path(), &blob).is_err());
        assert!(!key_file_path(d.path()).exists());
    }

    #[test]
    fn clave_dañada_es_err() {
        let d = tempfile::tempdir().unwrap();
        let blob = protect_with(d.path(), false, b"x").unwrap();
        std::fs::write(key_file_path(d.path()), b"corta").unwrap();
        assert!(unprotect_with(d.path(), &blob).is_err());
    }

    #[test]
    fn hex_de_clave() {
        let k = [0xABu8; 32];
        assert_eq!(hex_decode_32(&hex_encode(&k)), Some(k));
        assert_eq!(hex_decode_32("zz"), None);
        assert_eq!(hex_decode_32(&format!("{}\n", hex_encode(&k))), Some(k));
    }
}
