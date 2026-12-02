//! Escritura atómica de archivos y candados por recurso (ruta).
//!
//! Un único escritor para todo el proyecto: temporal **único** por intento
//! (`<archivo>.<pid>-<n>.tmp`), `fsync` y `rename`. Dos escritores nunca comparten el temporal, así
//! que uno no puede truncar al otro. Para los ciclos leer-modificar-escribir, `with_path_lock`
//! serializa por ruta dentro del proceso (los candados son síncronos: no deben retenerse a través
//! de un `.await`, y no son reentrantes).

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
type LockMap = Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>;
static LOCKS: OnceLock<LockMap> = OnceLock::new();

/// Ruta del temporal único para `path`.
fn unique_tmp(path: &Path) -> PathBuf {
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}-{}.tmp", std::process::id(), n));
    PathBuf::from(tmp)
}

/// Escribe `bytes` en `path` de forma atómica: temporal único en la misma carpeta, `sync_all` y
/// `rename`. Si falla, borra el temporal. No crea carpetas.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = unique_tmp(path);
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        rename_with_retry(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `rename` con 3 reintentos cortos ante un bloqueo transitorio del destino (en Windows, un antivirus o un
/// indexador con el archivo abierto devuelve acceso denegado o violación de uso compartido). El original
/// queda intacto mientras tanto; si tras los reintentos sigue fallando, se devuelve el último error.
fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut attempt = 0u32;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                // 5 = ACCESS_DENIED, 32 = SHARING_VIOLATION, 33 = LOCK_VIOLATION.
                let transient = cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33));
                if !transient || attempt >= 3 {
                    return Err(e);
                }
                attempt += 1;
                std::thread::sleep(Duration::from_millis(25 * u64::from(attempt)));
            }
        }
    }
}

/// ¿El nombre es de un temporal de `atomic_write` (`<archivo>.<pid>-<n>.tmp`)?
fn is_atomic_tmp_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".tmp") else {
        return false;
    };
    let Some((base, tag)) = stem.rsplit_once('.') else {
        return false;
    };
    let Some((pid, n)) = tag.split_once('-') else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
    !base.is_empty() && digits(pid) && digits(n)
}

/// Borra de `dir` (sin recursión) los temporales huérfanos de `atomic_write` que llevan más de `min_age` sin
/// tocarse: restos de un cierre brusco entre crear el temporal y renombrarlo. Solo archivos normales con el
/// patrón exacto `<archivo>.<pid>-<n>.tmp`; un temporal reciente (escritura en curso) no se toca.
/// Devuelve cuántos borró. Los errores se ignoran (limpieza de mejor esfuerzo).
pub fn sweep_stale_tmp(dir: &Path, min_age: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !is_atomic_tmp_name(name) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_file() {
            continue;
        }
        let old_enough = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age >= min_age);
        if old_enough && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Clave estable del recurso: la carpeta padre canonizada (si existe) más el nombre del archivo.
fn lock_key(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => match std::fs::canonicalize(parent) {
            Ok(p) => p.join(name),
            Err(_) => path.to_path_buf(),
        },
        _ => path.to_path_buf(),
    }
}

/// Ejecuta `f` con el candado del recurso `path` (uno por ruta, dentro del proceso). No es
/// reentrante: `f` no puede volver a pedir el candado de la misma ruta.
pub fn with_path_lock<T>(path: &Path, f: impl FnOnce() -> T) -> T {
    let lock = {
        let mut map = LOCKS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        map.entry(lock_key(path)).or_default().clone()
    };
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_and_leaves_no_tmp() {
        let dir = std::env::temp_dir().join(format!("kp-atomic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.json");
        atomic_write(&p, b"uno").unwrap();
        atomic_write(&p, b"dos").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"dos");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sweep_borra_solo_temporales_huerfanos_antiguos() {
        let dir = std::env::temp_dir().join(format!("kp-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = |name: &str| {
            let f = std::fs::File::create(dir.join(name)).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(7200)).unwrap();
        };
        old("settings.json.4242-7.tmp"); // huérfano antiguo: se borra
        old("instance.json.1-0.tmp"); // idem
        old("notas.tmp"); // no sigue el patrón: se conserva
        old("a.json.abc-1.tmp"); // pid no numérico: se conserva
        old(".4-1.tmp"); // sin nombre base: se conserva
        old("settings.json"); // archivo real: se conserva
        std::fs::File::create(dir.join("reciente.json.9-9.tmp")).unwrap(); // reciente: escritura en curso
        let removed = sweep_stale_tmp(&dir, Duration::from_secs(3600));
        assert_eq!(removed, 2);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, vec![".4-1.tmp", "a.json.abc-1.tmp", "notas.tmp", "reciente.json.9-9.tmp", "settings.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
