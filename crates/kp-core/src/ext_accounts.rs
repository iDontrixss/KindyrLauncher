//! Skins y Java que usa la interfaz (extensiones de `Core`). Las cuentas ya tienen sus métodos en `accounts.rs`.
//! Las subidas usan la cuenta activa, igual que `skin_upload_url`.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use kp_java::JavaRuntime;
use kp_skins::{validate_skin_png, SavedSkin, SkinModel};
use kp_types::{CancelToken, ErrorCode, EventSink, KpError, KpResult};

use crate::Core;

/// Tiempo máximo para `java -version` al validar una ruta elegida por el usuario.
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

/// Resultado de validar una carpeta o ejecutable de Java elegido por el usuario (KL-05).
#[derive(Debug)]
pub struct ValidatedJava {
    /// Carpeta JAVA_HOME: es lo que se guarda en ajustes (como Electron).
    pub home: PathBuf,
    /// Ejecutable comprobado con `java -version`.
    pub executable: PathBuf,
    /// Ruta canónica del ejecutable: es lo que se compara y se guarda en las aprobaciones.
    pub canonical: String,
    pub major: u32,
    pub version: String,
}

fn bad(msg: impl Into<String>) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, msg)
}

/// Ruta absoluta en disco local: sin UNC ni rutas de dispositivo (Electron `isLocalAbsolutePath`).
fn is_local_absolute(p: &str) -> bool {
    !(p.starts_with(r"\\") || p.starts_with("//")) && Path::new(p).is_absolute()
}

fn is_bin_dir(p: &Path) -> bool {
    p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("bin")).unwrap_or(false)
}

/// Lee el archivo `release` de un JAVA_HOME (pares CLAVE="valor").
fn read_release(home: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(home.join("release")) {
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=') {
                out.insert(key.trim().to_string(), value.trim().trim_matches('"').to_string());
            }
        }
    }
    out
}

/// ¿El `OS_NAME` del runtime corresponde a este sistema? Desconocido = no se rechaza.
fn platform_matches(os_name: &str) -> bool {
    let v = os_name.to_ascii_lowercase();
    if v.contains("windows") {
        cfg!(windows)
    } else if v.contains("linux") {
        cfg!(target_os = "linux")
    } else if v.contains("mac") || v.contains("darwin") || v.contains("os x") {
        cfg!(target_os = "macos")
    } else {
        true
    }
}

/// ¿El `OS_ARCH` del runtime corresponde a esta arquitectura? Desconocido = no se rechaza.
fn arch_matches(os_arch: &str) -> bool {
    let want = match os_arch.to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" | "x64" => "x86_64",
        "aarch64" | "arm64" => "aarch64",
        "x86" | "i386" | "i486" | "i586" | "i686" => "x86",
        _ => return true,
    };
    std::env::consts::ARCH == want
}

/// Ejecuta `<exe> -version` con timeout y devuelve su stderr si sale con éxito.
fn run_java_version(exe: &Path) -> Option<String> {
    let mut cmd = Command::new(exe);
    cmd.arg("-version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    // Dentro de un AppImage, sin las variables del AppRun (no-op en el resto de casos).
    kp_types::child_env::sanitize_command(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().ok()?;
    let mut stderr = child.stderr.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = stderr.read_to_string(&mut buf);
        buf
    });
    let deadline = Instant::now() + VERSION_TIMEOUT;
    let success = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let text = reader.join().ok()?;
    success.then_some(text)
}

/// Extrae la versión de la salida de `java -version` (`java version "1.8.0_432"`, `openjdk version "21.0.5"`).
fn parse_version_output(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.contains("version \""))?;
    let start = line.find('"')? + 1;
    let end = start + line[start..].find('"')?;
    Some(line[start..end].to_string())
}

