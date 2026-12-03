//! Natives del formato antiguo: extracción de los jars de clasificador a `natives/<versión>/`.
//!
//! La extracción es idempotente: al terminar se escribe un marcador con una huella de los jars
//! (ruta, tamaño y exclusiones). Si la huella coincide no se vuelve a extraer nada.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use kp_types::{ErrorCode, KpError, KpResult};

use crate::resolve::invalid;

/// Archivo marcador dentro del directorio de natives.
pub const MARKER: &str = ".kp-natives";
/// Límite del total de bytes extraídos por jar.
pub const MAX_EXTRACTED_BYTES: u64 = 256 * 1024 * 1024;
/// Límite de entradas por jar.
pub const MAX_ENTRIES: usize = 4096;

/// Jar de natives (ya descargado en `libraries/`) y prefijos de entrada que no se extraen.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NativeSpec {
    pub jar: PathBuf,
    pub exclude: Vec<String>,
}

pub fn marker_path(dir: &Path) -> PathBuf {
    dir.join(MARKER)
}

/// Huella esperada, o `None` si algún jar no existe todavía.
fn fingerprint(specs: &[NativeSpec]) -> Option<String> {
    let mut lines = Vec::with_capacity(specs.len());
    for s in specs {
        let len = std::fs::metadata(&s.jar).ok().filter(|m| m.is_file())?.len();
        let file = s.jar.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        lines.push(format!("{file}|{len}|{}", s.exclude.join(",")));
    }
    lines.sort();
    Some(lines.join("\n"))
}

/// `true` si no hace falta extraer nada (sin specs, o marcador vigente).
pub fn is_complete(dir: &Path, specs: &[NativeSpec]) -> bool {
    if specs.is_empty() {
        return true;
    }
    match (fingerprint(specs), std::fs::read_to_string(marker_path(dir))) {
        (Some(want), Ok(have)) => want == have,
        _ => false,
    }
}

/// Huella corta (FNV-1a de 64 bits en hexadecimal) para nombrar el directorio alternativo.
fn short_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Directorio alternativo `<dir>-<huella>` (hermano de `dir`), inmutable por contenido: se usa cuando `dir`
/// no se puede rehacer porque un juego abierto tiene archivos cargados (en Windows las DLL en uso no se borran).
fn alt_dir(dir: &Path, want: &str) -> PathBuf {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    dir.with_file_name(format!("{name}-{}", short_hash(want)))
}

/// Directorio de natives vigente para `specs`: `dir` o, si este está obsoleto y hubo que usar el alternativo,
/// `<dir>-<huella>`. `None` si ninguno está completo (falta extraer).
pub fn complete_dir(dir: &Path, specs: &[NativeSpec]) -> Option<PathBuf> {
    if is_complete(dir, specs) {
        return Some(dir.to_path_buf());
    }
    let alt = alt_dir(dir, &fingerprint(specs)?);
    is_complete(&alt, specs).then_some(alt)
}

/// Entrada de zip segura: relativa, con `/`, sin `..`, unidades ni caracteres de control.
fn safe_entry(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.chars().any(|c| c == '\\' || c == ':' || c.is_control())
        && !name.split('/').any(|c| c == "..")
}

/// Extrae todos los jars en `dir` si hace falta. Devuelve `true` si extrajo algo.
pub fn ensure_extracted(dir: &Path, specs: &[NativeSpec]) -> KpResult<bool> {
    ensure_extracted_dir(dir, specs).map(|(_, extracted)| extracted)
}

/// Como `ensure_extracted`, pero devuelve también el directorio donde quedaron los natives (el de la versión o,
/// si este está en uso, el alternativo `<dir>-<huella>`), que es el que debe ir en `java.library.path`.
pub fn ensure_extracted_dir(dir: &Path, specs: &[NativeSpec]) -> KpResult<(PathBuf, bool)> {
    ensure_extracted_with(dir, specs, &|d| std::fs::remove_dir_all(d))
}

