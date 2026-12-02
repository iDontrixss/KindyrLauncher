//! Tests de `scan_legacy` con una carpeta de datos FALSA que imita el formato que escribe el
//! launcher Electron (`instance-create.js`, `ipc/import-pack.js`, `install/*.js`, `ipc/instances.js`).

use std::fs;
use std::path::Path;

use kp_instance::{scan_legacy, Loader};
use kp_types::ErrorCode;
use serde_json::{json, Value};
use tempfile::TempDir;

/// Carpeta de juego de una instancia falsa.
fn make_game_dir(data: &Path, id: &str) {
    fs::create_dir_all(data.join("instances").join(id).join("minecraft").join("mods")).unwrap();
}

fn write_instances(data: &Path, value: &Value) {
    fs::write(data.join("instances.json"), serde_json::to_string_pretty(value).unwrap()).unwrap();
}

/// Carpeta de datos con un instances.json que contiene las 8 variantes del enunciado.
fn fixture() -> TempDir {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path();

    // Vanilla personalizada (instance-create.js:39-49; loaderVersion vacío en vanilla, import-pack.js:307).
    make_game_dir(data, "vanilla-1.20.1");
    // Fabric con icono preset {fa,bg} (instance-create.js:53) y memoria (ipc/instances.js:235).
    // Carpeta del juego NO creada a propósito: game_dir_exists debe ser false.
    // Forge con icono de archivo absoluto (instance-create.js:52) y memoria.
    make_game_dir(data, "forge-1.20.1-47.2.0");
    let forge_icon = data.join("instances").join("forge-1.20.1-47.2.0").join("icon.png");
    fs::write(&forge_icon, b"fake").unwrap();

    // Modpack de Modrinth (install/modrinth.js:219-230). Icono legado: solo basename (instances-store.js:106-121).
    make_game_dir(data, "all-the-mods-ab12cd");
    fs::write(data.join("instances").join("all-the-mods-ab12cd").join("pack.png"), b"fake").unwrap();

    // Modpack de CurseForge con projectId numérico escrito como texto (install/curseforge.js:178).
    make_game_dir(data, "cf-pack-9x");

    write_instances(
        data,
        &json!([
            {
                "id": "vanilla-1.20.1",
                "name": "Minecraft 1.20.1",
                "version": "1.20.1",
                "loader": "vanilla",
                "loaderVersion": "",
                "versionType": "release",
                "type": "vanilla",
                "createdAt": "2026-03-01T10:00:00.000Z",
                "updatedAt": "2026-03-01T10:00:00.000Z"
            },
            {
                "id": "fabric-1.21.1-0.16.9",
                "name": "Fabric 1.21.1",
                "version": "1.21.1",
                "loader": "fabric",
                "loaderVersion": "0.16.9",
                "versionType": "release",
                "type": "loader",
                "icon": { "fa": "cube", "bg": "#3366cc" },
                "createdAt": "2026-03-02T10:00:00.000Z",
                "updatedAt": "2026-03-02T10:00:00.000Z"
            },
            {
                "id": "forge-1.20.1-47.2.0",
                "name": "Forge 1.20.1",
                "version": "1.20.1",
                "loader": "forge",
                "loaderVersion": "47.2.0",
                "versionType": "beta",
                "type": "loader",
                "memoryMinMb": 2048,
                "memoryMaxMb": 4096,
                "javaHome": "",
                "javaArgs": "",
                "icon": { "file": forge_icon.to_string_lossy() },
                "createdAt": "2026-03-03T10:00:00.000Z",
                "updatedAt": "2026-03-03T10:00:00.000Z"
            },
            {
                "id": "all-the-mods-ab12cd",
                "name": "All the Mods 9",
                "version": "1.20.1",
                "loader": "forge",
                "loaderVersion": "47.1.0",
                "type": "modpack",
                "source": "modrinth",
                "projectId": "AANobbMI",
                "slug": "all-the-mods-9",
                "versionId": "v123",
                "memoryMinMb": null,
                "memoryMaxMb": null,
                "icon": { "file": "pack.png" },
                "createdAt": "2026-03-04T10:00:00.000Z",
                "updatedAt": "2026-03-04T10:00:00.000Z"
            },
            {
                "id": "cf-pack-9x",
                "name": "Cf Pack",
                "version": "1.19.2",
                "loader": "fabric",
                "loaderVersion": "0.14.0",
                "type": "modpack",
                "source": "curseforge",
                "projectId": 123456,
                "slug": "cf-pack",
                "createdAt": "2026-03-05T10:00:00.000Z",
                "updatedAt": "2026-03-05T10:00:00.000Z"
            },
            {
                "id": "optifine-1.20.1",
                "name": "Raro",
                "version": "1.20.1",
                "loader": "optifine",
                "loaderVersion": "1",
                "createdAt": "2026-03-06T10:00:00.000Z"
            },
            {
                "id": "../x",
                "name": "Malicioso",
                "version": "1.20.1",
                "loader": "vanilla",
                "createdAt": "2026-03-07T10:00:00.000Z"
            },
            {
                "id": "fabric-sin-version",
                "name": "Sin versión",
                "loader": "fabric",
                "loaderVersion": "0.16.9",
                "createdAt": "2026-03-08T10:00:00.000Z"
            }
        ]),
    );
    tmp
}