/// Ruta canónica sin el prefijo `\\?\` de Windows.
pub(crate) fn canonical_string(p: &Path) -> KpResult<String> {
    let c = std::fs::canonicalize(p).map_err(|e| KpError::from_io("No se pudo resolver la ruta de Java", &e))?;
    let s = c.to_string_lossy().into_owned();
    Ok(s.strip_prefix(r"\\?\").unwrap_or(&s).to_string())
}

impl Core {
    /// Guarda una skin en la biblioteca local. Usa los bytes PNG si llegan; si no, descarga `source` (fuente permitida).
    pub async fn skin_save_local(&self, source: &str, name: &str, bytes: Option<&[u8]>) -> KpResult<SavedSkin> {
        // Sin copiar los bytes que llegan: solo se descarga si no vinieron.
        let downloaded;
        let png: &[u8] = match bytes {
            Some(png) => png,
            None => {
                downloaded = self.skins.download_skin_source(source).await?;
                &downloaded
            }
        };
        validate_skin_png(png)?;
        self.skin_library.add(name, png)
    }

    /// Busca el perfil de Minecraft de un nombre de usuario (UUID sin guiones y nombre real).
    pub async fn skin_lookup_profile(&self, username: &str) -> KpResult<kp_skins::ProfileLookup> {
        self.skins.lookup_profile(username).await
    }

    /// Aplica una skin a la cuenta activa: bytes PNG si llegan; si no, la descarga de `source` (fuente permitida).
    pub async fn skin_apply_online(&self, source: &str, model: SkinModel, bytes: Option<&[u8]>) -> KpResult<()> {
        let Some(png) = bytes else {
            return self.skin_upload_url(source, model).await;
        };
        // Se valida antes de pedir la cuenta: `active_account` puede renovar el token por red.
        validate_skin_png(png)?;
        let account = self.active_account().await?;
        self.skins.upload_skin(&account.access_token, png, model).await
    }

    /// Mejor runtime de Java del major pedido, ya detectado. No descarga nada.
    pub fn java_for_major(&self, major: u32) -> KpResult<JavaRuntime> {
        kp_java::select(&self.detect_java(), major)
    }

    /// Runtime del major pedido: el detectado o, si no hay, uno gestionado que se descarga (Temurin, verificado).
    pub async fn java_install(&self, major: u32, sink: &dyn EventSink, cancel: &CancelToken) -> KpResult<JavaRuntime> {
        let managed = self.managed_java.clone().unwrap_or_else(|| self.root.join("runtime"));
        kp_java::ensure_runtime(&self.dl, &managed, major, sink, cancel).await
    }

    /// Valida una carpeta de Java o un ejecutable `java(.exe)/javaw.exe` elegido por el usuario (KL-05).
    /// Reproduce las comprobaciones de `main/java.js` (ruta local, nombre, `release`, plataforma y
    /// arquitectura). La versión sale del `release`; sin él, solo se ejecuta `java -version` si la ruta
    /// ya es confiable (K-29). Si `expected_major` viene, debe coincidir.
    pub fn java_validate(&self, candidate: &str, expected_major: Option<u32>) -> KpResult<ValidatedJava> {
        let clean = candidate.trim().trim_matches('"').trim();
        if clean.is_empty() || !is_local_absolute(clean) {
            return Err(bad("La ruta de Java debe estar en un disco local."));
        }
        let path = Path::new(clean);
        if !path.exists() {
            return Err(bad(format!("No existe la ruta de Java: {clean}")));
        }
        let executable = if path.is_file() {
            let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let allowed: &[&str] = if cfg!(windows) { &["javaw.exe", "java.exe"] } else { &["java"] };
            if !allowed.contains(&name.as_str()) {
                return Err(bad(format!("El ejecutable de Java no es válido para {}: {clean}", std::env::consts::OS)));
            }
            path.to_path_buf()
        } else {
            let home = if is_bin_dir(path) { path.parent().unwrap_or(path) } else { path };
            let candidates: Vec<PathBuf> = if cfg!(windows) {
                vec![home.join("bin").join("javaw.exe"), home.join("bin").join("java.exe")]
            } else {
                vec![home.join("bin").join("java")]
            };
            let expected = if cfg!(windows) { "bin/javaw.exe o bin/java.exe" } else { "bin/java" };
            candidates.into_iter().find(|c| c.is_file()).ok_or_else(|| {
                bad(format!("La carpeta de Java no contiene {expected} para {}: {}", std::env::consts::OS, home.display()))
            })?
        };
        // Grandparent del ejecutable = JAVA_HOME (como `validateJavaHome` en Electron).
        let home = executable.parent().and_then(Path::parent).unwrap_or(path).to_path_buf();

        let release = read_release(&home);
        if let Some(os) = release.get("OS_NAME") {
            if !platform_matches(os) {
                return Err(bad(format!("El runtime Java de {} es para {os}, no para {}.", home.display(), std::env::consts::OS)));
            }
        }
        if let Some(arch) = release.get("OS_ARCH") {
            if !arch_matches(arch) {
                return Err(bad(format!("El runtime Java de {} es para {arch}, no para {}.", home.display(), std::env::consts::ARCH)));
            }
        }

        // La clave de aprobación es la ruta canónica; se calcula antes de ejecutar nada.
        let canonical = canonical_string(&executable)?;
        // Con `release` la versión sale del archivo y el binario NO se ejecuta: una ruta sin aprobar no corre.
        let (version, major) = match release.get("JAVA_VERSION").filter(|v| !v.is_empty()) {
            Some(v) => {
                let major = kp_java::parse_major(v).ok_or_else(|| bad("La ruta no contiene un Java valido."))?;
                (v.clone(), major)
            }
            None => {
                // Sin `release` solo se ejecuta `java -version` si la ruta ya es confiable.
                if !self.java_is_trusted(&canonical)? {
                    return Err(bad("Ese Java no está aprobado y no tiene archivo release: no se puede comprobar sin ejecutarlo."));
                }
                // `java -version` con el binario de consola si existe (javaw no tiene consola).
                let probe = {
                    let console = home.join("bin").join(if cfg!(windows) { "java.exe" } else { "java" });
                    if console.is_file() { console } else { executable.clone() }
                };
                let text = run_java_version(&probe).ok_or_else(|| bad("La ruta no contiene un Java valido."))?;
                let version = parse_version_output(&text).ok_or_else(|| bad("La ruta no contiene un Java valido."))?;
                let major = kp_java::parse_major(&version).ok_or_else(|| bad("La ruta no contiene un Java valido."))?;
                (version, major)
            }
        };
        if let Some(expected) = expected_major {
            if major != expected {
                return Err(bad(format!("Esa carpeta es Java {major}, no Java {expected}.")));
            }
        }
        Ok(ValidatedJava { home, executable, canonical, major, version })
    }

    /// ¿Se puede ejecutar este binario sin preguntar? Lo es el runtime gestionado y los binarios aprobados
    /// que siguen existiendo (una entrada desinstalada deja de ser confiable).
    pub fn java_is_trusted(&self, canonical: &str) -> KpResult<bool> {
        let managed = self.managed_java.clone().unwrap_or_else(|| self.root.join("runtime"));
        if let Ok(dir) = std::fs::canonicalize(&managed) {
            if Path::new(canonical).starts_with(&dir) {
                return Ok(true);
            }
        }
        let approved = self.java_approved()?;
        Ok(approved.iter().any(|a| a == canonical) && Path::new(canonical).is_file())
    }
}
