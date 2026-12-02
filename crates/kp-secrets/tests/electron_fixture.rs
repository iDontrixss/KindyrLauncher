//! Verificación contra datos reales generados por Electron (safeStorage) en esta máquina y usuario.
//! Si la carpeta no existe (otra máquina) o no es Windows, el test se salta con un mensaje.

use std::path::PathBuf;

fn fixture_dir() -> PathBuf {
    if let Ok(p) = std::env::var("KP_SAFESTORAGE_FIXTURE") {
        return PathBuf::from(p);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../bridge/safestorage-fixture/data")
}

#[test]
fn lee_ms_accounts_real_de_electron() {
    if !cfg!(windows) {
        eprintln!("SALTADO: DPAPI solo existe en Windows");
        return;
    }
    let dir = fixture_dir();
    let expected_path = dir.join("expected.json");
    if !dir.join("ms-accounts.json").exists() || !dir.join("Local State").exists() || !expected_path.exists() {
        eprintln!("SALTADO: no existe el fixture de safeStorage en {}", dir.display());
        return;
    }
    let expected: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&expected_path).unwrap()).unwrap();
    assert!(!expected.is_empty());

    let key = kp_secrets::chromium_master_key(&dir).expect("clave maestra");
    assert_eq!(key.len(), 32);

    let got = kp_secrets::read_electron_accounts(&dir).expect("cuentas descifradas");
    assert_eq!(got, expected);
    eprintln!("OK: {} cuentas del fixture real coinciden con expected.json", got.len());
}
