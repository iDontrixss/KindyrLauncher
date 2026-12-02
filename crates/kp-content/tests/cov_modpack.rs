//! Cobertura de la actualización de modpacks (`update_modpack`) y de su registro (`kindyr-modpack.json`).
//! Los packs de prueba solo llevan `overrides/` (sin archivos del índice), porque las descargas del índice
//! exigen un dominio permitido de Modrinth/CurseForge y no pueden ir a un servidor local. Sin red.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use kp_content::update::{
    modpack_record_from_pack, read_modpack_record, update_modpack, write_modpack_record, ModpackRecord, PackOrigin,
};
use kp_download::Downloader;
use kp_types::{CancelToken, ErrorCode, NullSink};
use serde_json::{json, Value};
use tempfile::TempDir;

fn escribir(p: impl AsRef<Path>, datos: impl AsRef<[u8]>) {
    let p = p.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, datos).unwrap();
}

/// Índice de `.mrpack` mínimo y válido (Minecraft 1.21.1 con Fabric).
fn indice(files: Value) -> Value {
    json!({
        "formatVersion": 1, "game": "minecraft", "versionId": "1.0.0", "name": "Pack de prueba",
        "files": files, "dependencies": { "minecraft": "1.21.1", "fabric-loader": "0.16.0" }
    })
}

