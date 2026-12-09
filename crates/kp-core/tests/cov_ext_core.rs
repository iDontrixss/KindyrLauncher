//! Cobertura de `ext_content` y `ext_external` que no tenían prueba (los básicos están en
//! `fix_core2_contenido.rs`): conflictos al activar, borrado acotado al tipo, listado con dueño,
//! subida sin sobrescribir, validación de la importación, importación de Prism con memoria y selección,
//! cancelación y errores de escaneo. Carpetas temporales, sin red (solo loader vanilla, sin instalar nada).

use std::path::{Path, PathBuf};

use kp_core::ext_external::ExternalImportRequest;
use kp_core::kp_instance::external::{ExternalProgress, ImportSelection};
use kp_core::kp_instance::Loader;
use kp_core::kp_types::{CancelToken, ErrorCode};
use kp_core::Core;
use serde_json::json;

fn core_in(tmp: &Path) -> Core {
    Core::new(tmp.join("data"), None, 1).unwrap()
}

fn instancia(core: &Core) -> String {
    core.instances.create("t", "1.0", Loader::Vanilla, None, "1.0", 1024).unwrap().id
}

fn carpeta_mods(core: &Core, id: &str) -> PathBuf {
    core.instances.game_dir(id).unwrap().join("mods")
}

/// CRC-32 (IEEE) bit a bit: suficiente para un zip de prueba.
fn crc32(datos: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in datos {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Zip mínimo sin compresión. kp-core no tiene la crate `zip` como dependencia (y no se toca Cargo.toml),
/// así que los jars sintéticos se escriben a mano. Fecha DOS fija (1980-01-01).
fn zip_minimo(path: &Path, entradas: &[(&str, &[u8])]) {
    let mut out = Vec::new();
    let mut centrales = Vec::new();
    let fecha: u16 = 0x21;
    for (nombre, datos) in entradas {
        let offset = out.len() as u32;
        let crc = crc32(datos);
        let n = nombre.as_bytes();
        let len = datos.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&fecha.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(n.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(n);
        out.extend_from_slice(datos);

        centrales.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        centrales.extend_from_slice(&20u16.to_le_bytes());
        centrales.extend_from_slice(&20u16.to_le_bytes());
        centrales.extend_from_slice(&0u16.to_le_bytes());
        centrales.extend_from_slice(&0u16.to_le_bytes());
        centrales.extend_from_slice(&0u16.to_le_bytes());
        centrales.extend_from_slice(&fecha.to_le_bytes());
        centrales.extend_from_slice(&crc.to_le_bytes());
        centrales.extend_from_slice(&len.to_le_bytes());
        centrales.extend_from_slice(&len.to_le_bytes());
        centrales.extend_from_slice(&(n.len() as u16).to_le_bytes());
        centrales.extend_from_slice(&0u16.to_le_bytes());
        centrales.extend_from_slice(&0u16.to_le_bytes());
        centrales.extend_from_slice(&0u16.to_le_bytes());
        centrales.extend_from_slice(&0u16.to_le_bytes());
        centrales.extend_from_slice(&0u32.to_le_bytes());
        centrales.extend_from_slice(&offset.to_le_bytes());
        centrales.extend_from_slice(n);
    }
    let cd_offset = out.len() as u32;
    let cd_size = centrales.len() as u32;
    out.extend_from_slice(&centrales);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entradas.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entradas.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(path, out).unwrap();
}

/// Jar sintético con descriptor de Fabric (lo reconoce `classify_content`).
fn jar_fabric(path: &Path) {
    zip_minimo(path, &[("fabric.mod.json", b"{}")]);
}

/// Escribe el manifiesto de contenido de una instancia.
fn manifiesto(core: &Core, id: &str, mods: serde_json::Value) {
    let game = core.instances.game_dir(id).unwrap();
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join("kindyr-content.json"), json!({ "version": 1, "mods": mods, "requires": {} }).to_string()).unwrap();
}

// ---------------------------------------------------------------- activar / borrar

#[test]
fn activar_no_sobrescribe_si_ya_existe_la_otra_version() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let id = instancia(&core);
    let mods = carpeta_mods(&core, &id);
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("a.jar"), b"activo").unwrap();
    std::fs::write(mods.join("a.jar.disabled"), b"apagado").unwrap();

    let err = core.content_toggle(&id, "mod", "a.jar").unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid);
    assert_eq!(std::fs::read(mods.join("a.jar")).unwrap(), b"activo", "ninguno de los dos se toca");
    assert_eq!(std::fs::read(mods.join("a.jar.disabled")).unwrap(), b"apagado");

    let err = core.content_toggle(&id, "mod", "fantasma.jar").unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid, "un contenido que no existe no se activa");
}

