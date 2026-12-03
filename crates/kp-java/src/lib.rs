//! Detección y selección de runtimes de Java para el lanzador.
//!
//! Un runtime solo se acepta si su contenido lo demuestra: el archivo `release`
//! declara una versión válida o la salida de `java -version` es parseable.
//! El nombre de la carpeta nunca cuenta.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use kp_types::{ErrorCode, KpError, KpResult};
use serde::{Deserialize, Serialize};

pub mod download;
pub use download::{ensure_runtime, ensure_runtime_with_api, MAX_EXTRACTED_BYTES};

/// Tamaño máximo que se lee del archivo `release` (es minúsculo; evita leer basura enorme).
const RELEASE_MAX_BYTES: u64 = 64 * 1024;
/// Tope de lo que se lee de la salida de `java -version`.
const VERSION_OUTPUT_MAX_BYTES: u64 = 64 * 1024;
/// Tiempo máximo para `java -version`.
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);
/// Evita abrir una consola al lanzar java en Windows.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
const CONSOLE_NAME: &str = "java.exe";
#[cfg(not(windows))]
const CONSOLE_NAME: &str = "java";

/// Un runtime de Java validado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JavaRuntime {
    /// Carpeta JAVA_HOME (contiene bin/).
    pub home: PathBuf,
    /// bin/javaw.exe en Windows si existe; si no, bin/java(.exe).
    pub executable: PathBuf,
    /// Major de la versión: 8, 17, 21, 25...
    pub major: u32,
    /// Versión completa, p. ej. "21.0.5" o "1.8.0_432".
    pub version: String,
    /// IMPLEMENTOR del archivo `release`, si está.
    pub vendor: Option<String>,
    /// OS_ARCH del archivo `release`, si está.
    pub arch: Option<String>,
    pub source: JavaSource,
}

/// De dónde salió un runtime.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum JavaSource {
    /// Instalado por el propio lanzador en su carpeta gestionada.
    Managed,
    /// Apuntado por la variable JAVA_HOME.
    JavaHome,
    /// Encontrado en el PATH.
    Path,
    /// Instalado en una ubicación habitual del sistema.
    System,
}

/// Convierte una cadena de versión de Java en su major.
///
/// `"1.8.0_432"` -> 8, `"17.0.9+9"` -> 17, `"21"` -> 21, `"25-ea"` -> 25.
/// Devuelve `None` si no hay un número mayor de 0 al principio.
pub fn parse_major(version: &str) -> Option<u32> {
    let v = version.trim();
    let end = v
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(v.len());
    let mut parts = v[..end].split('.');
    let first = parts.next()?;
    if first.is_empty() {
        return None;
    }
    let first: u32 = first.parse().ok()?;
    let major = if first == 1 {
        // Formato antiguo 1.x: la versión mayor es el segundo componente.
        parts.next()?.parse().ok()?
    } else {
        first
    };
    (major > 0).then_some(major)
}

/// Inspecciona una carpeta que debería ser un JAVA_HOME. Devuelve `None` si no es un Java válido.
pub fn inspect_home(home: &Path, source: JavaSource) -> Option<JavaRuntime> {
    if !home.is_dir() {
        return None;
    }
    let bin = home.join("bin");
    let executable = match pick_executable(&bin) {
        Some(e) => e,
        // Java 8 solo-JRE de Debian, Ubuntu y Fedora: el `java` vive en `<home>/jre/bin`.
        None if cfg!(not(windows)) && home.file_name().is_none_or(|n| n != "jre") => {
            return inspect_home(&home.join("jre"), source);
        }
        None => return None,
    };
    let release = read_release(home);

    let from_release = release
        .version
        .as_deref()
        .and_then(|v| parse_major(v).map(|m| (v.to_string(), m)));
    let (version, major) = match from_release {
        Some(found) => found,
        None => {
            // Un candidato del PATH sin `release` válido no se ejecuta: cualquiera puede dejar un `java.exe`
            // en una carpeta del PATH y se lanzaría solo por detectar. JAVA_HOME, la carpeta gestionada y
            // las ubicaciones habituales del sistema sí pueden ejecutarse para saber su versión.
            if source == JavaSource::Path {
                return None;
            }
            let text = run_version(&bin.join(CONSOLE_NAME))?;
            let version = parse_version_output(&text)?;
            let major = parse_major(&version)?;
            (version, major)
        }
    };

    Some(JavaRuntime {
        home: home.to_path_buf(),
        executable,
        major,
        version,
        vendor: release.vendor,
        arch: release.arch,
        source,
    })
}

