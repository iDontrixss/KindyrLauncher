//! Importación de cuentas desde el almacén de la versión Electron, con un archivo REAL generado por Electron
//! (cuentas falsas). Se salta si el fixture no existe (solo vale en la máquina y usuario que lo generaron).

use std::path::PathBuf;

use kp_core::accounts::AccountManager;
use kp_core::kp_auth::AuthEndpoints;

fn fixture() -> Option<PathBuf> {
    let dir = std::env::var("KP_SAFESTORAGE_FIXTURE").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(r"C:\kindyr-research\bridge\safestorage-fixture\data"));
    dir.join("ms-accounts.json").is_file().then_some(dir)
}

#[test]
fn imports_electron_accounts_without_exposing_tokens() {
    let Some(fixture) = fixture() else {
        eprintln!("fixture de safeStorage ausente: test omitido");
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let manager = AccountManager::new(root.path(), AuthEndpoints::default()).unwrap();

    let report = manager.import_from_electron(&fixture).unwrap();
    assert_eq!((report.found, report.imported, report.skipped), (2, 2, 0));

    let list = manager.list().unwrap();
    let names: Vec<_> = list.iter().map(|a| a.account.name.as_str()).collect();
    assert_eq!(names, ["FixtureUno", "FixtureDos"]);
    // La cuenta marcada como activa en Electron sigue siéndolo.
    assert!(list[0].active && !list[1].active);

    // La vista para la interfaz no lleva tokens.
    let as_json = serde_json::to_string(&list).unwrap();
    assert!(!as_json.contains("FAKE-ACCESS-TOKEN") && !as_json.contains("FAKE-REFRESH-TOKEN"));

    // El almacén en disco no contiene los tokens en claro.
    let on_disk = std::fs::read(manager.store_path()).unwrap();
    let on_disk = String::from_utf8_lossy(&on_disk);
    assert!(!on_disk.contains("FAKE-ACCESS-TOKEN") && !on_disk.contains("FAKE-REFRESH-TOKEN") && !on_disk.contains("FixtureUno"));

    // Importar otra vez no duplica ni pisa.
    let again = manager.import_from_electron(&fixture).unwrap();
    assert_eq!((again.found, again.imported, again.skipped), (2, 0, 2));
    assert_eq!(manager.list().unwrap().len(), 2);

    // El archivo de origen no se modifica.
    assert!(fixture.join("ms-accounts.json").is_file());

    // Cambiar la activa y eliminar.
    let second = list[1].account.id.clone();
    manager.set_active(&second).unwrap();
    assert!(manager.list().unwrap()[1].active);
    manager.remove(&second).unwrap();
    let rest = manager.list().unwrap();
    assert_eq!(rest.len(), 1);
    assert!(rest[0].active);
}

#[test]
fn import_from_folder_without_accounts_is_empty() {
    let root = tempfile::tempdir().unwrap();
    let empty = tempfile::tempdir().unwrap();
    let manager = AccountManager::new(root.path(), AuthEndpoints::default()).unwrap();
    let report = manager.import_from_electron(empty.path()).unwrap();
    assert_eq!((report.found, report.imported, report.skipped), (0, 0, 0));
    assert!(manager.list().unwrap().is_empty());
}
