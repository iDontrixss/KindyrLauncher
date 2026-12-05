//! Actualizaciones de mods: respetan el canal (una versión estable no salta a beta/alpha) y no instalan un jar que
//! pide un Fabric Loader más nuevo que el de la instancia.
//!
//! Caso real: `check_updates` tomaba la versión de `date_published` más reciente sin mirar `version_type`, así que
//! ScalableLux 0.3.0-alpha, Sodium Extra 0.9.6-beta o RenderScale 1.4.0-alpha.4 entraban con "Actualizar todo". Y un
//! mod que pide `fabricloader >=0.19` rompía el arranque de una instancia con el loader 0.18.4.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use kp_content::presence::{self, LoaderPin};
use kp_content::replace::{replace_file, replace_file_pinned, NewFile};
use kp_content::update::{apply_updates, apply_updates_pinned, channel_rank, check_updates, newest_in_channel, pick_cf_update};
use kp_curseforge::CfFile;
use kp_download::Downloader;
use kp_modrinth::{ModrinthClient, Version, VersionFile};
use kp_types::{CancelToken, NullSink};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use tempfile::TempDir;

// ---------------------------------------------------------------- utilidades

fn sha1_hex(datos: &[u8]) -> String {
    hex::encode(Sha1::digest(datos))
}

fn escribir(p: impl AsRef<Path>, datos: impl AsRef<[u8]>) {
    let p = p.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, datos).unwrap();
}

fn nombres(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = match fs::read_dir(dir) {
        Ok(rd) => rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect(),
        Err(_) => Vec::new(),
    };
    v.sort();
    v
}

fn manifiesto(game: &Path, mods: Value) {
    escribir(game.join("kindyr-content.json"), json!({"version": 1, "mods": mods, "requires": {}}).to_string());
}

fn entrada(proyecto: &str, version_id: &str, numero: &str, filename: &str, sha1: &str) -> Value {
    json!({
        "projectId": proyecto, "title": proyecto, "versionId": version_id, "versionNumber": numero,
        "filename": filename, "sha1": sha1, "requiredBy": null, "source": "modrinth", "kind": null
    })
}

/// Jar falso con `fabric.mod.json`.
fn fabric_jar(id: &str, version: &str, depends: Value) -> Vec<u8> {
    let meta = json!({ "schemaVersion": 1, "id": id, "version": version, "depends": depends }).to_string();
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zw.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
    zw.write_all(meta.as_bytes()).unwrap();
    zw.finish().unwrap().into_inner()
}

