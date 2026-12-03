//! Tests de adopción con una carpeta de datos FALSA (nunca datos reales).

use std::fs;

use kp_instance::{adopt, plan_adoption, AdoptMode, AdoptOptions, InstanceStore, Loader, PlanAction};
use serde_json::json;
use tempfile::TempDir;

fn fixture() -> (TempDir, TempDir) {
    let legacy = TempDir::new().unwrap();
    let data = legacy.path();
    fs::create_dir_all(data.join("instances/fab-1.20.1/minecraft/mods")).unwrap();
    fs::write(data.join("instances/fab-1.20.1/minecraft/mods/a.jar"), b"x").unwrap();
    let entries = json!([
        {"id": "fab-1.20.1", "name": "Fab", "version": "1.20.1", "loader": "fabric",
         "loaderVersion": "0.15.0", "memoryMaxMb": 4096, "javaArgs": "-Dx=1",
         "createdAt": "2024-01-02T03:04:05.678Z"},
        {"id": "broken", "version": "1.20.1", "loader": "forge"},
        {"id": "no-loader-ver", "version": "1.20.1", "loader": "forge"}
    ]);
    fs::write(data.join("instances.json"), entries.to_string()).unwrap();
    (legacy, TempDir::new().unwrap())
}

#[test]
fn in_place_adoption_is_idempotent_and_keeps_source() {
    let (legacy, new_root) = fixture();
    let store = InstanceStore::new(new_root.path());
    let plan = plan_adoption(legacy.path(), &store).unwrap();
    assert_eq!(plan.items.len(), 3);

    let report = adopt(legacy.path(), &store, &AdoptOptions::default()).unwrap();
    assert_eq!(report.adopted.len(), 1);
    assert_eq!(report.failed.len(), 2);
    let inst = store.get(&report.adopted[0].new_id).unwrap();
    assert_eq!(inst.loader, Loader::Fabric);
    assert_eq!(inst.version_id, "fabric-loader-0.15.0-1.20.1");
    assert_eq!(inst.memory_mb, 4096);
    assert_eq!(inst.java_args.as_deref(), Some("-Dx=1"));
    assert_eq!(inst.created_at, 1_704_164_645_678);
    assert_eq!(store.game_dir(&inst.id).unwrap(), inst.external_game_dir.clone().unwrap());
    assert!(legacy.path().join("instances/fab-1.20.1/minecraft/mods/a.jar").is_file());

    let again = adopt(legacy.path(), &store, &AdoptOptions::default()).unwrap();
    assert!(again.adopted.is_empty());
    assert_eq!(again.already_adopted.len(), 1);
    assert_eq!(store.list().unwrap().len(), 1);
    let plan = plan_adoption(legacy.path(), &store).unwrap();
    assert!(matches!(plan.items[0].action, PlanAction::AlreadyAdopted { .. }));

    // Borrar la instancia nueva no toca el origen.
    store.delete(&inst.id).unwrap();
    assert!(legacy.path().join("instances/fab-1.20.1/minecraft/mods/a.jar").is_file());
}

#[test]
fn copy_mode_copies_game_dir() {
    let (legacy, new_root) = fixture();
    let store = InstanceStore::new(new_root.path());
    let opts = AdoptOptions { mode: AdoptMode::Copy, ..Default::default() };
    let report = adopt(legacy.path(), &store, &opts).unwrap();
    let id = &report.adopted[0].new_id;
    let game = store.game_dir(id).unwrap();
    assert!(game.join("mods/a.jar").is_file());
    assert!(legacy.path().join("instances/fab-1.20.1/minecraft/mods/a.jar").is_file());
}