/// Crea un `.mrpack` sintético con su índice y las entradas dadas (nombre, contenido).
fn mrpack(path: &Path, index: Option<Value>, entradas: &[(&str, &[u8])]) -> PathBuf {
    let mut z = zip::ZipWriter::new(File::create(path).unwrap());
    let opt = zip::write::SimpleFileOptions::default();
    if let Some(idx) = index {
        z.start_file("modrinth.index.json", opt).unwrap();
        z.write_all(idx.to_string().as_bytes()).unwrap();
    }
    for (name, data) in entradas {
        z.start_file(*name, opt).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
    path.to_path_buf()
}

fn descargador() -> Downloader {
    Downloader::new(4).unwrap().with_retries(0)
}

fn origen(version: &str) -> PackOrigin {
    PackOrigin { project_id: "proyecto-pack".into(), version_id: version.into() }
}

// ---------------------------------------------------------------- primera instalación y actualización

#[tokio::test]
async fn update_modpack_instala_y_luego_actualiza_quitando_lo_que_ya_no_trae() {
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    // El usuario tiene su propio mundo y sus opciones antes de instalar el pack.
    escribir(game.join("options.txt"), b"fov:70");
    escribir(game.join("saves/Mundo/level.dat"), b"mundo");

    let v1 = mrpack(
        &tmp.path().join("v1.mrpack"),
        Some(indice(json!([]))),
        &[
            ("overrides/config/a.toml", b"v1"),
            ("overrides/mods/viejo.jar", b"viejo"),
            ("overrides/options.txt", b"opciones-del-pack"),
            ("overrides/saves/Mundo/level.dat", b"del-pack"),
        ],
    );
    let r1 = update_modpack(&game, &v1, Some(&origen("v1")), &descargador(), &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(r1.name, "Pack de prueba");
    assert_eq!(r1.mc_version, "1.21.1");
    assert_eq!(r1.loader, "fabric");
    assert_eq!(r1.overrides_written, 2, "config y mods; las rutas protegidas no cuentan");
    assert!(r1.kept_user_files.iter().any(|p| p == "options.txt"));
    assert!(r1.kept_user_files.iter().any(|p| p == "saves/Mundo/level.dat"));
    assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"fov:70", "options.txt del usuario intacto");
    assert_eq!(fs::read(game.join("saves/Mundo/level.dat")).unwrap(), b"mundo", "el mundo nunca se toca");

    let rec1 = read_modpack_record(&game).unwrap().expect("registro tras la primera instalación");
    assert_eq!(rec1.files, vec!["config/a.toml".to_string(), "mods/viejo.jar".to_string()]);
    assert_eq!(rec1.version_id.as_deref(), Some("v1"));

    // Versión 2: ya no trae mods/viejo.jar y cambia config/a.toml.
    let v2 = mrpack(
        &tmp.path().join("v2.mrpack"),
        Some(indice(json!([]))),
        &[("overrides/config/a.toml", b"v2"), ("overrides/mods/nuevo.jar", b"nuevo")],
    );
    let r2 = update_modpack(&game, &v2, Some(&origen("v2")), &descargador(), &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(r2.removed, vec!["mods/viejo.jar".to_string()], "lo que el pack anterior escribió y el nuevo no trae se borra");
    assert!(!game.join("mods/viejo.jar").exists());
    assert_eq!(fs::read(game.join("mods/nuevo.jar")).unwrap(), b"nuevo");
    assert_eq!(fs::read(game.join("config/a.toml")).unwrap(), b"v2");

    let rec2 = read_modpack_record(&game).unwrap().unwrap();
    assert_eq!(rec2.version_id.as_deref(), Some("v2"));
    assert_eq!(rec2.project_id.as_deref(), Some("proyecto-pack"));
    assert_eq!(rec2.files, vec!["config/a.toml".to_string(), "mods/nuevo.jar".to_string()]);
    assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"fov:70", "sigue intacto tras la segunda actualización");
}

#[tokio::test]
async fn update_modpack_no_pisa_un_archivo_del_usuario_que_el_pack_no_escribio() {
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    escribir(game.join("config/usuario.toml"), b"mio");
    let pack = mrpack(
        &tmp.path().join("p.mrpack"),
        Some(indice(json!([]))),
        &[("overrides/config/usuario.toml", b"del-pack"), ("overrides/config/nuevo.toml", b"nuevo")],
    );
    let r = update_modpack(&game, &pack, None, &descargador(), &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(fs::read(game.join("config/usuario.toml")).unwrap(), b"mio", "el archivo del usuario no se sobrescribe");
    assert!(r.kept_user_files.iter().any(|p| p == "config/usuario.toml"));
    assert_eq!(fs::read(game.join("config/nuevo.toml")).unwrap(), b"nuevo");
    // Sin origen no se inventa proyecto ni versión.
    let rec = read_modpack_record(&game).unwrap().unwrap();
    assert_eq!(rec.project_id, None);
    assert_eq!(rec.version_id, None);
}

#[tokio::test]
async fn update_modpack_rechaza_el_indice_sin_urls_permitidas_y_no_escribe_nada() {
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    // Un archivo del índice con URL local no está en la lista de dominios permitidos.
    let pack = mrpack(
        &tmp.path().join("malo.mrpack"),
        Some(indice(json!([{
            "path": "mods/x.jar",
            "hashes": { "sha1": "0000000000000000000000000000000000000000" },
            "downloads": ["http://127.0.0.1:9/x.jar"],
            "fileSize": 1
        }]))),
        &[("overrides/config/a.toml", b"no-debe-llegar")],
    );
    let err = update_modpack(&game, &pack, None, &descargador(), &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidMetadata);
    assert!(err.message.contains("dominio permitido"), "el motivo es la URL: {}", err.message);
    assert!(!game.join("config/a.toml").exists(), "validar antes de escribir overrides");
    assert!(read_modpack_record(&game).unwrap().is_none(), "sin registro nuevo");
}

#[tokio::test]
async fn update_modpack_rechaza_rutas_del_indice_fuera_de_la_carpeta() {
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    let pack = mrpack(
        &tmp.path().join("ruta.mrpack"),
        Some(indice(json!([{
            "path": "../fuera.txt",
            "hashes": { "sha1": "0000000000000000000000000000000000000000" },
            "downloads": ["https://cdn.modrinth.com/x.txt"],
            "fileSize": 1
        }]))),
        &[],
    );
    let err = update_modpack(&game, &pack, None, &descargador(), &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidMetadata);
    assert!(err.message.contains("Ruta insegura"), "el motivo es la ruta: {}", err.message);
    assert!(!tmp.path().join("fuera.txt").exists());
}

#[tokio::test]
async fn update_modpack_registro_con_rutas_malas_no_borra_nada_fuera() {
    // Un registro editado a mano o dañado puede traer rutas peligrosas: al leerlo se descartan.
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    escribir(game.join("mods/viejo.jar"), b"viejo");
    escribir(tmp.path().join("fuera.txt"), b"no me borres");
    write_modpack_record(
        &game,
        &ModpackRecord {
            project_id: None,
            version_id: None,
            name: "Anterior".into(),
            mc_version: "1.21.1".into(),
            loader: "fabric".into(),
            files: vec!["mods/viejo.jar".into(), "../fuera.txt".into(), "/abs/x.txt".into()],
            source: Some("modrinth".into()),
        },
    )
    .unwrap();
    let pack = mrpack(&tmp.path().join("nuevo.mrpack"), Some(indice(json!([]))), &[]);
    let r = update_modpack(&game, &pack, None, &descargador(), &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(r.removed, vec!["mods/viejo.jar".to_string()]);
    assert!(!game.join("mods/viejo.jar").exists());
    assert!(tmp.path().join("fuera.txt").exists(), "una ruta ../ del registro nunca se borra");
}

#[tokio::test]
async fn update_modpack_cancelado_no_escribe_registro() {
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    let pack = mrpack(&tmp.path().join("c.mrpack"), Some(indice(json!([]))), &[("overrides/config/a.toml", b"x")]);
    let cancel = CancelToken::new();
    cancel.cancel();
    let err = update_modpack(&game, &pack, None, &descargador(), &NullSink, &cancel).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert!(read_modpack_record(&game).unwrap().is_none());
    assert!(!game.join("config/a.toml").exists());
}

// ---------------------------------------------------------------- registro del modpack

#[test]
fn modpack_record_from_pack_excluye_lo_no_cliente_y_lo_protegido() {
    let tmp = TempDir::new().unwrap();
    let pack = mrpack(
        &tmp.path().join("r.mrpack"),
        Some(indice(json!([
            {"path": "mods/cliente.jar", "hashes": {"sha1": "0000000000000000000000000000000000000000"}, "downloads": ["https://cdn.modrinth.com/a.jar"], "fileSize": 1},
            {"path": "mods/solo-servidor.jar", "hashes": {"sha1": "0000000000000000000000000000000000000000"}, "downloads": ["https://cdn.modrinth.com/b.jar"],
             "fileSize": 1, "env": {"client": "unsupported", "server": "required"}}
        ]))),
        &[
            ("overrides/mods/extra.jar", b"x"),
            ("overrides/options.txt", b"protegido"),
            ("client-overrides/config/cliente.toml", b"y"),
        ],
    );
    let rec = modpack_record_from_pack(&pack, Some(&origen("v9"))).unwrap();
    assert_eq!(
        rec.files,
        vec!["config/cliente.toml".to_string(), "mods/cliente.jar".to_string(), "mods/extra.jar".to_string()],
        "ordenado, sin el no-cliente ni options.txt"
    );
    assert_eq!(rec.project_id.as_deref(), Some("proyecto-pack"));
    assert_eq!(rec.version_id.as_deref(), Some("v9"));
    assert_eq!(rec.name, "Pack de prueba");
    assert_eq!(rec.loader, "fabric");
    assert_eq!(rec.source.as_deref(), Some("modrinth"));
    let sin = modpack_record_from_pack(&pack, None).unwrap();
    assert_eq!((sin.project_id, sin.version_id), (None, None));
}

#[test]
fn registro_del_modpack_ida_y_vuelta_y_errores() {
    let tmp = TempDir::new().unwrap();
    assert!(read_modpack_record(tmp.path()).unwrap().is_none(), "sin registro: None, no error");

    let rec = ModpackRecord {
        project_id: Some("p".into()),
        version_id: Some("v".into()),
        name: "N".into(),
        mc_version: "1.21.1".into(),
        loader: "neoforge".into(),
        files: vec!["mods/a.jar".into()],
        source: None,
    };
    write_modpack_record(tmp.path(), &rec).unwrap();
    assert_eq!(read_modpack_record(tmp.path()).unwrap().unwrap(), rec);

    escribir(tmp.path().join("kindyr-modpack.json"), b"{ no es json");
    let err = read_modpack_record(tmp.path()).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidMetadata, "un registro corrupto se informa, no se ignora");
}