/// Busca runtimes en la carpeta gestionada, JAVA_HOME, el PATH y ubicaciones del sistema.
/// Sin duplicados (por ruta canónica), ordenados por major descendente.
pub fn detect(managed_dir: Option<&Path>) -> Vec<JavaRuntime> {
    detect_with(Search {
        managed: managed_dir,
        java_home: std::env::var_os("JAVA_HOME"),
        path: std::env::var_os("PATH"),
        system: true,
    })
}

/// Elige el mejor runtime para `required_major` en la arquitectura de este launcher.
/// Ver `select_for_arch`.
pub fn select(runtimes: &[JavaRuntime], required_major: u32) -> KpResult<JavaRuntime> {
    select_for_arch(runtimes, required_major, &host_arch())
}

/// Elige el mejor runtime para `required_major` y la arquitectura `host`. Orden de preferencia:
/// 1) misma arquitectura que el sistema (un runtime de otra arquitectura solo se usa si no hay ninguno
/// de la del sistema; STB-12: un JRE de 32 bits no arranca con -Xmx grandes en un sistema de 64);
/// 2) Managed; 3) la versión más alta.
pub fn select_for_arch(runtimes: &[JavaRuntime], required_major: u32, host: &str) -> KpResult<JavaRuntime> {
    let host = normalize_arch(host);
    let mut best: Option<&JavaRuntime> = None;
    for rt in runtimes.iter().filter(|r| r.major == required_major) {
        best = match best {
            Some(cur) if !is_better(rt, cur, &host) => Some(cur),
            _ => Some(rt),
        };
    }
    best.cloned().ok_or_else(|| {
        let mut found: Vec<u32> = runtimes.iter().map(|r| r.major).collect();
        found.sort_unstable();
        found.dedup();
        let disponibles = if found.is_empty() {
            "ninguno".to_string()
        } else {
            found.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")
        };
        KpError::new(
            ErrorCode::JavaMissing,
            format!(
                "Se necesita Java {required_major} y no hay ningún runtime de esa versión. Disponibles: {disponibles}."
            ),
        )
    })
}

// ---------------------------------------------------------------------------
// Implementación interna
// ---------------------------------------------------------------------------

struct Search<'a> {
    managed: Option<&'a Path>,
    java_home: Option<OsString>,
    path: Option<OsString>,
    system: bool,
}

fn detect_with(search: Search<'_>) -> Vec<JavaRuntime> {
    let mut candidates: Vec<(PathBuf, JavaSource)> = Vec::new();

    if let Some(dir) = search.managed {
        for entry in child_dirs(dir) {
            // Un nivel más, por si el zip trae una carpeta interna.
            let children = child_dirs(&entry);
            candidates.push((entry, JavaSource::Managed));
            candidates.extend(children.into_iter().map(|c| (c, JavaSource::Managed)));
        }
    }
    if let Some(home) = search.java_home.filter(|h| !h.is_empty()) {
        candidates.push((PathBuf::from(home), JavaSource::JavaHome));
    }
    if let Some(path) = &search.path {
        for dir in std::env::split_paths(path) {
            if dir.join(CONSOLE_NAME).is_file() {
                if let Some(home) = dir.parent() {
                    candidates.push((home.to_path_buf(), JavaSource::Path));
                }
            }
        }
    }
    if search.system {
        candidates.extend(system_homes().into_iter().map(|h| (h, JavaSource::System)));
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (home, source) in candidates {
        let key = fs::canonicalize(&home).unwrap_or_else(|_| home.clone());
        if !seen.insert(key) {
            continue;
        }
        if let Some(rt) = inspect_home(&home, source) {
            out.push(rt);
        }
    }
    // sort_by es estable: a igual major, conserva el orden de prioridad de búsqueda.
    out.sort_by_key(|b| std::cmp::Reverse(b.major));
    out
}

fn system_homes() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        const VENDORS: [&str; 6] = [
            "Eclipse Adoptium",
            "Java",
            "Microsoft",
            "Zulu",
            "BellSoft",
            "Amazon Corretto",
        ];
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(base) = std::env::var_os(var) {
                let base = PathBuf::from(base);
                for vendor in VENDORS {
                    out.extend(child_dirs(&base.join(vendor)));
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        // Ubicaciones del sistema (Debian/Ubuntu, Fedora/SUSE de 64 bits, Oracle, /opt)...
        for root in ["/usr/lib/jvm", "/usr/lib64/jvm", "/usr/java", "/opt/java"] {
            out.extend(child_dirs(Path::new(root)));
        }
        // ...y las del usuario: SDKMAN (`current` es un enlace a otra carpeta; se deduplica por ruta
        // canónica) y los JDK de IntelliJ (`~/.jdks`).
        if let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from) {
            for rel in [".sdkman/candidates/java", ".jdks"] {
                out.extend(child_dirs(&home.join(rel)));
            }
        }
    }
    out
}