fn ensure_extracted_with(
    dir: &Path,
    specs: &[NativeSpec],
    remove: &dyn Fn(&Path) -> std::io::Result<()>,
) -> KpResult<(PathBuf, bool)> {
    if specs.is_empty() {
        std::fs::create_dir_all(dir).map_err(|e| KpError::from_io("No se pudo crear el directorio de natives", &e))?;
        return Ok((dir.to_path_buf(), false));
    }
    if let Some(done) = complete_dir(dir, specs) {
        return Ok((done, false));
    }
    let want = fingerprint(specs).ok_or_else(|| {
        invalid("Falta un jar de natives en libraries/; instale la versión de nuevo".to_string())
    })?;
    // El directorio es de nuestra propiedad: se rehace entero para no dejar restos obsoletos. Si no se puede
    // borrar (un juego abierto con las DLL cargadas, o dos lanzamientos a la vez) no se ignora el error: se
    // extrae en un directorio alternativo por huella, que nunca pisa al que está en uso.
    let target = match remove(dir) {
        Ok(()) => dir.to_path_buf(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => dir.to_path_buf(),
        Err(_) => {
            let alt = alt_dir(dir, &want);
            remove(&alt).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }).map_err(|e| {
                KpError::new(
                    ErrorCode::Io,
                    "No se pudieron preparar los natives: la carpeta está en uso por otro juego abierto. Ciérralo e inténtalo de nuevo.",
                )
                .with_detail(format!("{}: {e}", dir.display()))
            })?;
            alt
        }
    };
    std::fs::create_dir_all(&target).map_err(|e| KpError::from_io("No se pudo crear el directorio de natives", &e))?;
    for s in specs {
        extract_one(&target, s)?;
    }
    std::fs::write(marker_path(&target), want).map_err(|e| KpError::from_io("No se pudo escribir el marcador de natives", &e))?;
    Ok((target, true))
}