#[test]
fn borrar_solo_quita_la_entrada_de_su_mismo_tipo() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let id = instancia(&core);
    let mods = carpeta_mods(&core, &id);
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("x.jar"), b"mod").unwrap();
    let packs = core.instances.game_dir(&id).unwrap().join("resourcepacks");
    std::fs::create_dir_all(&packs).unwrap();
    std::fs::write(packs.join("x.jar"), b"pack").unwrap();
    manifiesto(
        &core,
        &id,
        json!([
            { "projectId": "mod-x", "title": "Mod X", "versionId": "v1", "versionNumber": "1", "filename": "x.jar", "sha1": "00", "requiredBy": null, "source": "modrinth" },
            { "projectId": "pack-x", "title": "Pack X", "versionId": "p1", "versionNumber": "1", "filename": "x.jar", "sha1": "00", "requiredBy": null, "source": "modrinth", "kind": "resourcepack" }
        ]),
    );

    core.content_delete(&id, "resourcepack", "x.jar").unwrap();
    assert!(!packs.join("x.jar").exists());
    assert!(mods.join("x.jar").exists(), "el mod con el mismo nombre no se toca");
    let game = core.instances.game_dir(&id).unwrap();
    let quedan = kp_core::kp_content::list_installed(&game).unwrap();
    assert_eq!(quedan.len(), 1, "solo se quita la entrada del resource pack");
    assert_eq!(quedan[0].project_id, "mod-x");
}

// ---------------------------------------------------------------- listado con dueño

#[test]
fn listar_contenido_marca_lo_subido_a_mano_y_lo_desactivado() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let id = instancia(&core);
    let mods = carpeta_mods(&core, &id);
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("a.jar"), b"a").unwrap();
    std::fs::write(mods.join("b.jar.disabled"), b"b").unwrap();
    std::fs::write(mods.join("cf.jar"), b"c").unwrap();
    manifiesto(
        &core,
        &id,
        json!([
            { "projectId": "proj-a", "title": "A", "versionId": "va", "versionNumber": "1", "filename": "a.jar", "sha1": "00", "requiredBy": null, "source": "modrinth" },
            { "projectId": "1902", "title": "Mod de CurseForge", "versionId": "55", "versionNumber": "[1.20] Mod 2.0", "filename": "cf.jar", "sha1": "11", "requiredBy": null, "source": "curseforge" }
        ]),
    );

    let items = core.content_list(&id).unwrap();
    let a = items.iter().find(|v| v["file"] == "a.jar").expect("a.jar listado");
    assert_eq!(a["uploaded"], json!(false), "tiene dueño en el manifiesto");
    assert_eq!(a["projectId"], json!("proj-a"));
    assert_eq!(a["enabled"], json!(true));
    // El nombre y la versión del manifiesto viajan con la fila: la interfaz no puede consultar a Modrinth por el
    // id numérico de un mod de CurseForge y, sin esto, lo mostraba como "1902".
    let cf = items.iter().find(|v| v["file"] == "cf.jar").expect("cf.jar listado");
    assert_eq!(cf["source"], json!("curseforge"));
    assert_eq!(cf["projectId"], json!("1902"));
    assert_eq!(cf["title"], json!("Mod de CurseForge"));
    assert_eq!(cf["versionNumber"], json!("[1.20] Mod 2.0"));
    assert_eq!(a["title"], json!("A"));
    let b = items.iter().find(|v| v["file"] == "b.jar.disabled").expect("b.jar.disabled listado");
    assert_eq!(b["uploaded"], json!(true), "sin entrada en el manifiesto: lo subió el usuario");
    assert_eq!(b["projectId"], json!(""));
    assert_eq!(b["baseName"], json!("b.jar"));
    assert_eq!(b["enabled"], json!(false));
}