fn child_dirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs
}

fn pick_executable(bin: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let javaw = bin.join("javaw.exe");
        if javaw.is_file() {
            return Some(javaw);
        }
    }
    let console = bin.join(CONSOLE_NAME);
    console.is_file().then_some(console)
}

#[derive(Default)]
struct ReleaseInfo {
    version: Option<String>,
    vendor: Option<String>,
    arch: Option<String>,
}

fn read_release(home: &Path) -> ReleaseInfo {
    let mut info = ReleaseInfo::default();
    let Ok(file) = fs::File::open(home.join("release")) else {
        return info;
    };
    let mut buf = Vec::new();
    if file.take(RELEASE_MAX_BYTES).read_to_end(&mut buf).is_err() {
        return info;
    }
    let text = String::from_utf8_lossy(&buf);
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').trim();
        if value.is_empty() {
            continue;
        }
        let slot = match key.trim() {
            "JAVA_VERSION" => &mut info.version,
            "IMPLEMENTOR" => &mut info.vendor,
            "OS_ARCH" => &mut info.arch,
            _ => continue,
        };
        *slot = Some(value.to_string());
    }
    info
}

/// Ejecuta `java -version` con timeout y devuelve su stderr (solo si sale con éxito).
fn run_version(java: &Path) -> Option<String> {
    let mut cmd = Command::new(java);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // Dentro de un AppImage, sin las variables del AppRun (no-op en el resto de casos).
    kp_types::child_env::sanitize_command(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().ok()?;
    let stderr = child.stderr.take()?;
    // La lectura va en otro hilo y con tope (64 KiB): un proceso que escriba sin parar no consume memoria.
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.take(VERSION_OUTPUT_MAX_BYTES).read_to_end(&mut buf);
        let _ = tx.send(buf);
    });

    let deadline = Instant::now() + VERSION_TIMEOUT;
    let success = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                // Sin `join` tras matar: un proceso nieto podría retener la tubería y el hilo lector
                // quedaría bloqueado; se deja desprendido y termina solo al cerrarse la tubería.
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    if !success {
        return None;
    }
    // Espera acotada: si un nieto retiene la tubería no se bloquea la detección.
    let buf = rx.recv_timeout(Duration::from_secs(2)).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Extrae la versión entre comillas de la línea de `java -version`, p. ej. `openjdk version "21.0.5"`.