#[test]
fn normaliza_las_variantes_validas() {
    let tmp = fixture();
    let scan = scan_legacy(tmp.path()).unwrap();
    let ids: Vec<&str> = scan.instances.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        ids,
        ["vanilla-1.20.1", "fabric-1.21.1-0.16.9", "forge-1.20.1-47.2.0", "all-the-mods-ab12cd", "cf-pack-9x"]
    );

    let vanilla = &scan.instances[0];
    assert_eq!(vanilla.loader, Loader::Vanilla);
    assert_eq!(vanilla.loader_version, None);
    assert_eq!(vanilla.mc_version, "1.20.1");
    assert_eq!(vanilla.name, "Minecraft 1.20.1");
    assert_eq!(vanilla.memory_mb, None);
    assert_eq!(vanilla.icon, None);
    assert_eq!(vanilla.modpack_project, None);

    let fabric = &scan.instances[1];
    assert_eq!(fabric.loader, Loader::Fabric);
    assert_eq!(fabric.loader_version.as_deref(), Some("0.16.9"));
    assert_eq!(fabric.icon.as_deref(), Some("fa:cube"));

    let forge = &scan.instances[2];
    assert_eq!(forge.loader, Loader::Forge);
    assert_eq!(forge.loader_version.as_deref(), Some("47.2.0"));
    assert_eq!(forge.memory_mb, Some(4096));
    let forge_icon = tmp.path().join("instances").join("forge-1.20.1-47.2.0").join("icon.png");
    assert_eq!(forge.icon.as_deref().map(Path::new), Some(forge_icon.as_path()));

    let modpack = &scan.instances[3];
    assert_eq!(modpack.modpack_project.as_deref(), Some("AANobbMI"));
    assert_eq!(modpack.memory_mb, None);
    let icon_path = tmp.path().join("instances").join("all-the-mods-ab12cd").join("pack.png");
    assert_eq!(modpack.icon.as_deref().map(Path::new), Some(icon_path.as_path()));

    let cf = &scan.instances[4];
    assert_eq!(cf.modpack_project.as_deref(), Some("123456"));
    assert_eq!(cf.loader, Loader::Fabric);
}

#[test]
fn game_dir_y_existencia() {
    let tmp = fixture();
    let scan = scan_legacy(tmp.path()).unwrap();
    for inst in &scan.instances {
        let expected = tmp.path().join("instances").join(&inst.id).join("minecraft");
        assert_eq!(inst.game_dir, expected, "game_dir de {}", inst.id);
    }
    let by_id = |id: &str| scan.instances.iter().find(|i| i.id == id).unwrap();
    assert!(by_id("vanilla-1.20.1").game_dir_exists);
    assert!(by_id("forge-1.20.1-47.2.0").game_dir_exists);
    assert!(!by_id("fabric-1.21.1-0.16.9").game_dir_exists, "fabric no tiene carpeta");
}

#[test]
fn entradas_malas_van_a_skipped_sin_abortar() {
    let tmp = fixture();
    let scan = scan_legacy(tmp.path()).unwrap();
    assert_eq!(scan.skipped.len(), 3, "skipped: {:?}", scan.skipped);
    assert!(scan.skipped.iter().any(|s| s.contains("optifine") && s.contains("desconocido")));
    assert!(scan.skipped.iter().any(|s| s.contains("../x")));
    assert!(scan.skipped.iter().any(|s| s.contains("fabric-sin-version") && s.contains("versión")));
    // Ningún id malicioso llega a instances.
    assert!(scan.instances.iter().all(|i| !i.id.contains("..") && !i.id.contains('/')));
}