fn quilt_jar(id: &str, depends: Value) -> Vec<u8> {
    let meta = json!({ "schema_version": 1, "quilt_loader": { "id": id, "version": "1.0", "depends": depends } }).to_string();
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zw.start_file("quilt.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
    zw.write_all(meta.as_bytes()).unwrap();
    zw.finish().unwrap().into_inner()
}

fn ver(id: &str, tipo: &str, fecha: &str) -> Version {
    Version {
        id: id.into(),
        project_id: "p".into(),
        name: id.into(),
        version_number: id.into(),
        version_type: tipo.into(),
        game_versions: vec![],
        loaders: vec![],
        date_published: fecha.into(),
        files: vec![VersionFile {
            url: "https://cdn.modrinth.com/data/x.jar".into(),
            filename: format!("{id}.jar"),
            primary: true,
            size: 1,
            sha1: "00".into(),
            sha512: String::new(),
        }],
        dependencies: vec![],
    }
}

fn id_de(v: Option<Version>) -> Option<String> {
    v.map(|v| v.id)
}

// ---------------------------------------------------------------- canal (función pura)

#[test]
fn el_canal_se_ordena_de_mas_a_menos_estable() {
    assert!(channel_rank("release") < channel_rank("beta"));
    assert!(channel_rank("beta") < channel_rank("alpha"));
    // Un canal que no se conoce se trata como el menos estable: nunca se cuela en una actualización estable.
    assert_eq!(channel_rank("raro"), channel_rank("alpha"));
}

#[test]
fn una_version_estable_no_salta_a_beta_ni_alpha() {
    let lista = vec![
        ver("v4-alpha", "alpha", "2026-04-01T00:00:00Z"),
        ver("v3-beta", "beta", "2026-03-01T00:00:00Z"),
        ver("v2", "release", "2026-02-01T00:00:00Z"),
        ver("v1", "release", "2026-01-01T00:00:00Z"),
    ];
    assert_eq!(id_de(newest_in_channel(&lista, "v1")), Some("v2".into()));
}

#[test]
fn sin_release_nuevo_se_queda_en_la_instalada() {
    let lista = vec![ver("v3-beta", "beta", "2026-03-01T00:00:00Z"), ver("v1", "release", "2026-01-01T00:00:00Z")];
    // La "más nueva" es la propia instalada: `check_updates` la descarta porque su id coincide.
    assert_eq!(id_de(newest_in_channel(&lista, "v1")), Some("v1".into()));
}

#[test]
fn una_beta_instalada_acepta_beta_y_release_pero_no_alpha() {
    let lista = vec![
        ver("v4-alpha", "alpha", "2026-04-01T00:00:00Z"),
        ver("v3-beta", "beta", "2026-03-01T00:00:00Z"),
        ver("v2", "release", "2026-02-01T00:00:00Z"),
        ver("v1-beta", "beta", "2026-01-01T00:00:00Z"),
    ];
    assert_eq!(id_de(newest_in_channel(&lista, "v1-beta")), Some("v3-beta".into()));
}

#[test]
fn una_alpha_instalada_acepta_cualquier_canal() {
    let lista = vec![ver("v4-alpha", "alpha", "2026-04-01T00:00:00Z"), ver("v2", "release", "2026-02-01T00:00:00Z"), ver("v1-alpha", "alpha", "2026-01-01T00:00:00Z")];
    assert_eq!(id_de(newest_in_channel(&lista, "v1-alpha")), Some("v4-alpha".into()));
}

#[test]
fn si_la_instalada_no_esta_en_la_lista_solo_se_ofrece_release() {
    let lista = vec![ver("v3-beta", "beta", "2026-03-01T00:00:00Z"), ver("v2", "release", "2026-02-01T00:00:00Z")];
    assert_eq!(id_de(newest_in_channel(&lista, "desconocida")), Some("v2".into()));
    assert_eq!(id_de(newest_in_channel(&lista, "")), Some("v2".into()));
    // Y sin ninguna release, nada.
    assert!(newest_in_channel(&[ver("b", "beta", "2026-03-01T00:00:00Z")], "desconocida").is_none());
}

#[test]
fn las_versiones_sin_archivo_no_cuentan() {
    let mut sin_archivo = ver("v3", "release", "2026-03-01T00:00:00Z");
    sin_archivo.files.clear();
    let lista = vec![sin_archivo, ver("v2", "release", "2026-02-01T00:00:00Z")];
    assert_eq!(id_de(newest_in_channel(&lista, "v2")), Some("v2".into()));
}

// ---------------------------------------------------------------- canal (CurseForge)

fn cf(id: u64, tipo: u32, fecha: &str) -> CfFile {
    CfFile {
        id,
        mod_id: 1,
        file_name: format!("mod-{id}.jar"),
        display_name: format!("mod-{id}"),
        file_length: 1,
        download_count: 0,
        download_url: Some("https://edge.forgecdn.net/files/x.jar".into()),
        sha1: Some("00".into()),
        game_versions: vec![],
        date_published: fecha.into(),
        dependencies: vec![],
        release_type: tipo,
    }
}

#[test]
fn curseforge_tampoco_salta_de_release_a_beta_o_alpha() {
    let lista = vec![cf(4, 3, "2026-04-01"), cf(3, 2, "2026-03-01"), cf(2, 1, "2026-02-01"), cf(1, 1, "2026-01-01")];
    assert_eq!(pick_cf_update(&lista, "1").map(|f| f.id), Some(2));
    // Instalada una beta: acepta beta y release, no alpha.
    let lista = vec![cf(4, 3, "2026-04-01"), cf(3, 2, "2026-03-01"), cf(1, 2, "2026-01-01")];
    assert_eq!(pick_cf_update(&lista, "1").map(|f| f.id), Some(3));
    // Instalada desconocida: solo release.
    let lista = vec![cf(3, 2, "2026-03-01"), cf(2, 1, "2026-02-01")];
    assert_eq!(pick_cf_update(&lista, "999").map(|f| f.id), Some(2));
    assert!(pick_cf_update(&[cf(3, 2, "2026-03-01")], "999").is_none());
}

#[test]
fn curseforge_ignora_los_archivos_solo_web() {
    let mut web = cf(3, 1, "2026-03-01");
    web.download_url = None;
    let lista = vec![web, cf(2, 1, "2026-02-01")];
    assert_eq!(pick_cf_update(&lista, "2").map(|f| f.id), Some(2));
}

// ---------------------------------------------------------------- Fabric Loader (función pura)

fn meta(depends: Value) -> presence::JarMeta {
    presence::read_jar_meta(&fabric_jar("x", "1.0", depends)).unwrap()
}

fn fabric(version: &str) -> LoaderPin<'_> {
    LoaderPin { loader: "fabric", version }
}

