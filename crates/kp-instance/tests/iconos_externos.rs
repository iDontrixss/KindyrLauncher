//! Icono de las instancias de otros launchers: cada lector debe ofrecer la imagen que el launcher de origen tiene
//! guardada para la instancia (Prism: `iconKey` + `icons/`; CurseForge: `profileImagePath`; Modrinth App:
//! `instances.icon_path`; oficial: `icon` como `data:` URI). Datos sintéticos en carpetas temporales, sin red.

use std::fs;
use std::path::{Path, PathBuf};

use kp_instance::external::{list_instances, ExternalEntry, ExternalIcon, ExternalListing};
use serde_json::json;
use tempfile::TempDir;

fn escribir(p: impl AsRef<Path>, datos: impl AsRef<[u8]>) {
    let p = p.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, datos).unwrap();
}

fn carpeta(p: impl AsRef<Path>) -> PathBuf {
    let p = p.as_ref();
    fs::create_dir_all(p).unwrap();
    p.to_path_buf()
}

fn texto(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn por_id<'a>(l: &'a ExternalListing, id: &str) -> &'a ExternalEntry {
    l.instances
        .iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("falta la entrada {id}; hay {:?}", l.instances.iter().map(|e| &e.id).collect::<Vec<_>>()))
}

/// Cabecera PNG: en la lista solo cuenta la extensión y el tamaño; la imagen se comprueba al aplicarla.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nxxxx";

// ---------------------------------------------------------------- Prism

fn prism_instancia(root: &Path, id: &str, cfg: &str) {
    escribir(root.join("instances").join(id).join("instance.cfg"), cfg);
    escribir(
        root.join("instances").join(id).join("mmc-pack.json"),
        json!({"components": [{"uid": "net.minecraft", "version": "1.20.1"}]}).to_string(),
    );
    carpeta(root.join("instances").join(id).join("minecraft"));
}

#[test]
fn prism_ofrece_el_icono_personalizado_de_icons() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("PrismLauncher"));
    escribir(root.join("icons/mi-icono.webp"), b"RIFFxxxxWEBP");
    prism_instancia(&root, "a", "name=A\niconKey=mi-icono\n");

    let l = list_instances("prism", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    assert_eq!(por_id(&l, "a").icon, Some(ExternalIcon::File(texto(&root.join("icons").join("mi-icono.webp")))));
}

#[test]
fn prism_sin_archivo_para_la_clave_no_tiene_icono() {
    // `grass` es un icono que trae el propio Prism: no hay archivo que importar.
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("PrismLauncher"));
    carpeta(root.join("icons"));
    prism_instancia(&root, "a", "name=A\niconKey=grass\n");
    prism_instancia(&root, "b", "name=B\n");

    let l = list_instances("prism", &root);
    assert_eq!(por_id(&l, "a").icon, None);
    assert_eq!(por_id(&l, "b").icon, None, "sin iconKey tampoco");
}

#[test]
fn prism_respeta_iconsdir_de_su_configuracion() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("PrismLauncher"));
    escribir(root.join("prismlauncher.cfg"), "[General]\nIconsDir=mis-iconos\n");
    escribir(root.join("mis-iconos/x.png"), PNG);
    escribir(root.join("icons/x.png"), b"no debe usarse");
    prism_instancia(&root, "a", "name=A\niconKey=x\n");

    let l = list_instances("prism", &root);
    assert_eq!(por_id(&l, "a").icon, Some(ExternalIcon::File(texto(&root.join("mis-iconos").join("x.png")))));
}

#[test]
fn prism_no_sale_de_la_carpeta_de_iconos() {
    // Una clave con separadores o `..` no es un nombre de icono: nunca debe apuntar fuera de `icons/`.
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("PrismLauncher"));
    carpeta(root.join("icons"));
    escribir(root.join("secreto.png"), PNG);
    prism_instancia(&root, "a", "name=A\niconKey=../secreto\n");
    prism_instancia(&root, "b", &format!("name=B\niconKey={}\n", texto(&root.join("secreto"))));

    let l = list_instances("prism", &root);
    assert_eq!(por_id(&l, "a").icon, None);
    assert_eq!(por_id(&l, "b").icon, None);
}

#[test]
fn un_icono_enorme_o_que_no_es_archivo_no_se_ofrece() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("PrismLauncher"));
    escribir(root.join("icons/grande.png"), vec![0u8; 5 * 1024 * 1024 + 1]);
    carpeta(root.join("icons/carpeta.png"));
    prism_instancia(&root, "a", "name=A\niconKey=grande\n");
    prism_instancia(&root, "b", "name=B\niconKey=carpeta\n");

    let l = list_instances("prism", &root);
    assert_eq!(por_id(&l, "a").icon, None, "supera los 5 MiB");
    assert_eq!(por_id(&l, "b").icon, None, "una carpeta no es un icono");
}

// ---------------------------------------------------------------- CurseForge

fn cf_instancia(root: &Path, id: &str, extra: serde_json::Value) {
    let mut j = json!({"name": id, "gameVersion": "1.20.1", "baseModLoader": {"name": "forge-47.4.16", "minecraftVersion": "1.20.1"}});
    j.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    escribir(root.join(id).join("minecraftinstance.json"), j.to_string());
}