fn extract_one(dir: &Path, spec: &NativeSpec) -> KpResult<()> {
    let f = std::fs::File::open(&spec.jar).map_err(|e| KpError::from_io("No se pudo abrir el jar de natives", &e))?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| {
        KpError::new(ErrorCode::InvalidMetadata, format!("Jar de natives inválido: {}", spec.jar.display()))
            .with_detail(e.to_string())
    })?;
    if zip.len() > MAX_ENTRIES {
        return Err(invalid(format!("Jar de natives con demasiadas entradas: {}", spec.jar.display())));
    }
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| {
            KpError::new(ErrorCode::InvalidMetadata, "Entrada ilegible en un jar de natives").with_detail(e.to_string())
        })?;
        let name = entry
            .name()
            .map_err(|_| invalid("Nombre de entrada no válido en un jar de natives"))?
            .to_string();
        if !safe_entry(&name) {
            return Err(invalid(format!("Ruta no permitida en un jar de natives: '{name}'")));
        }
        if name.ends_with('/') || entry.is_dir() {
            continue;
        }
        if spec.exclude.iter().any(|x| !x.is_empty() && name.starts_with(x.as_str())) {
            continue;
        }
        let dest = dir.join(&name);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p).map_err(|e| KpError::from_io("No se pudo crear una carpeta de natives", &e))?;
        }
        let remaining = MAX_EXTRACTED_BYTES.saturating_sub(total);
        let mut out = std::fs::File::create(&dest).map_err(|e| KpError::from_io("No se pudo crear un archivo de natives", &e))?;
        // `take(remaining + 1)` detecta los zips que mienten sobre su tamaño.
        let mut limited = (&mut entry).take(remaining + 1);
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = limited.read(&mut buf).map_err(|e| KpError::from_io("No se pudo leer un jar de natives", &e))?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > MAX_EXTRACTED_BYTES {
                drop(out);
                let _ = std::fs::remove_file(&dest);
                return Err(invalid(format!(
                    "El jar de natives supera el límite de {} MiB al extraerse: {}",
                    MAX_EXTRACTED_BYTES / (1024 * 1024),
                    spec.jar.display()
                )));
            }
            out.write_all(&buf[..n]).map_err(|e| KpError::from_io("No se pudo escribir un archivo de natives", &e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static N: AtomicUsize = AtomicUsize::new(0);

    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("kpmc-natives-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Jar de natives con un archivo `lwjgl.dll` de contenido `content`.
    fn make_jar(path: &Path, content: &[u8]) {
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        w.start_file("lwjgl.dll", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(content).unwrap();
        w.finish().unwrap();
    }

    fn spec(jar: &Path) -> Vec<NativeSpec> {
        vec![NativeSpec { jar: jar.to_path_buf(), exclude: vec![] }]
    }

    #[test]
    fn extrae_una_vez_y_es_idempotente() {
        let t = Tmp::new();
        let jar = t.0.join("n.jar");
        make_jar(&jar, b"DLL-1");
        let dir = t.0.join("natives").join("1.0");
        let (d, extracted) = ensure_extracted_dir(&dir, &spec(&jar)).unwrap();
        assert!(extracted);
        assert_eq!(d, dir);
        assert_eq!(std::fs::read(dir.join("lwjgl.dll")).unwrap(), b"DLL-1");
        let (d, extracted) = ensure_extracted_dir(&dir, &spec(&jar)).unwrap();
        assert!(!extracted);
        assert_eq!(d, dir);
    }

    /// S4-06: si el directorio obsoleto está en uso (no se puede borrar), se extrae en `<id>-<huella>` y el
    /// original queda intacto; ya no se ignora el error de `remove_dir_all`.
    #[test]
    fn directorio_en_uso_usa_uno_alternativo_por_huella() {
        let t = Tmp::new();
        let jar = t.0.join("n.jar");
        make_jar(&jar, b"DLL-VIEJA");
        let dir = t.0.join("natives").join("1.0");
        ensure_extracted_dir(&dir, &spec(&jar)).unwrap();

        // El jar cambia (reparación): la huella ya no coincide, pero el directorio "está en uso".
        make_jar(&jar, b"DLL-NUEVA-MAS-LARGA");
        let locked = dir.clone();
        let remove = move |d: &Path| -> std::io::Result<()> {
            if d == locked {
                Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "en uso"))
            } else {
                std::fs::remove_dir_all(d)
            }
        };
        let (d, extracted) = ensure_extracted_with(&dir, &spec(&jar), &remove).unwrap();
        assert!(extracted);
        assert_ne!(d, dir);
        assert!(d.file_name().unwrap().to_string_lossy().starts_with("1.0-"), "{}", d.display());
        assert_eq!(std::fs::read(d.join("lwjgl.dll")).unwrap(), b"DLL-NUEVA-MAS-LARGA");
        assert_eq!(std::fs::read(dir.join("lwjgl.dll")).unwrap(), b"DLL-VIEJA", "el directorio en uso no se toca");

        // `complete_dir` encuentra el alternativo y una segunda llamada no vuelve a extraer.
        assert_eq!(complete_dir(&dir, &spec(&jar)), Some(d.clone()));
        let (d2, extracted) = ensure_extracted_with(&dir, &spec(&jar), &remove).unwrap();
        assert!(!extracted);
        assert_eq!(d2, d);
    }

    #[test]
    fn si_tampoco_se_puede_limpiar_el_alternativo_hay_error_claro() {
        let t = Tmp::new();
        let jar = t.0.join("n.jar");
        make_jar(&jar, b"DLL-1");
        let dir = t.0.join("natives").join("1.0");
        let remove = |_: &Path| -> std::io::Result<()> {
            Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "en uso"))
        };
        let e = ensure_extracted_with(&dir, &spec(&jar), &remove).unwrap_err();
        assert_eq!(e.code, ErrorCode::Io);
        assert!(e.message.contains("en uso"), "{}", e.message);
    }
}
