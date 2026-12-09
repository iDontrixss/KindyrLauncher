//! Arreglos F-CORE2 sobre contenido y externos, comprobables sin red: tope de subida informado (H2-16),
//! UNC y tipos inválidos rechazados (K-19, H2-20), activar/borrar (H2-18), exportación y copia de
//! importación fuera del hilo async (K-21, S5-01).

use std::path::{Path, PathBuf};

use kp_core::ext_external::ExternalImportRequest;
use kp_core::kp_instance::external::{ExternalProgress, ImportSelection};
use kp_core::kp_instance::Loader;
use kp_core::kp_types::{CancelToken, ErrorCode, NullSink};
use kp_core::Core;

fn core_in(tmp: &Path) -> Core {
    Core::new(tmp.join("data"), None, 1).unwrap()
}

fn instancia(core: &Core) -> String {
    core.instances.create("t", "1.0", Loader::Vanilla, None, "1.0", 1024).unwrap().id
}

fn carpeta_mods(core: &Core, id: &str) -> PathBuf {
    core.instances.game_dir(id).unwrap().join("mods")
}

/// H2-16: más de 20 archivos en una subida: los que pasan del tope aparecen en `skipped` con su motivo.
#[test]
fn subida_informa_los_archivos_que_pasan_del_tope() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let id = instancia(&core);
    let paths: Vec<String> = (0..21).map(|i| tmp.path().join(format!("f{i}.jar")).display().to_string()).collect();
    let v = core.content_upload(&id, "", &paths).unwrap();
    let skipped = v["skipped"].as_array().unwrap();
    let too_many: Vec<_> = skipped.iter().filter(|s| s["reason"] == "too-many").collect();
    assert_eq!(too_many.len(), 1, "el archivo 21 debe informarse: {skipped:?}");
    assert_eq!(too_many[0]["file"], "f20.jar");
}

/// K-19 / S2-02: una ruta UNC en la subida no se toca (no hay conexión SMB) y se informa como `not-local`.
#[test]
fn subida_rechaza_rutas_unc() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let id = instancia(&core);
    let v = core.content_upload(&id, "", &["\\\\servidor\\comparte\\mod.jar".to_string()]).unwrap();
    assert_eq!(v["skipped"][0]["reason"], "not-local");
}

/// K-19 / H2-20: carpeta de descarga UNC o tipo inválido se rechazan antes de cualquier petición de red.
#[tokio::test]
async fn descarga_rechaza_carpeta_unc_y_tipo_invalido() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let (sink, cancel) = (NullSink, CancelToken::new());
    let dir = tmp.path().display().to_string();

    let e = core.modrinth_download("proyecto", None, None, None, None, None, "\\\\servidor\\comparte", &sink, &cancel).await.expect_err("UNC");
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    let e = core.cf_download(1, None, None, None, None, "\\\\servidor\\comparte", &sink, &cancel).await.expect_err("UNC");
    assert_eq!(e.code, ErrorCode::InvalidMetadata);

    let e = core.modrinth_download("proyecto", None, Some("bogus"), None, None, None, &dir, &sink, &cancel).await.expect_err("tipo");
    assert_eq!(e.code, ErrorCode::InstanceInvalid);
    let e = core.cf_download(1, None, Some("bogus"), None, None, &dir, &sink, &cancel).await.expect_err("tipo");
    assert_eq!(e.code, ErrorCode::InstanceInvalid);
}

/// H2-18: activar y desactivar ida y vuelta; borrar deja la carpeta sin restos ocultos.
#[test]
fn activar_desactivar_y_borrar_dejan_la_carpeta_limpia() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let id = instancia(&core);
    let mods = carpeta_mods(&core, &id);
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("a.jar"), b"contenido").unwrap();

    assert_eq!(core.content_toggle(&id, "mod", "a.jar").unwrap(), "a.jar.disabled");
    assert!(mods.join("a.jar.disabled").is_file() && !mods.join("a.jar").exists());
    assert_eq!(core.content_toggle(&id, "mod", "a.jar.disabled").unwrap(), "a.jar");
    assert!(mods.join("a.jar").is_file());

    core.content_delete(&id, "mod", "a.jar").unwrap();
    let restos: Vec<_> = std::fs::read_dir(&mods).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(restos.is_empty(), "no deben quedar archivos apartados: {restos:?}");
}

/// K-21 / S5-02: exportar una instancia sin mods (sin red) escribe el `.mrpack` fuera del hilo async.
#[tokio::test]
async fn exportar_instancia_sin_mods_escribe_el_mrpack() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let id = instancia(&core);
    let dest = tmp.path().join("salida.mrpack");
    let nombre = core.content_export_mrpack(&id, &dest).await.expect("exportar");
    assert_eq!(nombre, "t");
    assert!(dest.is_file());
    let bytes = std::fs::read(&dest).unwrap();
    assert!(bytes.starts_with(b"PK"), "un .mrpack es un zip");
}

/// S5-01: la importación copia la carpeta de otro launcher (sin red: perfil vanilla) y entrega el progreso.
#[tokio::test]
async fn importar_carpeta_externa_copia_los_mods() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let ajena = tmp.path().join("ajena");
    std::fs::create_dir_all(ajena.join("mods")).unwrap();
    std::fs::write(ajena.join("mods").join("x.jar"), b"mod").unwrap();
    std::fs::write(ajena.join("options.txt"), b"fov:0").unwrap();

    let req = ExternalImportRequest {
        launcher_id: "prism".into(),
        game_dir: ajena.display().to_string(),
        name: "Importada".into(),
        minecraft_version: "1.21.1".into(),
        loader: "vanilla".into(),
        loader_version: None,
        selection: ImportSelection::default(),
        icon: None,
    };
    let eventos = std::sync::atomic::AtomicUsize::new(0);
    let progreso = |_p: ExternalProgress| {
        eventos.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    };
    let done = core.external_import(&req, &progreso, &CancelToken::new()).await.expect("importar");
    assert!(Path::new(&done.minecraft_root).join("mods").join("x.jar").is_file());
    assert!(Path::new(&done.minecraft_root).join("options.txt").is_file());
    assert!(eventos.load(std::sync::atomic::Ordering::SeqCst) > 0, "debe entregarse progreso");
    // El origen no se toca.
    assert!(ajena.join("mods").join("x.jar").is_file());
}