#[test]
fn curseforge_ofrece_profileimagepath() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("Instances"));
    escribir(tmp.path().join("fotos/pack.png"), PNG);
    escribir(root.join("relativa/profileImage.png"), PNG);
    cf_instancia(&root, "absoluta", json!({"profileImagePath": texto(&tmp.path().join("fotos").join("pack.png"))}));
    cf_instancia(&root, "relativa", json!({"profileImagePath": "profileImage.png"}));
    cf_instancia(&root, "nula", json!({"profileImagePath": null}));
    cf_instancia(&root, "no-imagen", json!({"profileImagePath": texto(&tmp.path().join("fotos/pack.exe"))}));
    escribir(tmp.path().join("fotos/pack.exe"), b"MZ");

    let l = list_instances("curseforge", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    assert_eq!(por_id(&l, "absoluta").icon, Some(ExternalIcon::File(texto(&tmp.path().join("fotos").join("pack.png")))));
    assert_eq!(
        por_id(&l, "relativa").icon,
        Some(ExternalIcon::File(texto(&root.join("relativa").join("profileImage.png")))),
        "relativa a la carpeta de la instancia"
    );
    assert_eq!(por_id(&l, "nula").icon, None);
    assert_eq!(por_id(&l, "no-imagen").icon, None, "solo PNG, JPG, WebP o GIF");
}

// ---------------------------------------------------------------- Modrinth App

fn sqlite(path: &Path, sql: &str) {
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute_batch(sql).unwrap();
}

#[test]
fn modrinth_ofrece_icon_path_de_app_db() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("ModrinthApp"));
    carpeta(root.join("profiles/p1"));
    carpeta(root.join("profiles/p2"));
    let icono = root.join("caches/icons/abc.png");
    escribir(&icono, PNG);
    sqlite(
        &root.join("app.db"),
        &format!(
            "CREATE TABLE instances (id TEXT, name TEXT, path TEXT, icon_path TEXT);
             CREATE TABLE instance_content_sets (instance_id TEXT, game_version TEXT, loader TEXT, loader_version TEXT);
             INSERT INTO instances VALUES ('i1', 'Con icono', 'p1', '{}');
             INSERT INTO instances VALUES ('i2', 'Sin icono', 'p2', NULL);
             INSERT INTO instance_content_sets VALUES ('i1', '1.20.1', 'fabric', '0.15.0');
             INSERT INTO instance_content_sets VALUES ('i2', '1.20.1', 'fabric', '0.15.0');",
            texto(&icono).replace('\'', "''")
        ),
    );

    let l = list_instances("modrinth", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    let con = por_id(&l, "i1");
    assert!(con.supported, "{:?}", con.reason);
    assert_eq!(con.icon, Some(ExternalIcon::File(texto(&icono))));
    assert_eq!(por_id(&l, "i2").icon, None);
}

#[test]
fn modrinth_sin_la_columna_icon_path_sigue_listando() {
    // Versiones antiguas de la app no tienen `icon_path`: el listado no puede romperse por eso.
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("ModrinthApp"));
    carpeta(root.join("profiles/p1"));
    sqlite(
        &root.join("app.db"),
        "CREATE TABLE instances (id TEXT, name TEXT, path TEXT);
         CREATE TABLE instance_content_sets (instance_id TEXT, game_version TEXT, loader TEXT, loader_version TEXT);
         INSERT INTO instances VALUES ('i1', 'Vieja', 'p1');
         INSERT INTO instance_content_sets VALUES ('i1', '1.20.1', 'fabric', '0.15.0');",
    );

    let l = list_instances("modrinth", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    let e = por_id(&l, "i1");
    assert!(e.supported, "{:?}", e.reason);
    assert_eq!(e.icon, None);
}

// ---------------------------------------------------------------- Minecraft oficial

#[test]
fn official_ofrece_el_icono_incrustado_y_ignora_los_nombres_de_icono() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join(".minecraft"));
    let png = "data:image/png;base64,iVBORw0KGgo=";
    escribir(
        root.join("launcher_profiles.json"),
        json!({"profiles": {
            "con-foto":   {"name": "Con foto",   "lastVersionId": "1.20.1", "icon": png},
            "con-nombre": {"name": "Con nombre", "lastVersionId": "1.20.1", "icon": "Dirt"},
            "sin-icono":  {"name": "Sin icono",  "lastVersionId": "1.20.1"},
            "no-imagen":  {"name": "No imagen",  "lastVersionId": "1.20.1", "icon": "data:text/html;base64,PGI+"}
        }})
        .to_string(),
    );

    let l = list_instances("official", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    assert_eq!(por_id(&l, "con-foto").icon, Some(ExternalIcon::DataUri(png.to_string())));
    for id in ["con-nombre", "sin-icono", "no-imagen"] {
        assert_eq!(por_id(&l, id).icon, None, "{id}");
    }
}

#[test]
fn el_icono_viaja_a_la_interfaz_como_file_o_datauri() {
    // La interfaz recibe `{ "file": ... }` o `{ "dataUri": ... }` y lo devuelve tal cual al importar.
    let archivo = serde_json::to_value(ExternalIcon::File("C:\\x\\a.png".into())).unwrap();
    assert_eq!(archivo, json!({"file": "C:\\x\\a.png"}));
    let dato = serde_json::to_value(ExternalIcon::DataUri("data:image/png;base64,AA==".into())).unwrap();
    assert_eq!(dato, json!({"dataUri": "data:image/png;base64,AA=="}));
    let de_vuelta: ExternalIcon = serde_json::from_value(dato).unwrap();
    assert_eq!(de_vuelta, ExternalIcon::DataUri("data:image/png;base64,AA==".into()));
}
