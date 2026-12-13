//! Conflictos que declara el propio jar y que Modrinth/CurseForge no publican: `breaks` de Fabric/Quilt y mods
//! duplicados. Caso real: MaLiLib 0.27.21 se niega a cargar con Sodium anterior a 0.8.7 o Iris anterior a 1.10.7
//! (el modpack traía Sodium 0.8.4 e Iris 1.10.5) y el juego abortaba con "Incompatible mods found!".

use std::io::{Cursor, Write};
use std::path::Path;

use kp_content::presence;
use serde_json::{json, Value};

/// Jar falso con `fabric.mod.json`.
fn fabric_jar(id: &str, version: &str, depends: Value, breaks: Value) -> Vec<u8> {
    let meta = json!({ "schemaVersion": 1, "id": id, "version": version, "depends": depends, "breaks": breaks }).to_string();
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zw.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
    zw.write_all(meta.as_bytes()).unwrap();
    zw.finish().unwrap().into_inner()
}

fn quilt_jar(id: &str, version: &str, breaks: Value) -> Vec<u8> {
    let meta = json!({ "schema_version": 1, "quilt_loader": { "id": id, "version": version, "breaks": breaks } }).to_string();
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zw.start_file("quilt.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
    zw.write_all(meta.as_bytes()).unwrap();
    zw.finish().unwrap().into_inner()
}

fn put(game_dir: &Path, name: &str, bytes: Vec<u8>) {
    let mods = game_dir.join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join(name), bytes).unwrap();
}

fn malilib() -> Vec<u8> {
    fabric_jar("malilib", "0.27.21", json!({}), json!({ "sodium": "<0.8.7-", "iris": "<1.10.7-" }))
}

const MALILIB: &str = "malilib-fabric-1.21.11-0.27.21.jar";

#[test]
fn malilib_rompe_con_sodium_e_iris_viejos() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), MALILIB, malilib());
    put(dir.path(), "sodium-fabric-0.8.4+mc1.21.11.jar", fabric_jar("sodium", "0.8.4+mc1.21.11", json!({}), json!({})));
    put(dir.path(), "iris-fabric-1.10.5+mc1.21.11.jar", fabric_jar("iris", "1.10.5+mc1.21.11", json!({}), json!({})));

    let warnings = presence::range_warnings(dir.path(), &[MALILIB.to_string()]).unwrap();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("sodium") && w.contains("0.8.4") && w.contains(MALILIB)), "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("iris") && w.contains("1.10.5")), "{warnings:?}");
}

#[test]
fn versiones_nuevas_no_dan_aviso() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), MALILIB, malilib());
    put(dir.path(), "sodium-fabric-0.8.14+mc1.21.11.jar", fabric_jar("sodium", "0.8.14+mc1.21.11", json!({}), json!({})));
    put(dir.path(), "iris-fabric-1.10.8+mc1.21.11.jar", fabric_jar("iris", "1.10.8+mc1.21.11", json!({}), json!({})));
    // El límite exacto (0.8.7) ya está fuera del rango `<0.8.7-`.
    put(dir.path(), "limite.jar", fabric_jar("limite", "1.0", json!({}), json!({ "sodium": "<0.8.7-" })));

    assert!(presence::range_warnings(dir.path(), &[MALILIB.to_string(), "limite.jar".to_string()]).unwrap().is_empty());
}

#[test]
fn con_pre_release_de_por_medio_no_se_avisa_de_algo_dudoso() {
    // Fabric ordena las pre-release por debajo de la versión final y el comparador las ignora: si una interviene,
    // mejor callar que dar un conflicto inventado.
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), MALILIB, malilib());
    put(dir.path(), "sodium-fabric-0.8.4-beta.1+mc1.21.11.jar", fabric_jar("sodium", "0.8.4-beta.1+mc1.21.11", json!({}), json!({})));
    put(dir.path(), "rompe.jar", fabric_jar("rompe", "1.0", json!({}), json!({ "farsight": "<=1.21-4.5", "cullleaves": "<=3.4.0-fabric" })));
    put(dir.path(), "farsight.jar", fabric_jar("farsight", "1.21-4.6", json!({}), json!({})));
    put(dir.path(), "cullleaves.jar", fabric_jar("cullleaves", "3.5.0-fabric", json!({}), json!({})));

    let nuevos = [MALILIB.to_string(), "rompe.jar".to_string()];
    assert!(presence::range_warnings(dir.path(), &nuevos).unwrap().is_empty());
}