fn parse_version_output(text: &str) -> Option<String> {
    for line in text.lines().filter(|l| l.contains("version")) {
        if let Some(start) = line.find('"') {
            let rest = &line[start + 1..];
            if let Some(len) = rest.find('"') {
                let v = rest[..len].trim();
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

fn is_better(a: &JavaRuntime, b: &JavaRuntime, host: &str) -> bool {
    let key = |r: &JavaRuntime| (arch_score(r, host), r.source == JavaSource::Managed, version_key(&r.version));
    key(a) > key(b)
}

/// Arquitectura de este launcher en la forma canónica de `normalize_arch`.
pub fn host_arch() -> String {
    normalize_arch(std::env::consts::ARCH)
}

/// Forma canónica de un nombre de arquitectura (`OS_ARCH` del `release` o `os.arch`):
/// `amd64`/`x64` son `x86_64`; `arm64` es `aarch64`; `i386`/`i686`... son `x86`.
pub fn normalize_arch(arch: &str) -> String {
    match arch.trim().to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" | "x64" => "x86_64".into(),
        "aarch64" | "arm64" => "aarch64".into(),
        "x86" | "i386" | "i486" | "i586" | "i686" => "x86".into(),
        other => other.to_string(),
    }
}

/// 2 si la arquitectura del runtime coincide con `host`; 1 si se desconoce; 0 si es otra.
fn arch_score(rt: &JavaRuntime, host: &str) -> u8 {
    match rt.arch.as_deref().filter(|a| !a.trim().is_empty()) {
        None => 1,
        Some(a) if normalize_arch(a) == host => 2,
        Some(_) => 0,
    }
}

/// Clave comparable de una versión: sus números en orden, p. ej. "1.8.0_432" -> [1, 8, 0, 432].
fn version_key(version: &str) -> Vec<u64> {
    version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap_or(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE_OK: &str = "IMPLEMENTOR=\"Eclipse Adoptium\"\nOS_ARCH=\"x86_64\"\nJAVA_VERSION=\"21.0.5\"\n";

    fn make_home(root: &Path, name: &str, version: &str) -> PathBuf {
        let home = root.join(name);
        fs::create_dir_all(home.join("bin")).unwrap();
        fs::write(home.join("bin").join(CONSOLE_NAME), b"").unwrap();
        fs::write(
            home.join("release"),
            format!("JAVA_VERSION=\"{version}\"\nIMPLEMENTOR=\"Test Vendor\"\nOS_ARCH=\"x86_64\"\n"),
        )
        .unwrap();
        home
    }

    /// Java 8 solo-JRE (Debian, Ubuntu, Fedora): el `java` está en `<home>/jre/bin` y la carpeta se detecta.
    #[cfg(not(windows))]
    #[test]
    fn detects_java8_jre_only_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("java-8-openjdk-amd64");
        let jre = home.join("jre");
        fs::create_dir_all(jre.join("bin")).unwrap();
        fs::write(jre.join("bin").join(CONSOLE_NAME), b"").unwrap();
        fs::write(jre.join("release"), "JAVA_VERSION=\"1.8.0_432\"
OS_ARCH=\"x86_64\"
").unwrap();
        let found = inspect_home(&home, JavaSource::System).expect("debe detectar el JRE de Java 8");
        assert_eq!(found.major, 8);
        assert_eq!(found.home, jre);
        // Una carpeta sin java ni `jre/bin` sigue sin ser un Java válido (y no recursa sin fin).
        assert!(inspect_home(tmp.path(), JavaSource::System).is_none());
        assert!(inspect_home(&jre.join("bin"), JavaSource::System).is_none());
    }

    fn rt(major: u32, version: &str, source: JavaSource) -> JavaRuntime {
        JavaRuntime {
            home: PathBuf::from(format!("/fake/{version}")),
            executable: PathBuf::from("/fake/bin/java"),
            major,
            version: version.to_string(),
            vendor: None,
            arch: None,
            source,
        }
    }

    #[test]
    fn parse_major_formats() {
        let cases = [
            ("1.8.0_432", Some(8)),
            ("1.7.0_80", Some(7)),
            ("17.0.9+9", Some(17)),
            ("21", Some(21)),
            ("21.0.5", Some(21)),
            ("25-ea", Some(25)),
            ("9", Some(9)),
            ("9.0.4", Some(9)),
            (" 17.0.2 ", Some(17)),
            ("", None),
            ("   ", None),
            ("basura", None),
            ("v17", None),
            ("1.", None),
            ("0", None),
            ("99999999999999999999", None),
        ];
        for (input, expected) in cases {
            assert_eq!(parse_major(input), expected, "entrada {input:?}");
        }
    }

    #[test]
    fn inspect_valid_home_from_release_file() {
        let dir = tempfile::tempdir().unwrap();
        let home = make_home(dir.path(), "zzz-carpeta", "21.0.5");
        let rt = inspect_home(&home, JavaSource::Path).expect("debe ser válido");
        assert_eq!(rt.major, 21);
        assert_eq!(rt.version, "21.0.5");
        assert_eq!(rt.vendor.as_deref(), Some("Test Vendor"));
        assert_eq!(rt.arch.as_deref(), Some("x86_64"));
        assert_eq!(rt.source, JavaSource::Path);
        assert_eq!(rt.home, home);
        assert!(rt.executable.is_file());
        assert_eq!(rt.executable.file_name().unwrap(), CONSOLE_NAME);
    }

    #[cfg(windows)]
    #[test]
    fn inspect_prefers_javaw_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        let home = make_home(dir.path(), "jdk", "17.0.9");
        fs::write(home.join("bin").join("javaw.exe"), b"").unwrap();
        let rt = inspect_home(&home, JavaSource::System).unwrap();
        assert_eq!(rt.executable.file_name().unwrap(), "javaw.exe");
    }

    #[test]
    fn malformed_release_does_not_panic() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("roto");
        fs::create_dir_all(home.join("bin")).unwrap();
        fs::write(home.join("bin").join(CONSOLE_NAME), b"").unwrap();
        // Bytes no UTF-8, líneas sin '=', versión no parseable.
        fs::write(
            home.join("release"),
            b"\xff\xfe===\nJAVA_VERSION=\"abc\"\n=\nIMPLEMENTOR\n\x00\x01",
        )
        .unwrap();
        // Sin versión válida se intenta ejecutar java; un archivo vacío no es ejecutable.
        assert!(inspect_home(&home, JavaSource::Path).is_none());
    }

    #[test]
    fn missing_or_invalid_folders_return_none() {
        let dir = tempfile::tempdir().unwrap();
        assert!(inspect_home(&dir.path().join("no-existe"), JavaSource::Path).is_none());

        let sin_bin = dir.path().join("sin-bin");
        fs::create_dir_all(&sin_bin).unwrap();
        fs::write(sin_bin.join("release"), RELEASE_OK).unwrap();
        assert!(inspect_home(&sin_bin, JavaSource::Path).is_none());
    }

    #[test]
    fn detect_managed_finds_runtimes_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let managed = dir.path();
        let home17 = make_home(managed, "rt-a", "17.0.9");
        let home21 = make_home(managed, "rt-b", "21.0.5");
        fs::create_dir_all(managed.join("basura")).unwrap();

        // El mismo runtime aparece también como JAVA_HOME y en el PATH.
        let path = std::env::join_paths([home17.join("bin")]).unwrap();
        let found = detect_with(Search {
            managed: Some(managed),
            java_home: Some(home17.clone().into_os_string()),
            path: Some(path),
            system: false,
        });

        let majors: Vec<u32> = found.iter().map(|r| r.major).collect();
        assert_eq!(majors, vec![21, 17]);
        assert_eq!(found[0].home, home21);
        assert_eq!(found[1].home, home17);
        assert_eq!(found[1].source, JavaSource::Managed);
    }

    #[test]
    fn select_exact_major() {
        let runtimes = vec![
            rt(8, "1.8.0_432", JavaSource::Path),
            rt(17, "17.0.9", JavaSource::JavaHome),
            rt(21, "21.0.5", JavaSource::System),
        ];
        let chosen = select(&runtimes, 17).unwrap();
        assert_eq!(chosen.major, 17);
        assert_eq!(chosen.version, "17.0.9");
    }

    #[test]
    fn select_prefers_managed_then_highest_version() {
        let runtimes = vec![
            rt(21, "21.0.7", JavaSource::System),
            rt(21, "21.0.0", JavaSource::Managed),
            rt(21, "21.0.9", JavaSource::Path),
        ];
        assert_eq!(select(&runtimes, 21).unwrap().source, JavaSource::Managed);

        let sin_managed = vec![
            rt(21, "21.0.5", JavaSource::System),
            rt(21, "21.0.10", JavaSource::Path),
            rt(21, "21.0.7", JavaSource::JavaHome),
        ];
        assert_eq!(select(&sin_managed, 21).unwrap().version, "21.0.10");
    }

    #[test]
    fn select_missing_major_is_java_missing_with_useful_message() {
        let runtimes = vec![rt(8, "1.8.0_432", JavaSource::Path), rt(17, "17.0.9", JavaSource::Managed)];
        let err = select(&runtimes, 25).unwrap_err();
        assert_eq!(err.code, ErrorCode::JavaMissing);
        assert!(err.message.contains("25"), "{}", err.message);
        assert!(err.message.contains("8, 17"), "{}", err.message);

        let vacio = select(&[], 21).unwrap_err();
        assert_eq!(vacio.code, ErrorCode::JavaMissing);
        assert!(vacio.message.contains("ninguno"), "{}", vacio.message);
    }

    #[test]
    fn detect_real_machine_is_consistent() {
        // No falla si no hay Java instalado; si lo hay, comprueba que los datos son coherentes.
        let found = detect(None);
        eprintln!("detect(None): {} runtime(s)", found.len());
        for rt in &found {
            eprintln!("  {:?} java {} ({}) -> {}", rt.source, rt.major, rt.version, rt.executable.display());
            assert!(rt.major > 0);
            assert!(rt.executable.is_file());
        }
    }
}