#[test]
fn un_jar_que_pide_un_fabric_loader_mas_nuevo_se_detecta() {
    let m = meta(json!({ "fabricloader": ">=0.19.0", "minecraft": "~1.21.11" }));
    let problema = presence::loader_requirement_problem(&m, fabric("0.18.4")).expect("0.18.4 no llega a 0.19.0");
    assert!(problema.contains("Fabric Loader") && problema.contains("0.19.0") && problema.contains("0.18.4"), "{problema}");
}

#[test]
fn un_fabric_loader_suficiente_no_da_problema() {
    let m = meta(json!({ "fabricloader": ">=0.19.0" }));
    assert!(presence::loader_requirement_problem(&m, fabric("0.19.0")).is_none());
    assert!(presence::loader_requirement_problem(&m, fabric("0.19.2")).is_none());
    assert!(presence::loader_requirement_problem(&meta(json!({ "fabricloader": ">=0.15.0" })), fabric("0.18.4")).is_none());
}

#[test]
fn las_alternativas_del_rango_se_respetan() {
    let m = meta(json!({ "fabricloader": [">=0.15.0 <0.18.0", ">=0.19.0"] }));
    assert!(presence::loader_requirement_problem(&m, fabric("0.18.4")).is_some());
    assert!(presence::loader_requirement_problem(&m, fabric("0.16.0")).is_none());
    assert!(presence::loader_requirement_problem(&m, fabric("0.19.1")).is_none());
}

#[test]
fn lo_que_no_se_puede_comprobar_no_da_problema() {
    let exige = meta(json!({ "fabricloader": ">=0.19.0" }));
    // Otros loaders, versión de loader desconocida o ilegible.
    assert!(presence::loader_requirement_problem(&exige, LoaderPin { loader: "forge", version: "0.18.4" }).is_none());
    assert!(presence::loader_requirement_problem(&exige, LoaderPin { loader: "vanilla", version: "0.18.4" }).is_none());
    assert!(presence::loader_requirement_problem(&exige, fabric("")).is_none());
    assert!(presence::loader_requirement_problem(&exige, fabric("sin-numero")).is_none());
    // Sin dependencia del loader o con un rango vacío.
    assert!(presence::loader_requirement_problem(&meta(json!({ "minecraft": "1.21.11" })), fabric("0.18.4")).is_none());
    assert!(presence::loader_requirement_problem(&meta(json!({ "fabricloader": "" })), fabric("0.18.4")).is_none());
    // Un mod de Forge (mods.toml) no habla de Fabric Loader.
    let toml = presence::JarMeta { toml: true, depends: vec![("fabricloader".into(), ">=0.19.0".into())], ..Default::default() };
    assert!(presence::loader_requirement_problem(&toml, fabric("0.18.4")).is_none());
}

#[test]
fn quilt_loader_tambien_se_comprueba() {
    let m = presence::read_jar_meta(&quilt_jar("q", json!([{ "id": "quilt_loader", "versions": ">=0.26.0" }, "minecraft"]))).unwrap();
    let problema = presence::loader_requirement_problem(&m, LoaderPin { loader: "quilt", version: "0.25.0" }).expect("0.25.0 no llega a 0.26.0");
    assert!(problema.contains("Quilt Loader") && problema.contains("0.26.0"), "{problema}");
    assert!(presence::loader_requirement_problem(&m, LoaderPin { loader: "quilt", version: "0.26.1" }).is_none());
}