#[test]
fn instalar_sodium_viejo_con_malilib_ya_puesto_avisa() {
    // El orden contrario: lo nuevo es Sodium y lo que lo rechaza ya estaba instalado.
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), MALILIB, malilib());
    let sodium = "sodium-fabric-0.8.4+mc1.21.11.jar";
    put(dir.path(), sodium, fabric_jar("sodium", "0.8.4+mc1.21.11", json!({}), json!({})));

    let warnings = presence::range_warnings(dir.path(), &[sodium.to_string()]).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains(MALILIB) && warnings[0].contains("0.8.4"), "{warnings:?}");
}

#[test]
fn lo_instalado_que_pide_otra_version_de_lo_nuevo_avisa() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "dependiente.jar", fabric_jar("dependiente", "1.0", json!({ "libreria": ">=2.0" }), json!({})));
    put(dir.path(), "libreria-1.5.jar", fabric_jar("libreria", "1.5", json!({}), json!({})));

    let warnings = presence::range_warnings(dir.path(), &["libreria-1.5.jar".to_string()]).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("dependiente.jar") && warnings[0].contains("1.5"), "{warnings:?}");
}

#[test]
fn el_mismo_mod_dos_veces_avisa() {
    // Caso real: Fabric API puesta al crear la instancia y otra copia que traía el modpack.
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "fabric-api-0.141.6+1.21.11.jar", fabric_jar("fabric-api", "0.141.6+1.21.11", json!({}), json!({})));
    let nuevo = "fabric-api-0.141.3+1.21.11.jar";
    put(dir.path(), nuevo, fabric_jar("fabric-api", "0.141.3+1.21.11", json!({}), json!({})));

    let warnings = presence::range_warnings(dir.path(), &[nuevo.to_string()]).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("dos veces") && warnings[0].contains("fabric-api-0.141.6"), "{warnings:?}");
}

#[test]
fn una_copia_desactivada_no_es_duplicado() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "fabric-api-0.141.6+1.21.11.jar.disabled", fabric_jar("fabric-api", "0.141.6+1.21.11", json!({}), json!({})));
    let nuevo = "fabric-api-0.141.3+1.21.11.jar";
    put(dir.path(), nuevo, fabric_jar("fabric-api", "0.141.3+1.21.11", json!({}), json!({})));

    assert!(presence::range_warnings(dir.path(), &[nuevo.to_string()]).unwrap().is_empty());
}

#[test]
fn breaks_se_lee_en_fabric_y_quilt() {
    let mut fabric = presence::read_jar_meta(&malilib()).unwrap().breaks;
    fabric.sort();
    assert_eq!(fabric, vec![("iris".to_string(), "<1.10.7-".to_string()), ("sodium".to_string(), "<0.8.7-".to_string())]);

    // Rango en lista = alternativas; rango vacío = no se puede evaluar y se omite.
    let lista = presence::read_jar_meta(&fabric_jar("a", "1", json!({}), json!({ "b": ["<1.0", ">=3.0"], "c": "" }))).unwrap();
    assert_eq!(lista.breaks, vec![("b".to_string(), "<1.0||>=3.0".to_string())]);

    let quilt = presence::read_jar_meta(&quilt_jar(
        "q",
        "1.0",
        json!(["todo", { "id": "algo", "versions": "<2.0" }, { "id": "raro", "versions": { "all": ["<1.0"] } }, { "id": "sin-rango" }]),
    ))
    .unwrap();
    assert_eq!(
        quilt.breaks,
        vec![
            ("todo".to_string(), "*".to_string()),
            ("algo".to_string(), "<2.0".to_string()),
            ("sin-rango".to_string(), "*".to_string())
        ],
        "una forma de rango que no se sabe leer (`raro`) no debe dar un conflicto inventado"
    );
}

#[test]
fn el_slug_reconoce_el_mismo_mod_de_otra_plataforma() {
    let keys = presence::keys_modrinth_slug("Xy123456", "fabric-language-kotlin");
    assert!(keys.contains(&"mr:Xy123456".to_string()));
    assert!(keys.contains(&"mid:fabric-language-kotlin".to_string()));
    assert!(keys.contains(&"mid:fabric_language_kotlin".to_string()));
    assert!(presence::keys_curseforge_slug(308769, "Fabric-Language-Kotlin").contains(&"mid:fabric-language-kotlin".to_string()));
    // Un slug raro no genera claves.
    assert_eq!(presence::keys_modrinth_slug("Xy123456", "no es un slug!"), presence::keys_modrinth("Xy123456"));
    assert_eq!(presence::keys_modrinth_slug("Xy123456", ""), presence::keys_modrinth("Xy123456"));
}