// ---------------------------------------------------------------- subida

#[test]
fn subir_no_sobrescribe_un_archivo_existente_y_clasifica_el_nuevo() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let id = instancia(&core);
    let mods = carpeta_mods(&core, &id);
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("a.jar"), b"VIEJO").unwrap();

    let origen = tmp.path().join("origen");
    std::fs::create_dir_all(&origen).unwrap();
    jar_fabric(&origen.join("a.jar"));
    jar_fabric(&origen.join("nuevo.jar"));
    let rutas = vec![
        origen.join("a.jar").to_string_lossy().into_owned(),
        origen.join("nuevo.jar").to_string_lossy().into_owned(),
    ];
    let r = core.content_upload(&id, "", &rutas).unwrap();

    let copiados = r["copied"].as_array().unwrap();
    assert_eq!(copiados.len(), 1, "solo el nombre libre se copia: {r}");
    assert_eq!(copiados[0]["file"], json!("nuevo.jar"));
    assert_eq!(copiados[0]["kind"], json!("mod"));
    assert_eq!(copiados[0]["loader"], json!("fabric"));
    let omitidos = r["skipped"].as_array().unwrap();
    assert!(omitidos.iter().any(|s| s["file"] == "a.jar" && s["reason"] == "exists"), "{r}");
    assert_eq!(std::fs::read(mods.join("a.jar")).unwrap(), b"VIEJO", "el archivo existente no se pisa");
    assert!(mods.join("nuevo.jar").is_file());
}

#[test]
fn subir_rechaza_rutas_relativas_y_archivos_que_no_son_contenido() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let id = instancia(&core);
    let origen = tmp.path().join("origen");
    std::fs::create_dir_all(&origen).unwrap();
    std::fs::write(origen.join("notas.txt"), b"hola").unwrap();
    let r = core
        .content_upload(&id, "", &["relativa/a.jar".to_string(), origen.join("notas.txt").to_string_lossy().into_owned()])
        .unwrap();
    assert!(r["copied"].as_array().unwrap().is_empty());
    let omitidos = r["skipped"].as_array().unwrap();
    assert!(omitidos.iter().any(|s| s["reason"] == "not-local"), "ruta relativa: {r}");
    assert!(omitidos.iter().any(|s| s["file"] == "notas.txt" && s["reason"] != "exists"), "texto plano no es contenido: {r}");
    assert!(!carpeta_mods(&core, &id).join("notas.txt").exists());
}

// ---------------------------------------------------------------- importación de otro launcher

fn prism_con_mods(tmp: &Path) -> PathBuf {
    let root = tmp.join("PrismLauncher");
    let inst = root.join("instances/mi-prism");
    std::fs::create_dir_all(inst.join("minecraft/mods")).unwrap();
    std::fs::create_dir_all(inst.join("minecraft/config")).unwrap();
    std::fs::create_dir_all(inst.join("minecraft/saves/Mundo")).unwrap();
    std::fs::write(inst.join("instance.cfg"), "name=Mi Prism\nOverrideMemory=true\nMaxMemAlloc=6144\n").unwrap();
    std::fs::write(inst.join("minecraft/mods/a.jar"), b"AAAA").unwrap();
    std::fs::write(inst.join("minecraft/config/c.toml"), b"c=1").unwrap();
    std::fs::write(inst.join("minecraft/saves/Mundo/level.dat"), b"mundo").unwrap();
    std::fs::write(inst.join("minecraft/options.txt"), b"fov:70").unwrap();
    root
}

fn peticion(launcher: &str, game_dir: &Path, nombre: &str, mc: &str, loader: &str) -> ExternalImportRequest {
    ExternalImportRequest {
        launcher_id: launcher.into(),
        game_dir: game_dir.to_string_lossy().into_owned(),
        name: nombre.into(),
        minecraft_version: mc.into(),
        loader: loader.into(),
        loader_version: None,
        selection: ImportSelection::default(),
        icon: None,
    }
}

