//! Arreglo F-CORE2 K-29 (S3-01, SEC-02): `java_validate` no ejecuta un binario no confiable.
//! El `java.exe` de estas pruebas es un archivo de texto: si el código intentara ejecutarlo, fallaría.
//! Solo Windows (nombres `java.exe`).
#![cfg(windows)]

use std::path::Path;

use kp_core::Core;

fn jdk(home: &Path, release: Option<&str>) {
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(home.join("bin").join("java.exe"), b"no soy un ejecutable").unwrap();
    if let Some(text) = release {
        std::fs::write(home.join("release"), text).unwrap();
    }
}

fn core_in(tmp: &Path) -> Core {
    Core::new(tmp.join("data"), None, 1).unwrap()
}

/// Con `release` la versión y la arquitectura salen del archivo: no hace falta ejecutar nada.
#[test]
fn release_valida_sin_ejecutar_el_binario() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let home = tmp.path().join("jdk-ajeno");
    jdk(&home, Some("JAVA_VERSION=\"21.0.5\"\nOS_NAME=\"Windows\"\nOS_ARCH=\"x86_64\"\n"));

    let v = core.java_validate(&home.display().to_string(), Some(21)).expect("con release basta");
    assert_eq!(v.major, 21);
    assert_eq!(v.version, "21.0.5");
    // Validar no aprueba: sigue sin ser confiable hasta que el usuario lo confirme.
    assert!(!core.java_is_trusted(&v.canonical).unwrap());
}

/// Si la versión del `release` no es la pedida, se rechaza sin ejecutar nada.
#[test]
fn release_con_otra_version_se_rechaza() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let home = tmp.path().join("jdk-17");
    jdk(&home, Some("JAVA_VERSION=\"17.0.9\"\nOS_NAME=\"Windows\"\nOS_ARCH=\"x86_64\"\n"));
    let e = core.java_validate(&home.display().to_string(), Some(21)).expect_err("es Java 17, no 21");
    assert!(e.message.contains("Java 17"), "mensaje inesperado: {}", e.message);
}

/// Sin `release` y sin aprobación, el binario no se ejecuta y la validación falla con el aviso de aprobación.
#[test]
fn sin_release_y_sin_aprobar_no_se_ejecuta() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let home = tmp.path().join("jdk-sin-release");
    jdk(&home, None);
    let e = core.java_validate(&home.display().to_string(), None).expect_err("no confiable y sin release");
    assert!(e.message.contains("no está aprobado"), "mensaje inesperado: {}", e.message);
}