#[test]
fn jar_loader_problem_lee_el_archivo_en_disco() {
    let dir = TempDir::new().unwrap();
    let jar = dir.path().join("nuevo.jar");
    fs::write(&jar, fabric_jar("nuevo", "2.0", json!({ "fabricloader": ">=0.19.0" }))).unwrap();
    assert!(presence::jar_loader_problem(&jar, fabric("0.18.4")).is_some());
    assert!(presence::jar_loader_problem(&jar, fabric("0.19.0")).is_none());
    // Un archivo que no es un jar o no existe no es un problema que se pueda afirmar.
    fs::write(dir.path().join("texto.jar"), b"no es un zip").unwrap();
    assert!(presence::jar_loader_problem(&dir.path().join("texto.jar"), fabric("0.18.4")).is_none());
    assert!(presence::jar_loader_problem(&dir.path().join("no-existe.jar"), fabric("0.18.4")).is_none());
}

// ---------------------------------------------------------------- servidor local que simula Modrinth

struct Servidor {
    base: String,
    pedidas: Arc<Mutex<Vec<String>>>,
}

impl Servidor {
    fn arrancar(resp: impl Fn(&str, &str) -> (u16, Vec<u8>) + Send + Sync + 'static) -> Servidor {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let pedidas: Arc<Mutex<Vec<String>>> = Arc::default();
        let (h, f, b) = (pedidas.clone(), Arc::new(resp), base.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut sock) = stream else { break };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                }
                let text = String::from_utf8_lossy(&buf).to_string();
                let target = text.split_whitespace().nth(1).unwrap_or("/").to_string();
                h.lock().unwrap().push(target.clone());
                let (status, body) = f(&b, &target);
                let reason = if status == 200 { "OK" } else { "Not Found" };
                let head = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(head.as_bytes());
                let _ = sock.write_all(&body);
            }
        });
        Servidor { base, pedidas }
    }

    fn cliente(&self) -> ModrinthClient {
        ModrinthClient::with_base_url(format!("{}/v2", self.base))
    }

    fn pidio(&self, fragmento: &str) -> bool {
        self.pedidas.lock().unwrap().iter().any(|t| t.contains(fragmento))
    }
}

fn descargador() -> Downloader {
    Downloader::new(4).unwrap().with_retries(0)
}

/// Versión con la forma de la API de Modrinth.
fn version_json(base: &str, id: &str, numero: &str, tipo: &str, fecha: &str, archivo: &str, datos: &[u8]) -> Value {
    json!({
        "id": id, "project_id": "alfa", "name": numero, "version_number": numero, "version_type": tipo,
        "game_versions": ["1.21.1"], "loaders": ["fabric"], "date_published": fecha,
        "files": [{ "url": format!("{base}/files/{archivo}"), "filename": archivo, "primary": true,
                    "size": datos.len(), "hashes": { "sha1": sha1_hex(datos) } }],
        "dependencies": []
    })
}

// ---------------------------------------------------------------- check_updates / apply_updates

