//! Tests del gestor de instancias usando solo la API pública y un directorio temporal.

use kp_instance::{Instance, InstanceStore, Loader};
use kp_types::ErrorCode;

fn store() -> (tempfile::TempDir, InstanceStore) {
    let tmp = tempfile::tempdir().unwrap();
    let store = InstanceStore::new(tmp.path());
    (tmp, store)
}

fn create_vanilla(store: &InstanceStore, name: &str) -> Instance {
    store.create(name, "1.21.1", Loader::Vanilla, None, "1.21.1", 2048).unwrap()
}

#[test]
fn create_list_get_delete_round_trip() {
    let (tmp, store) = store();
    let created = store
        .create("Mi Mundo", "1.21.1", Loader::Fabric, Some("0.20.1"), "fabric-loader-0.20.1-1.21.1", 4096)
        .unwrap();
    assert_eq!(created.id, "mi-mundo");
    assert_eq!(created.name, "Mi Mundo");
    assert_eq!(created.loader, Loader::Fabric);
    assert!(created.created_at > 0);

    let listed = store.list().unwrap();
    assert_eq!(listed, vec![created.clone()]);
    assert_eq!(store.get("mi-mundo").unwrap(), created);

    // El JSON usa camelCase.
    let raw = std::fs::read_to_string(tmp.path().join("instances/mi-mundo/instance.json")).unwrap();
    assert!(raw.contains("\"mcVersion\""));
    assert!(raw.contains("\"versionId\""));
    assert!(raw.contains("\"memoryMb\""));

    store.delete("mi-mundo").unwrap();
    assert!(store.list().unwrap().is_empty());
    assert_eq!(store.get("mi-mundo").unwrap_err().code, ErrorCode::InstanceInvalid);
    assert!(!tmp.path().join("instances/mi-mundo").exists());
}

#[test]
fn list_on_empty_root_is_empty() {
    let (_tmp, store) = store();
    assert!(store.list().unwrap().is_empty());
}

#[test]
fn same_name_gets_unique_ids() {
    let (_tmp, store) = store();
    let ids: Vec<String> = (0..3).map(|_| create_vanilla(&store, "Mi Mundo").id).collect();
    assert_eq!(ids, ["mi-mundo", "mi-mundo-2", "mi-mundo-3"]);
    assert_eq!(store.list().unwrap().len(), 3);
}

#[test]
fn slug_handles_symbols_and_empty_slugs() {
    let (_tmp, store) = store();
    assert_eq!(create_vanilla(&store, "  ¡Hola, Mundo!  ").id, "hola-mundo");
    assert_eq!(create_vanilla(&store, "ñ").id, "instancia");
    let long = create_vanilla(&store, &"a".repeat(60));
    assert_eq!(long.id.len(), 32);
}

#[test]
fn invalid_names_are_rejected() {
    let (_tmp, store) = store();
    for bad in ["", "   ", "a\u{7}b", "a\nb", &"x".repeat(65)] {
        let err = store
            .create(bad, "1.21.1", Loader::Vanilla, None, "1.21.1", 2048)
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InstanceInvalid, "nombre {bad:?}");
    }
    // 64 caracteres exactos sí valen.
    assert!(store.create(&"x".repeat(64), "1.21.1", Loader::Vanilla, None, "1.21.1", 2048).is_ok());
    assert!(store.list().unwrap().iter().all(|i| i.name.len() == 64));
}

#[test]
fn path_like_ids_are_rejected_everywhere() {
    let (tmp, store) = store();
    create_vanilla(&store, "Seguro");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    for bad in ["../outside", "..", ".", "a/b", "a\\b", "", "Mi Mundo", "/etc"] {
        assert_eq!(store.get(bad).unwrap_err().code, ErrorCode::InstanceInvalid, "get {bad:?}");
        assert_eq!(store.delete(bad).unwrap_err().code, ErrorCode::InstanceInvalid, "delete {bad:?}");
        assert_eq!(store.game_dir(bad).unwrap_err().code, ErrorCode::InstanceInvalid, "game_dir {bad:?}");
    }
    assert!(outside.is_dir(), "delete no debe salir de la raíz");
}

#[test]
fn corrupt_instance_json_is_invalid_and_skipped_by_list() {
    let (tmp, store) = store();
    create_vanilla(&store, "Sana");
    let broken = tmp.path().join("instances/rota");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("instance.json"), "{ no es json").unwrap();
    // Carpeta sin instance.json y un archivo suelto: también se ignoran.
    std::fs::create_dir_all(tmp.path().join("instances/vacia")).unwrap();
    std::fs::write(tmp.path().join("instances/archivo.txt"), "x").unwrap();

    assert_eq!(store.get("rota").unwrap_err().code, ErrorCode::InstanceInvalid);
    assert_eq!(store.get("vacia").unwrap_err().code, ErrorCode::InstanceInvalid);
    let listed = store.list().unwrap();
    // STB-03: la instancia con instance.json corrupto se lista como dañada (no desaparece).
    assert_eq!(listed.len(), 2);
    let rota = listed.iter().find(|i| i.id == "rota").unwrap();
    assert!(rota.damaged.is_some());
    let sana = listed.iter().find(|i| i.id == "sana").unwrap();
    assert!(sana.damaged.is_none());
}

