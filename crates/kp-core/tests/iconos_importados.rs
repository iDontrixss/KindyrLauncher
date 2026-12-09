//! Las instancias que nacen de otro launcher, de "Subir archivo" o de Descubrir deben conservar su foto.
//! Antes de este arreglo ninguno de los tres caminos escribía `Instance.icon`, así que la instancia quedaba con
//! el icono por defecto aunque el origen tuviera uno.
//!
//! Aquí se prueba, sin red, el camino de otro launcher completo (listar y luego importar lo que el listado ofreció,
//! con loader vanilla para no instalar nada) y que los dos importadores de modpacks llaman a la parte del icono.
//! Traer el logo del proyecto de Modrinth necesita red: `cargo test -p kp-core --lib pack_icon -- --ignored`.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use kp_core::ext_external::ExternalImportRequest;
use kp_core::kp_instance::external::{ExternalEntry, ExternalProgress, ImportSelection};
use kp_core::kp_types::CancelToken;
use kp_core::Core;

/// PNG de 1x1 píxel (cabecera real): suficiente para que cuente como imagen.
const PNG_1X1: [u8; 70] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00,
    0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
    0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49,
    0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn core_in(tmp: &Path) -> Core {
    Core::new(tmp.join("data"), None, 1).unwrap()
}

/// Carpeta de Prism con una instancia que usa el icono personalizado `mi-icono` de `icons/`.
fn prism_con_icono(tmp: &Path) -> PathBuf {
    let root = tmp.join("PrismLauncher");
    let inst = root.join("instances").join("mi-prism");
    std::fs::create_dir_all(inst.join("minecraft").join("mods")).unwrap();
    std::fs::create_dir_all(root.join("icons")).unwrap();
    std::fs::write(root.join("icons").join("mi-icono.png"), PNG_1X1).unwrap();
    std::fs::write(inst.join("instance.cfg"), "name=Mi Prism\niconKey=mi-icono\n").unwrap();
    // Con loader Fabric la entrada es compatible; la petición de los tests pide `vanilla` para no descargar nada.
    std::fs::write(
        inst.join("mmc-pack.json"),
        r#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.fabricmc.fabric-loader","version":"0.15.0"}]}"#,
    )
    .unwrap();
    std::fs::write(inst.join("minecraft").join("mods").join("a.jar"), b"AAAA").unwrap();
    root
}

/// La petición que arma la interfaz a partir de una entrada del listado (incluido el icono que ofreció). El loader
/// va siempre como `vanilla`: instalar Fabric o Forge necesita red y el icono no depende de él.
fn peticion(launcher: &str, e: &ExternalEntry) -> ExternalImportRequest {
    ExternalImportRequest {
        launcher_id: launcher.into(),
        game_dir: e.game_dir.clone(),
        name: e.name.clone(),
        minecraft_version: e.minecraft_version.clone().unwrap(),
        loader: "vanilla".into(),
        loader_version: None,
        selection: ImportSelection::default(),
        icon: e.icon.clone(),
    }
}

fn entrada(core: &Core, launcher: &str, root: &Path, id: &str) -> ExternalEntry {
    let listado = core.external_scan(launcher, Some(&root.to_string_lossy()));
    assert!(listado.error.is_none(), "{:?}", listado.error);
    let e = listado.instances.into_iter().find(|e| e.id == id).unwrap_or_else(|| panic!("falta {id}"));
    assert!(e.supported, "{:?}", e.reason);
    e
}

#[tokio::test]
async fn importar_de_prism_conserva_el_icono() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let root = prism_con_icono(tmp.path());
    let e = entrada(&core, "prism", &root, "mi-prism");
    assert!(e.icon.is_some(), "el listado debe ofrecer el icono de Prism");
    let progreso = |_p: ExternalProgress| {};

    let hecho = core.external_import(&peticion("prism", &e), &progreso, &CancelToken::new()).await.unwrap();

    assert!(hecho.skipped.is_empty(), "{:?}", hecho.skipped);
    let inst = core.instances.get(&hecho.instance_id).unwrap();
    let icono = inst.icon.as_deref().expect("la instancia importada debe tener el icono del origen");
    assert_eq!(std::fs::read(icono).expect("el archivo del icono debe existir"), PNG_1X1, "es la misma imagen del origen");
    assert!(Path::new(icono).starts_with(core.instances.instance_path(&hecho.instance_id).unwrap()), "vive en la carpeta de la instancia");
    assert!(root.join("icons").join("mi-icono.png").is_file(), "el origen sigue intacto");
}