#[test]
fn rechaza_ids_con_separadores_y_puntos() {
    let tmp = TempDir::new().unwrap();
    write_instances(
        tmp.path(),
        &json!([
            { "id": "..", "version": "1.20.1", "loader": "vanilla" },
            { "id": "a/b", "version": "1.20.1", "loader": "vanilla" },
            { "id": "a\\b", "version": "1.20.1", "loader": "vanilla" },
            { "id": "C:evil", "version": "1.20.1", "loader": "vanilla" },
            { "id": "a..b", "version": "1.20.1", "loader": "vanilla" },
            { "id": "ok-1.20.1", "version": "1.20.1", "loader": "vanilla" }
        ]),
    );
    let scan = scan_legacy(tmp.path()).unwrap();
    assert_eq!(scan.instances.len(), 1);
    assert_eq!(scan.instances[0].id, "ok-1.20.1");
    assert_eq!(scan.skipped.len(), 5, "skipped: {:?}", scan.skipped);
}

#[test]
fn entradas_no_objeto_y_duplicados_van_a_skipped() {
    let tmp = TempDir::new().unwrap();
    write_instances(
        tmp.path(),
        &json!([
            42,
            "texto",
            { "id": "dup", "version": "1.20.1", "loader": "vanilla" },
            { "id": "dup", "version": "1.21.1", "loader": "fabric", "loaderVersion": "0.16.9" },
            { "id": "otra", "version": "1.20.1", "loader": "vanilla" }
        ]),
    );
    let scan = scan_legacy(tmp.path()).unwrap();
    assert_eq!(scan.instances.len(), 2);
    assert_eq!(scan.instances[0].mc_version, "1.20.1", "gana la primera aparición");
    assert_eq!(scan.skipped.len(), 3, "skipped: {:?}", scan.skipped);
}

#[test]
fn version_unknown_se_trata_como_ausente() {
    let tmp = TempDir::new().unwrap();
    write_instances(
        tmp.path(),
        &json!([{ "id": "zip-generico", "version": "unknown", "loader": "vanilla", "type": "modpack" }]),
    );
    let scan = scan_legacy(tmp.path()).unwrap();
    assert!(scan.instances.is_empty());
    assert_eq!(scan.skipped.len(), 1);
}

#[test]
fn memoria_fuera_de_rango_da_none() {
    let tmp = TempDir::new().unwrap();
    write_instances(
        tmp.path(),
        &json!([
            { "id": "poca", "version": "1.20.1", "loader": "vanilla", "memoryMaxMb": 256 },
            { "id": "mucha", "version": "1.20.1", "loader": "vanilla", "memoryMaxMb": 65536 },
            { "id": "bien", "version": "1.20.1", "loader": "vanilla", "memoryMaxMb": 3072 }
        ]),
    );
    let scan = scan_legacy(tmp.path()).unwrap();
    assert_eq!(scan.instances[0].memory_mb, None);
    assert_eq!(scan.instances[1].memory_mb, None);
    assert_eq!(scan.instances[2].memory_mb, Some(3072));
}

#[test]
fn icono_legado_inexistente_da_none() {
    let tmp = TempDir::new().unwrap();
    write_instances(
        tmp.path(),
        &json!([{ "id": "sin-icono", "version": "1.20.1", "loader": "vanilla", "icon": { "file": "icon.png" } }]),
    );
    let scan = scan_legacy(tmp.path()).unwrap();
    assert_eq!(scan.instances[0].icon, None);
}

#[test]
fn archivo_inexistente_da_listas_vacias() {
    let tmp = TempDir::new().unwrap();
    let scan = scan_legacy(tmp.path()).unwrap();
    assert!(scan.instances.is_empty());
    assert!(scan.skipped.is_empty());
}

#[test]
fn json_corrupto_da_instance_invalid() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("instances.json"), b"[{\"id\": \"x\", ").unwrap();
    let err = scan_legacy(tmp.path()).unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid);
}

#[test]
fn json_que_no_es_lista_da_instance_invalid() {
    let tmp = TempDir::new().unwrap();
    write_instances(tmp.path(), &json!({ "id": "suelta" }));
    let err = scan_legacy(tmp.path()).unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid);
}