// ------------------------------------------------------------------ revisión de lo ya instalado

/// La instancia del informe: nada tiene actualización y aun así Fabric se niega a arrancar.
fn instancia_con_choques(dir: &Path) {
    let sin = json!({});
    put(dir, "sodium.jar", fabric_jar("sodium", "0.8.15-beta.2+mc1.21.11", sin.clone(), sin.clone()));
    let pide = json!({ "sodium": ["=0.8.4", "=0.8.6", "=0.8.7", "=0.8.11", "=0.8.12"] });
    put(dir, "voxy.jar", fabric_jar("voxy", "0.2.16-beta", pide, sin.clone()));
    put(dir, "iris.jar", fabric_jar("iris", "1.10.8+mc1.21.11", json!({ "sodium": ["0.8.x"] }), sin.clone()));
    let extra = json!({ "sodium": "0.8.15-beta.2+mc1.21.11", "fabricloader": ">=0.20.1", "minecraft": "1.21.11" });
    put(dir, "sodium-extra.jar", fabric_jar("sodium-extra", "0.9.6-beta.2+mc1.21.11", extra, sin.clone()));
}

fn fabric(version: &str) -> Option<presence::LoaderPin<'_>> {
    Some(presence::LoaderPin { loader: "fabric", version })
}

#[test]
fn lo_instalado_que_no_arrancaria_se_dice_con_nombre_y_motivo() {
    let dir = tempfile::tempdir().unwrap();
    instancia_con_choques(dir.path());
    let problemas = presence::installed_problems(dir.path(), fabric("0.18.4")).unwrap();
    assert_eq!(problemas.len(), 2, "{problemas:?}");
    assert!(problemas[0].contains("sodium-extra.jar") && problemas[0].contains("Fabric Loader >=0.20.1"), "{problemas:?}");
    assert!(problemas[1].contains("voxy.jar") && problemas[1].contains("sodium") && problemas[1].contains("0.8.15-beta.2"), "{problemas:?}");
    assert!(problemas[1].contains("=0.8.4 o =0.8.6"), "el rango se lee en cristiano: {problemas:?}");

    // Con un loader que llega, solo queda el choque entre mods.
    let problemas = presence::installed_problems(dir.path(), fabric("0.20.1")).unwrap();
    assert_eq!(problemas.len(), 1, "{problemas:?}");
    assert!(problemas[0].contains("voxy.jar"));
}

#[test]
fn un_mod_desactivado_no_cuenta_y_sin_loader_de_mods_no_se_revisa() {
    let dir = tempfile::tempdir().unwrap();
    instancia_con_choques(dir.path());
    let mods = dir.path().join("mods");
    std::fs::rename(mods.join("voxy.jar"), mods.join("voxy.jar.disabled")).unwrap();
    assert!(presence::installed_problems(dir.path(), fabric("0.20.1")).unwrap().is_empty());
    assert!(presence::installed_problems(dir.path(), None).unwrap().is_empty());
    // Un jar multiloader en una instancia de Forge no se juzga con su `fabric.mod.json`.
    let forge = Some(presence::LoaderPin { loader: "forge", version: "47.2.0" });
    assert!(presence::installed_problems(dir.path(), forge).unwrap().is_empty());
}

#[test]
fn lo_instalado_tambien_dice_lo_que_un_mod_declara_incompatible() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), MALILIB, malilib());
    put(dir.path(), "sodium.jar", fabric_jar("sodium", "0.8.4+mc1.21.11", json!({}), json!({})));
    let problemas = presence::installed_problems(dir.path(), fabric("0.18.4")).unwrap();
    assert_eq!(problemas.len(), 1, "{problemas:?}");
    assert!(problemas[0].contains(MALILIB) && problemas[0].contains("no es compatible con sodium"), "{problemas:?}");
}

#[test]
fn ante_la_duda_de_una_pre_release_no_se_acusa_a_nadie() {
    // 1.0.0 es posterior a 1.0.0-alpha, pero el comparador solo ve números: no puede afirmar que no se cumple.
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "lib.jar", fabric_jar("lib", "1.0.0", json!({}), json!({})));
    put(dir.path(), "mod.jar", fabric_jar("mod", "1.0.0", json!({ "lib": ">1.0.0-alpha", "ausente": ">=9" }), json!({})));
    assert!(presence::installed_problems(dir.path(), fabric("0.18.4")).unwrap().is_empty());
}