#[tokio::test]
async fn check_updates_no_ofrece_una_beta_a_quien_tiene_una_release() {
    let srv = Servidor::arrancar(|base, target| {
        let path = target.split('?').next().unwrap_or("");
        match path {
            "/v2/project/alfa/version" => (
                200,
                json!([
                    version_json(base, "alfa-v3", "3.0.0-alpha.1", "alpha", "2026-03-01T00:00:00Z", "alfa-3.jar", b"a3"),
                    version_json(base, "alfa-v2", "2.0.0-beta.1", "beta", "2026-02-01T00:00:00Z", "alfa-2.jar", b"a2"),
                    version_json(base, "alfa-v1", "1.0.0", "release", "2026-01-01T00:00:00Z", "alfa-1.jar", b"a1"),
                ])
                .to_string()
                .into_bytes(),
            ),
            _ => (404, b"{}".to_vec()),
        }
    });
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    manifiesto(&game, json!([entrada("alfa", "alfa-v1", "1.0.0", "alfa-1.jar", &sha1_hex(b"a1"))]));

    let ups = check_updates(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric").await.unwrap();
    assert!(ups.is_empty(), "la beta y la alpha más nuevas no son una actualización de una release: {:?}", ups.iter().map(|u| &u.latest.id).collect::<Vec<_>>());
    assert!(srv.pidio("/v2/project/alfa/version"));
}

#[tokio::test]
async fn check_updates_ofrece_la_release_aunque_haya_una_alpha_mas_nueva() {
    let srv = Servidor::arrancar(|base, target| {
        let path = target.split('?').next().unwrap_or("");
        match path {
            "/v2/project/alfa/version" => (
                200,
                json!([
                    version_json(base, "alfa-v4", "4.0.0-alpha.1", "alpha", "2026-04-01T00:00:00Z", "alfa-4.jar", b"a4"),
                    version_json(base, "alfa-v3", "3.0.0", "release", "2026-03-01T00:00:00Z", "alfa-3.jar", b"a3"),
                    version_json(base, "alfa-v1", "1.0.0", "release", "2026-01-01T00:00:00Z", "alfa-1.jar", b"a1"),
                ])
                .to_string()
                .into_bytes(),
            ),
            _ => (404, b"{}".to_vec()),
        }
    });
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    manifiesto(&game, json!([entrada("alfa", "alfa-v1", "1.0.0", "alfa-1.jar", &sha1_hex(b"a1"))]));

    let ups = check_updates(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric").await.unwrap();
    assert_eq!(ups.len(), 1);
    assert_eq!(ups[0].latest.id, "alfa-v3", "la release 3.0.0, no la alpha 4.0.0");
}

/// API con la 1.0.0 instalada y una 2.0.0 cuyo jar pide `fabricloader >=0.19.0`.
fn api_con_loader_nuevo(jar_nuevo: Vec<u8>) -> impl Fn(&str, &str) -> (u16, Vec<u8>) + Send + Sync + 'static {
    move |base, target| {
        let path = target.split('?').next().unwrap_or("");
        match path {
            "/v2/project/alfa/version" => (
                200,
                json!([
                    version_json(base, "alfa-v2", "2.0.0", "release", "2026-02-01T00:00:00Z", "alfa-2.0.0.jar", &jar_nuevo),
                    version_json(base, "alfa-v1", "1.0.0", "release", "2026-01-01T00:00:00Z", "alfa-1.0.0.jar", b"alfa1"),
                ])
                .to_string()
                .into_bytes(),
            ),
            "/files/alfa-2.0.0.jar" => (200, jar_nuevo.clone()),
            _ => (404, b"{}".to_vec()),
        }
    }
}

fn instalar_alfa_1(game: &Path) {
    escribir(game.join("mods/alfa-1.0.0.jar"), b"alfa1");
    manifiesto(game, json!([entrada("alfa", "alfa-v1", "1.0.0", "alfa-1.0.0.jar", &sha1_hex(b"alfa1"))]));
}

#[tokio::test]
async fn apply_updates_no_instala_un_mod_que_pide_un_loader_mas_nuevo() {
    let srv = Servidor::arrancar(api_con_loader_nuevo(fabric_jar("alfa", "2.0.0", json!({ "fabricloader": ">=0.19.0" }))));
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa_1(&game);

    let r = apply_updates_pinned(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", Some("0.18.4"), None, &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert!(r.updated.is_empty(), "{:?}", r.updated);
    assert_eq!(r.failed.len(), 1);
    let msg = &r.failed[0].message;
    assert!(msg.contains("0.19.0") && msg.contains("0.18.4") && msg.contains("Fabric Loader"), "{msg}");

    // La versión instalada sigue intacta y no queda el jar nuevo suelto en mods/.
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-1.0.0.jar".to_string()]);
    assert_eq!(fs::read(game.join("mods/alfa-1.0.0.jar")).unwrap(), b"alfa1");
    assert_eq!(kp_content::list_installed(&game).unwrap()[0].version_id, "alfa-v1");
}

#[tokio::test]
async fn apply_updates_instala_si_el_loader_alcanza_o_no_se_conoce() {
    for loader_version in [Some("0.19.2"), None] {
        let srv = Servidor::arrancar(api_con_loader_nuevo(fabric_jar("alfa", "2.0.0", json!({ "fabricloader": ">=0.19.0" }))));
        let tmp = TempDir::new().unwrap();
        let game = tmp.path().join("juego");
        instalar_alfa_1(&game);

        let r = apply_updates_pinned(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", loader_version, None, &NullSink, &CancelToken::new())
            .await
            .unwrap();
        assert!(r.failed.is_empty(), "{loader_version:?}: {:?}", r.failed.iter().map(|f| &f.message).collect::<Vec<_>>());
        assert_eq!(r.updated, vec!["alfa".to_string()]);
        assert_eq!(nombres(&game.join("mods")), vec!["alfa-2.0.0.jar".to_string()], "{loader_version:?}");
    }
}

#[tokio::test]
async fn apply_updates_sin_loader_se_comporta_como_antes() {
    // `apply_updates` (sin versión de loader) conserva su firma y su comportamiento.
    let srv = Servidor::arrancar(api_con_loader_nuevo(fabric_jar("alfa", "2.0.0", json!({ "fabricloader": ">=0.19.0" }))));
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa_1(&game);

    let r = apply_updates(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", None, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(r.updated, vec!["alfa".to_string()]);
}

// ---------------------------------------------------------------- replace_file_pinned (cambio de versión)

fn nuevo_archivo(base: &str, datos: &[u8]) -> NewFile {
    NewFile {
        url: format!("{base}/files/alfa-2.0.0.jar"),
        filename: "alfa-2.0.0.jar".into(),
        sha1: sha1_hex(datos),
        size: datos.len() as u64,
        version_id: "alfa-v2".into(),
        version_number: "2.0.0".into(),
    }
}

#[tokio::test]
async fn replace_file_pinned_rechaza_un_jar_que_pide_un_loader_mas_nuevo() {
    let jar = fabric_jar("alfa", "2.0.0", json!({ "fabricloader": ">=0.19.0" }));
    let jar_servido = jar.clone();
    let srv = Servidor::arrancar(move |_, target| if target.starts_with("/files/alfa-2.0.0.jar") { (200, jar_servido.clone()) } else { (404, b"{}".to_vec()) });
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa_1(&game);

    let pin = Some(LoaderPin { loader: "fabric", version: "0.18.4" });
    let err = replace_file_pinned(&descargador(), &game, "mod", "alfa-1.0.0.jar", nuevo_archivo(&srv.base, &jar), "modrinth", pin, &NullSink, &CancelToken::new())
        .await
        .unwrap_err();
    assert!(err.message.contains("alfa-2.0.0.jar") && err.message.contains("0.19.0") && err.message.contains("0.18.4"), "{}", err.message);
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-1.0.0.jar".to_string()], "el jar rechazado no queda suelto");
    assert_eq!(kp_content::list_installed(&game).unwrap()[0].version_id, "alfa-v1", "el manifiesto no cambia");
}

#[tokio::test]
async fn replace_file_pinned_sin_loader_o_con_loader_suficiente_instala() {
    let jar = fabric_jar("alfa", "2.0.0", json!({ "fabricloader": ">=0.19.0" }));
    for pin in [None, Some(LoaderPin { loader: "fabric", version: "0.19.1" })] {
        let jar_servido = jar.clone();
        let srv = Servidor::arrancar(move |_, target| if target.starts_with("/files/alfa-2.0.0.jar") { (200, jar_servido.clone()) } else { (404, b"{}".to_vec()) });
        let tmp = TempDir::new().unwrap();
        let game = tmp.path().join("juego");
        instalar_alfa_1(&game);

        replace_file_pinned(&descargador(), &game, "mod", "alfa-1.0.0.jar", nuevo_archivo(&srv.base, &jar), "modrinth", pin, &NullSink, &CancelToken::new())
            .await
            .unwrap();
        assert_eq!(nombres(&game.join("mods")), vec!["alfa-2.0.0.jar".to_string()]);
    }
    // `replace_file` (sin loader) se comporta como siempre: es la elección explícita del usuario.
    let jar_servido = jar.clone();
    let srv = Servidor::arrancar(move |_, target| if target.starts_with("/files/alfa-2.0.0.jar") { (200, jar_servido.clone()) } else { (404, b"{}".to_vec()) });
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa_1(&game);
    replace_file(&descargador(), &game, "mod", "alfa-1.0.0.jar", nuevo_archivo(&srv.base, &jar), "modrinth", &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-2.0.0.jar".to_string()]);
}