#[test]
fn instance_json_with_mismatched_id_is_invalid() {
    let (tmp, store) = store();
    create_vanilla(&store, "Original");
    let path = tmp.path().join("instances/original/instance.json");
    let text = std::fs::read_to_string(&path).unwrap().replace("\"original\"", "\"otra\"");
    std::fs::write(&path, &text).unwrap();
    // Sin copia de respaldo: inválida, y en la lista sale como dañada (STB-03).
    std::fs::remove_file(tmp.path().join("instances/original/instance.json.bak")).unwrap();
    assert_eq!(store.get("original").unwrap_err().code, ErrorCode::InstanceInvalid);
    let listed = store.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].damaged.is_some());
}

#[test]
fn corrupt_instance_json_is_repaired_from_backup_and_reported() {
    // EST-13: con una copia .bak válida, instance.json se repara, el roto se aparta y se avisa una vez.
    let (tmp, store) = store();
    create_vanilla(&store, "Reparable");
    let dir = tmp.path().join("instances/reparable");
    std::fs::write(dir.join("instance.json"), "{ roto").unwrap();

    let listed = store.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].repaired, "debe marcarse como reparada");
    assert!(listed[0].damaged.is_none());
    assert_eq!(listed[0].name, "Reparable");

    // El archivo vuelve a ser válido y el roto queda apartado, no borrado.
    let fixed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("instance.json")).unwrap()).unwrap();
    assert_eq!(fixed["id"], "reparable");
    let apartados = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("instance.json.corrupt-"))
        .count();
    assert_eq!(apartados, 1);

    // La siguiente lectura ya no avisa.
    assert!(!store.list().unwrap()[0].repaired);
    assert!(!store.get("reparable").unwrap().repaired);
}

#[test]
fn get_repairs_corrupt_instance_json_too() {
    let (tmp, store) = store();
    create_vanilla(&store, "Directa");
    std::fs::write(tmp.path().join("instances/directa/instance.json"), "").unwrap();
    let got = store.get("directa").unwrap();
    assert!(got.repaired);
    assert_eq!(got.name, "Directa");
}

#[test]
fn memory_range_is_enforced() {
    let (_tmp, store) = store();
    for bad in [0, 511, 32769, u32::MAX] {
        let err = store
            .create("Mem", "1.21.1", Loader::Vanilla, None, "1.21.1", bad)
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InstanceInvalid, "memoria {bad}");
    }
    assert!(store.create("Min", "1.21.1", Loader::Vanilla, None, "1.21.1", 512).is_ok());
    assert!(store.create("Max", "1.21.1", Loader::Vanilla, None, "1.21.1", 32768).is_ok());
    assert_eq!(store.list().unwrap().len(), 2, "los rechazos no deben dejar carpetas");
}

#[test]
fn invalid_versions_are_rejected_without_leftovers() {
    let (tmp, store) = store();
    let err = store
        .create("Ok", "../1.21", Loader::Vanilla, None, "1.21.1", 2048)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid);
    assert!(!tmp.path().join("instances/ok").exists());
}

#[test]
fn game_dir_has_standard_subfolders() {
    let (tmp, store) = store();
    let inst = create_vanilla(&store, "Carpetas");
    let game = store.game_dir(&inst.id).unwrap();
    assert_eq!(game, tmp.path().join("instances/carpetas/minecraft"));
    for sub in ["mods", "config", "saves", "resourcepacks"] {
        assert!(game.join(sub).is_dir(), "falta {sub}");
    }
}

#[test]
fn delete_missing_instance_is_invalid() {
    let (_tmp, store) = store();
    assert_eq!(store.delete("no-existe").unwrap_err().code, ErrorCode::InstanceInvalid);
}

#[test]
fn new_loader_variants_round_trip_inside_instance() {
    let cases = [
        (Loader::Quilt, "quilt", "quilt-loader-0.24.0-1.21.1"),
        (Loader::Forge, "forge", "forge-52.0.0-1.21.1"),
        (Loader::Neoforge, "neoforge", "neoforge-21.1.0-1.21.1"),
    ];
    for (loader, wire, version_id) in cases {
        let instance = Instance {
            id: format!("mundo-{wire}"),
            name: format!("Mundo {wire}"),
            mc_version: "1.21.1".into(),
            loader,
            loader_version: Some("1.0.0".into()),
            version_id: version_id.into(),
            created_at: 1,
            memory_mb: 2048,
            ..Default::default()
        };
        let json = serde_json::to_value(&instance).unwrap();
        assert_eq!(json["loader"], wire);
        let back: Instance = serde_json::from_value(json).unwrap();
        assert_eq!(back, instance);
    }
}