#[tokio::test]
async fn importar_prism_usa_su_memoria_y_no_toca_el_origen() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let root = prism_con_mods(tmp.path());
    let game = root.join("instances/mi-prism/minecraft");
    let progreso = |_p: ExternalProgress| {};

    let req = peticion("prism", &game, "Importada", "1.21.1", "vanilla");
    let r = core.external_import(&req, &progreso, &CancelToken::new()).await.unwrap();

    assert_eq!(r.name, "Importada");
    assert_eq!(r.copied_bytes, 4 + 3 + 5 + 6, "mods, config, saves y options.txt");
    assert_eq!(std::fs::read(Path::new(&r.minecraft_root).join("mods/a.jar")).unwrap(), b"AAAA");
    assert_eq!(std::fs::read(Path::new(&r.minecraft_root).join("options.txt")).unwrap(), b"fov:70");
    let inst = core.instances.get(&r.instance_id).unwrap();
    assert_eq!(inst.memory_mb, 6144, "la memoria del launcher de origen manda");
    assert_eq!(inst.source.as_deref(), Some("external:prism"));
    assert_eq!(std::fs::read(game.join("mods/a.jar")).unwrap(), b"AAAA", "el origen sigue intacto");
    assert!(game.join("saves/Mundo/level.dat").is_file());
}

#[tokio::test]
async fn importar_respeta_la_seleccion_del_usuario() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let root = prism_con_mods(tmp.path());
    let game = root.join("instances/mi-prism/minecraft");
    let progreso = |_p: ExternalProgress| {};

    let mut req = peticion("prism", &game, "Sin mods", "1.21.1", "vanilla");
    req.selection = ImportSelection { mods: false, saves: false, ..ImportSelection::default() };
    let r = core.external_import(&req, &progreso, &CancelToken::new()).await.unwrap();
    let dest = Path::new(&r.minecraft_root);
    assert!(!dest.join("mods").exists(), "mods desactivado");
    assert!(!dest.join("saves").exists(), "saves desactivado");
    assert!(dest.join("config/c.toml").is_file());
}

#[tokio::test]
async fn importar_valida_los_datos_antes_de_crear_nada() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let root = prism_con_mods(tmp.path());
    let game = root.join("instances/mi-prism/minecraft");
    let progreso = |_p: ExternalProgress| {};
    let c = CancelToken::new();

    let casos = [
        peticion("desconocido", &game, "X", "1.21.1", "vanilla"),
        peticion("prism", &game, "   ", "1.21.1", "vanilla"),
        peticion("prism", &game, &"n".repeat(97), "1.21.1", "vanilla"),
        peticion("prism", &game, "X", "1.21.1.x", "vanilla"),
        peticion("prism", &game, "X", "latest", "vanilla"),
        peticion("prism", &game, "X", "1.21.1", "optifine"),
    ];
    for req in &casos {
        let err = core.external_import(req, &progreso, &c).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::InstanceInvalid, "{req:?}");
    }
    assert!(core.instances.list().unwrap().is_empty(), "ningún caso inválido deja instancia");
}

#[tokio::test]
async fn importar_cancelada_antes_de_copiar_no_deja_instancia() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let root = prism_con_mods(tmp.path());
    let game = root.join("instances/mi-prism/minecraft");
    let progreso = |_p: ExternalProgress| {};
    let c = CancelToken::new();
    c.cancel();
    let err = core.external_import(&peticion("prism", &game, "Cancelada", "1.21.1", "vanilla"), &progreso, &c)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert!(core.instances.list().unwrap().is_empty());
}

// ---------------------------------------------------------------- escaneo

#[test]
fn escanear_valida_raiz_y_launcher() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let root = prism_con_mods(tmp.path());

    let l = core.external_scan("prism", Some(&root.to_string_lossy())).instances.len();
    assert_eq!(l, 1, "la raíz indicada se escanea");

    let malo = core.external_scan("prism", Some("relativa/carpeta"));
    assert_eq!(malo.error.as_deref(), Some("Carpeta no válida."));
    assert!(malo.instances.is_empty());

    let desconocido = core.external_scan("nope", Some(&root.to_string_lossy()));
    assert_eq!(desconocido.error.as_deref(), Some("Launcher no válido."));
}