#[tokio::test]
async fn importar_del_launcher_oficial_conserva_el_icono_incrustado() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let root = tmp.path().join(".minecraft");
    let juego = tmp.path().join("juego-oficial");
    std::fs::create_dir_all(juego.join("mods")).unwrap();
    std::fs::write(juego.join("mods").join("a.jar"), b"AAAA").unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let b64 = base64::engine::general_purpose::STANDARD.encode(PNG_1X1);
    std::fs::write(
        root.join("launcher_profiles.json"),
        serde_json::json!({"profiles": {"p1": {
            "name": "Oficial", "gameDir": juego.to_string_lossy(), "lastVersionId": "1.21.1",
            "icon": format!("data:image/png;base64,{b64}")
        }}})
        .to_string(),
    )
    .unwrap();
    let e = entrada(&core, "official", &root, "p1");
    let progreso = |_p: ExternalProgress| {};

    let hecho = core.external_import(&peticion("official", &e), &progreso, &CancelToken::new()).await.unwrap();

    let inst = core.instances.get(&hecho.instance_id).unwrap();
    let icono = inst.icon.as_deref().expect("la instancia importada debe tener el icono incrustado del perfil");
    assert_eq!(std::fs::read(icono).unwrap(), PNG_1X1);
}

#[tokio::test]
async fn un_icono_que_no_se_puede_aplicar_no_hace_fallar_la_importacion() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let root = prism_con_icono(tmp.path());
    let e = entrada(&core, "prism", &root, "mi-prism");
    let mut req = peticion("prism", &e);
    // Entre listar e importar el archivo desapareció (o la interfaz mandó una ruta inexistente).
    req.icon = Some(kp_core::kp_instance::external::ExternalIcon::File(tmp.path().join("no-existe.png").to_string_lossy().into_owned()));
    let progreso = |_p: ExternalProgress| {};

    let hecho = core.external_import(&req, &progreso, &CancelToken::new()).await.expect("la importación vale igual");

    assert_eq!(std::fs::read(Path::new(&hecho.minecraft_root).join("mods").join("a.jar")).unwrap(), b"AAAA", "lo demás se copió");
    assert!(hecho.skipped.iter().any(|s| s.starts_with("Icono no importado")), "se avisa del motivo: {:?}", hecho.skipped);
    assert_eq!(core.instances.get(&hecho.instance_id).unwrap().icon, None);
}

#[tokio::test]
async fn sin_icono_en_el_origen_la_instancia_queda_sin_icono() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_in(tmp.path());
    let root = prism_con_icono(tmp.path());
    std::fs::write(root.join("instances").join("mi-prism").join("instance.cfg"), "name=Mi Prism\niconKey=grass\n").unwrap();
    let e = entrada(&core, "prism", &root, "mi-prism");
    assert!(e.icon.is_none());
    let progreso = |_p: ExternalProgress| {};

    let hecho = core.external_import(&peticion("prism", &e), &progreso, &CancelToken::new()).await.unwrap();

    assert!(hecho.skipped.is_empty(), "no es un fallo: {:?}", hecho.skipped);
    assert_eq!(core.instances.get(&hecho.instance_id).unwrap().icon, None);
}

// ---------------------------------------------------------------- modpacks (Descubrir y "Subir archivo")
//
// Crear la instancia de un modpack descarga el juego y el loader, así que no se puede ejercitar sin red. Como en
// `pack_sin_base_deps.rs`, este test fija en el código que los dos importadores piden el icono al terminar bien.

const LIB: &str = include_str!("../src/lib.rs");

/// Texto del método `name`: hasta su llave de cierre (la primera línea con exactamente 4 espacios y `}`).
fn body_of(name: &str) -> &'static str {
    let start = LIB.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("no se encontró fn {name}"));
    let rest = &LIB[start..];
    let end = rest.find("\n    }").unwrap_or_else(|| panic!("no se encontró el final de fn {name}"));
    &rest[..end]
}

#[test]
fn importar_mrpack_pone_la_foto_del_modpack() {
    let body = body_of("import_mrpack");
    assert!(body.contains("with_modrinth_icon("), "import_mrpack debe poner el icono del proyecto de Modrinth");
    assert!(body.contains("modrinth_project_of_pack("), "un .mrpack subido a mano se reconoce por su hash");
    assert!(body.contains("read_origin_sidecar"), "un pack de Descubrir ya trae su proyecto en el origen");
}

#[test]
fn importar_modpack_de_curseforge_pone_el_logo() {
    let body = body_of("cf_import_modpack");
    assert!(body.contains("with_curseforge_icon("), "cf_import_modpack debe poner el logo del proyecto de CurseForge");
}
