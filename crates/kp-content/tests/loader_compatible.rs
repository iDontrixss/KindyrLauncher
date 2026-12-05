//! Un mod cuya última versión pide un Fabric/Quilt Loader más nuevo que el de la instancia no debe quedarse sin
//! actualizar ni romper el arranque. Hay dos salidas: subir el loader (lo decide `best_loader_upgrade` y lo hace el
//! núcleo) o instalar la versión más reciente del mod que sí funciona con el loader actual.
//!
//! Caso real: "Actualizar todo" no tocaba el loader, así que mods como MaLiLib o Sodium 0.8.x pedían `fabricloader
//! >=0.19` y la instancia seguía en 0.18.4: o no se actualizaban o el juego no arrancaba.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use kp_content::presence::{self, JarMeta};
use kp_content::update::{
    apply_updates_policy, apply_updates_pinned, candidates_in_channel, cf_candidates, install_first_compatible, loader_refusal_range, LoaderUpdate,
    MAX_COMPATIBLE_TRIES,
};
use kp_curseforge::CfFile;
use kp_download::Downloader;
use kp_modrinth::{ModrinthClient, Version, VersionFile};
use kp_types::{CancelToken, ErrorCode, KpError, NullSink};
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

fn fabric_jar(id: &str, version: &str, depends: Value) -> Vec<u8> {
    let meta = json!({ "schemaVersion": 1, "id": id, "version": version, "depends": depends }).to_string();
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zw.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
    zw.write_all(meta.as_bytes()).unwrap();
    zw.finish().unwrap().into_inner()
}

fn meta(id: &str, depends: &[(&str, &str)]) -> JarMeta {
    JarMeta { mod_id: Some(id.into()), depends: depends.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), ..Default::default() }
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

fn ids(lista: &[Version]) -> Vec<&str> {
    lista.iter().map(|v| v.id.as_str()).collect()
}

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

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------- candidatas (funciones puras)

#[test]
fn las_candidatas_son_las_posteriores_a_la_instalada_de_la_mas_nueva_a_la_mas_antigua() {
    let lista = vec![
        ver("v1", "release", "2026-01-01T00:00:00Z"),
        ver("v3-beta", "beta", "2026-03-01T00:00:00Z"),
        ver("v2", "release", "2026-02-01T00:00:00Z"),
        ver("v5-alpha", "alpha", "2026-05-01T00:00:00Z"),
        ver("v4", "release", "2026-04-01T00:00:00Z"),
    ];
    // Una release solo ve releases (la beta y la alpha no cuentan) y no la propia instalada.
    assert_eq!(ids(&candidates_in_channel(&lista, "v1")), vec!["v4", "v2"]);
    // Una beta ve betas y releases, nunca alphas.
    assert_eq!(ids(&candidates_in_channel(&lista, "v3-beta")), vec!["v4"]);
    // Ya está en la última: no hay nada.
    assert!(candidates_in_channel(&lista, "v4").is_empty());
}

#[test]
fn con_la_instalada_desconocida_solo_se_ofrece_la_ultima() {
    // No se sabe qué versiones son más nuevas que la instalada: bajar a una antigua sería un retroceso.
    let lista = vec![ver("v1", "release", "2026-01-01T00:00:00Z"), ver("v2", "release", "2026-02-01T00:00:00Z"), ver("v3", "release", "2026-03-01T00:00:00Z")];
    assert_eq!(ids(&candidates_in_channel(&lista, "")), vec!["v3"]);
    assert_eq!(ids(&candidates_in_channel(&lista, "otra-version")), vec!["v3"]);
}

#[test]
fn las_candidatas_sin_archivo_descargable_no_cuentan() {
    let mut sin_archivo = ver("v3", "release", "2026-03-01T00:00:00Z");
    sin_archivo.files.clear();
    let lista = vec![ver("v1", "release", "2026-01-01T00:00:00Z"), ver("v2", "release", "2026-02-01T00:00:00Z"), sin_archivo];
    assert_eq!(ids(&candidates_in_channel(&lista, "v1")), vec!["v2"]);
}

#[test]
fn curseforge_tiene_sus_candidatas_con_las_mismas_reglas() {
    let lista = vec![cf(1, 1, "2026-01-01"), cf(3, 2, "2026-03-01"), cf(2, 1, "2026-02-01"), cf(5, 3, "2026-05-01"), cf(4, 1, "2026-04-01")];
    let ids_cf = |l: Vec<&CfFile>| l.iter().map(|f| f.id).collect::<Vec<_>>();
    assert_eq!(ids_cf(cf_candidates(&lista, "1")), vec![4, 2]);
    assert_eq!(ids_cf(cf_candidates(&lista, "3")), vec![4]);
    assert_eq!(ids_cf(cf_candidates(&lista, "desconocido")), vec![4]);
    assert!(cf_candidates(&lista, "4").is_empty());
}

// ---------------------------------------------------------------- qué loader elegir (función pura)

#[test]
fn elige_el_loader_estable_mas_nuevo_que_cumple_lo_que_piden_los_mods() {
    let disponibles = strings(&["0.17.3", "0.18.4", "0.19.1", "0.19.2", "0.20.0"]);
    let necesita = strings(&[">=0.19.0"]);
    assert_eq!(presence::best_loader_upgrade("fabric", "0.18.4", &disponibles, &necesita, &[]), Some("0.20.0".into()));
}

#[test]
fn nunca_baja_el_loader_ni_elige_el_mismo() {
    let disponibles = strings(&["0.17.3", "0.18.4"]);
    // Aunque alguna versión cumpla el rango, si no es mayor que la actual no se toca.
    assert_eq!(presence::best_loader_upgrade("fabric", "0.18.4", &disponibles, &strings(&[">=0.17.0"]), &[]), None);
}

#[test]
fn si_ninguna_version_llega_a_lo_que_pide_el_mod_no_hay_loader() {
    let disponibles = strings(&["0.19.1", "0.19.2"]);
    assert_eq!(presence::best_loader_upgrade("fabric", "0.18.4", &disponibles, &strings(&[">=0.25.0"]), &[]), None);
}

#[test]
fn varios_mods_a_la_vez_el_loader_cumple_a_todos() {
    let disponibles = strings(&["0.19.0", "0.19.2", "0.21.0"]);
    // Uno pide >=0.19 y otro un tope: el loader más nuevo que sirve a los dos, no el más nuevo a secas.
    let necesita = strings(&[">=0.19.0", ">=0.18.0 <0.20.0"]);
    assert_eq!(presence::best_loader_upgrade("fabric", "0.18.4", &disponibles, &necesita, &[]), Some("0.19.2".into()));
}

#[test]
fn no_sube_el_loader_si_rompe_un_mod_que_hoy_funciona() {
    let disponibles = strings(&["0.19.0", "0.19.2", "0.20.0"]);
    let necesita = strings(&[">=0.19.0"]);
    // Este mod ya instalado declara un tope: con 0.20.0 dejaría de cargar.
    let con_tope = [meta("viejo", &[("fabricloader", ">=0.14.0 <0.20.0")])];
    assert_eq!(presence::best_loader_upgrade("fabric", "0.18.4", &disponibles, &necesita, &con_tope), Some("0.19.2".into()));
    // Si el tope no deja ninguna versión que cumpla lo necesario, no se sube nada (el mod se queda en una versión que sirva).
    let tope_bajo = [meta("viejo", &[("fabricloader", "<0.19.0")])];
    assert_eq!(presence::best_loader_upgrade("fabric", "0.18.4", &disponibles, &necesita, &tope_bajo), None);
}

#[test]
fn un_mod_que_ya_fallaba_con_el_loader_actual_no_impide_subirlo() {
    let disponibles = strings(&["0.19.2"]);
    // Pide >=0.30: ya no carga hoy, y tampoco cargaría después; no es una razón para dejar el loader como está.
    let ya_roto = [meta("exigente", &[("fabricloader", ">=0.30.0")])];
    assert_eq!(presence::best_loader_upgrade("fabric", "0.18.4", &disponibles, &strings(&[">=0.19.0"]), &ya_roto), Some("0.19.2".into()));
}

#[test]
fn una_version_de_loader_que_no_se_entiende_no_da_destino() {
    assert_eq!(presence::best_loader_upgrade("fabric", "rara", &strings(&["0.19.2"]), &strings(&[">=0.19.0"]), &[]), None);
}

#[test]
fn quilt_se_comprueba_contra_quilt_loader() {
    let disponibles = strings(&["0.25.0", "0.26.1"]);
    let jar_quilt = [meta("q", &[("quilt_loader", ">=0.25.0")])];
    // Un mod de Quilt que no pide más de lo que hay no impide el cambio; el destino sale de los rangos que se piden.
    assert_eq!(presence::best_loader_upgrade("quilt", "0.24.0", &disponibles, &strings(&[">=0.26.0"]), &jar_quilt), Some("0.26.1".into()));
}

// ---------------------------------------------------------------- install_first_compatible (con closures, sin red)

fn rechazo(rango: &str) -> KpError {
    KpError::new(ErrorCode::InstanceInvalid, "No se actualizó X: pide Fabric Loader.").with_detail(format!("loader-range:{rango}"))
}

async fn sin_loader(_rango: String) -> Result<Option<LoaderUpdate>, KpError> {
    Ok(None)
}

#[tokio::test]
async fn el_rango_del_rechazo_viaja_en_el_error() {
    assert_eq!(loader_refusal_range(&rechazo(">=0.19.0")), Some(">=0.19.0".into()));
    assert_eq!(loader_refusal_range(&KpError::new(ErrorCode::Io, "otra cosa")), None);
    assert_eq!(loader_refusal_range(&KpError::new(ErrorCode::Io, "x").with_detail("detalle")), None);
}

#[tokio::test]
async fn se_instala_la_primera_candidata_que_funciona() {
    let intentos = RefCell::new(Vec::new());
    let candidatas = ["v3", "v2", "v1"];
    let r = install_first_compatible(
        &candidatas,
        |c| {
            intentos.borrow_mut().push(c.to_string());
            let resultado = if *c == "v3" { Err(rechazo(">=0.19.0")) } else { Ok(c.to_string()) };
            async move { resultado }
        },
        sin_loader,
    )
    .await
    .unwrap();
    assert_eq!((r.index, r.value.as_str()), (1, "v2"), "la última pide un loader más nuevo: se queda la siguiente");
    assert_eq!(*intentos.borrow(), vec!["v3", "v2"], "no sigue probando cuando una funciona");
    assert!(r.loader_updated.is_none());
}

#[tokio::test]
async fn si_el_loader_se_sube_se_reintenta_la_ultima_version() {
    // El primer intento de la última se rechaza; tras subir el loader, el segundo funciona.
    let loader_subido = Cell::new(false);
    let rangos = RefCell::new(Vec::new());
    let candidatas = ["v3", "v2"];
    let r = install_first_compatible(
        &candidatas,
        |c| {
            let resultado = if *c == "v3" && !loader_subido.get() { Err(rechazo(">=0.19.0")) } else { Ok(c.to_string()) };
            async move { resultado }
        },
        |rango| {
            rangos.borrow_mut().push(rango);
            loader_subido.set(true);
            async { Ok(Some(LoaderUpdate { loader: "fabric".into(), from: "0.18.4".into(), to: "0.19.2".into() })) }
        },
    )
    .await
    .unwrap();
    assert_eq!((r.index, r.value.as_str()), (0, "v3"), "con el loader nuevo se instala la última, no una antigua");
    assert_eq!(r.loader_updated, Some(LoaderUpdate { loader: "fabric".into(), from: "0.18.4".into(), to: "0.19.2".into() }));
    assert_eq!(*rangos.borrow(), vec![">=0.19.0"], "se le pasa el rango que pide el jar");
}

#[tokio::test]
async fn si_subir_el_loader_no_alcanza_se_pasa_a_una_version_mas_antigua() {
    let loader_subido = Cell::new(false);
    let candidatas = ["v3", "v2"];
    let r = install_first_compatible(
        &candidatas,
        |c| {
            let resultado = if *c == "v3" { Err(rechazo(">=0.30.0")) } else { Ok(c.to_string()) };
            async move { resultado }
        },
        |_| {
            loader_subido.set(true);
            async { Ok(Some(LoaderUpdate { loader: "fabric".into(), from: "0.18.4".into(), to: "0.19.2".into() })) }
        },
    )
    .await
    .unwrap();
    assert!(loader_subido.get());
    assert_eq!((r.index, r.value.as_str()), (1, "v2"));
    // El loader se subió aunque la última no entrara: el informe lo conserva.
    assert!(r.loader_updated.is_some());
}

#[tokio::test]
async fn el_loader_solo_se_intenta_subir_por_la_ultima_version() {
    let llamadas = Cell::new(0);
    let candidatas = ["v3", "v2", "v1"];
    let _ = install_first_compatible(
        &candidatas,
        |_| async { Err::<(), _>(rechazo(">=0.19.0")) },
        |_| {
            llamadas.set(llamadas.get() + 1);
            async { Ok(None) }
        },
    )
    .await;
    assert_eq!(llamadas.get(), 1, "las versiones más antiguas no vuelven a intentar subir el loader");
}

#[tokio::test]
async fn si_ninguna_funciona_el_error_es_el_de_la_ultima_y_lo_explica() {
    let candidatas = ["v3", "v2", "v1"];
    let e = install_first_compatible(&candidatas, |_| async { Err::<(), _>(rechazo(">=0.19.0")) }, sin_loader).await.unwrap_err();
    assert_eq!(loader_refusal_range(&e), Some(">=0.19.0".into()), "el rango sigue disponible para quien llama");
    assert!(e.message.contains("2 versiones intermedias"), "{}", e.message);

    let e = install_first_compatible(&["v2", "v1"], |_| async { Err::<(), _>(rechazo(">=0.19.0")) }, sin_loader).await.unwrap_err();
    assert!(e.message.contains("La versión intermedia tampoco"), "{}", e.message);

    // Una sola candidata: no hay "intermedias" de las que hablar.
    let e = install_first_compatible(&["v2"], |_| async { Err::<(), _>(rechazo(">=0.19.0")) }, sin_loader).await.unwrap_err();
    assert!(!e.message.contains("intermedia"), "{}", e.message);
}

#[tokio::test]
async fn otro_error_termina_sin_probar_mas_versiones() {
    let intentos = Cell::new(0);
    let candidatas = ["v3", "v2", "v1"];
    let e = install_first_compatible(
        &candidatas,
        |_| {
            intentos.set(intentos.get() + 1);
            async { Err::<(), _>(KpError::new(ErrorCode::Offline, "sin red")) }
        },
        sin_loader,
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Offline);
    assert_eq!(intentos.get(), 1, "una caída de red no se arregla probando una versión más antigua");
}

#[tokio::test]
async fn un_fallo_al_subir_el_loader_se_propaga() {
    // `raise_loader` solo devuelve error por una cancelación: debe cortar la actualización.
    let e = install_first_compatible(&["v2"], |_| async { Err::<(), _>(rechazo(">=0.19.0")) }, |_| async { Err::<Option<LoaderUpdate>, _>(KpError::cancelled()) })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Cancelled);
}

// ---------------------------------------------------------------- servidor local que simula Modrinth

struct Servidor {
    base: String,
}

impl Servidor {
    fn arrancar(resp: impl Fn(&str, &str) -> (u16, Vec<u8>) + Send + Sync + 'static) -> Servidor {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (f, b) = (Arc::new(resp), base.clone());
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
                let (status, body) = f(&b, &target);
                let reason = if status == 200 { "OK" } else { "Not Found" };
                let head = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = sock.write_all(head.as_bytes());
                let _ = sock.write_all(&body);
            }
        });
        Servidor { base }
    }

    fn cliente(&self) -> ModrinthClient {
        ModrinthClient::with_base_url(format!("{}/v2", self.base))
    }
}

fn descargador() -> Downloader {
    Downloader::new(4).unwrap().with_retries(0)
}

fn version_json(base: &str, id: &str, numero: &str, fecha: &str, archivo: &str, datos: &[u8]) -> Value {
    json!({
        "id": id, "project_id": "alfa", "name": numero, "version_number": numero, "version_type": "release",
        "game_versions": ["1.21.1"], "loaders": ["fabric"], "date_published": fecha,
        "files": [{ "url": format!("{base}/files/{archivo}"), "filename": archivo, "primary": true,
                    "size": datos.len(), "hashes": { "sha1": sha1_hex(datos) } }],
        "dependencies": []
    })
}

/// Una versión de `alfa` con el jar y el rango de loader que pide.
struct Alfa {
    id: &'static str,
    numero: &'static str,
    fecha: &'static str,
    loader: &'static str,
}

/// API con `alfa` en varias versiones; cada jar pide el rango de `fabricloader` de su `Alfa`. Los jars se construyen
/// una sola vez: la lista y la descarga deben dar los mismos bytes (el sha1 de la lista se comprueba al descargar).
fn api_alfa(versiones: Vec<Alfa>) -> impl Fn(&str, &str) -> (u16, Vec<u8>) + Send + Sync + 'static {
    let con_jar: Vec<(Alfa, Vec<u8>)> = versiones
        .into_iter()
        .map(|a| {
            let jar = fabric_jar("alfa", a.numero, json!({ "fabricloader": a.loader }));
            (a, jar)
        })
        .collect();
    move |base, target| {
        let path = target.split('?').next().unwrap_or("");
        if path == "/v2/project/alfa/version" {
            let lista: Vec<Value> =
                con_jar.iter().map(|(a, jar)| version_json(base, a.id, a.numero, a.fecha, &format!("alfa-{}.jar", a.numero), jar)).collect();
            return (200, Value::Array(lista).to_string().into_bytes());
        }
        for (a, jar) in &con_jar {
            if path == format!("/files/alfa-{}.jar", a.numero) {
                return (200, jar.clone());
            }
        }
        (404, b"{}".to_vec())
    }
}

fn instalar_alfa(game: &Path, version_id: &str, numero: &str) {
    let jar = fabric_jar("alfa", numero, json!({ "fabricloader": ">=0.14.0" }));
    let nombre = format!("alfa-{numero}.jar");
    escribir(game.join("mods").join(&nombre), &jar);
    escribir(
        game.join("kindyr-content.json"),
        json!({"version": 1, "requires": {}, "mods": [{
            "projectId": "alfa", "title": "Alfa", "versionId": version_id, "versionNumber": numero,
            "filename": nombre, "sha1": sha1_hex(&jar), "requiredBy": null, "source": "modrinth", "kind": null
        }]})
        .to_string(),
    );
}

/// alfa 3.0 (pide >=0.19.0), 2.0 (pide >=0.18.0) y 1.0 instalada.
fn tres_versiones() -> Vec<Alfa> {
    vec![
        Alfa { id: "alfa-v3", numero: "3.0.0", fecha: "2026-03-01T00:00:00Z", loader: ">=0.19.0" },
        Alfa { id: "alfa-v2", numero: "2.0.0", fecha: "2026-02-01T00:00:00Z", loader: ">=0.18.0" },
        Alfa { id: "alfa-v1", numero: "1.0.0", fecha: "2026-01-01T00:00:00Z", loader: ">=0.14.0" },
    ]
}

#[tokio::test]
async fn actualizar_todo_deja_la_version_mas_nueva_que_funciona_con_el_loader() {
    let srv = Servidor::arrancar(api_alfa(tres_versiones()));
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa(&game, "alfa-v1", "1.0.0");

    let r = apply_updates_pinned(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", Some("0.18.4"), None, &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed.iter().map(|f| &f.message).collect::<Vec<_>>());
    assert_eq!(r.updated, vec!["alfa".to_string()]);
    assert_eq!(r.held_back, vec!["alfa".to_string()], "quedó en la 2.0.0, no en la última");
    // En disco y en el manifiesto está la 2.0.0; no sobran jars de la 3.0.0 ni de la 1.0.0.
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-2.0.0.jar".to_string()]);
    assert_eq!(kp_content::list_installed(&game).unwrap()[0].version_id, "alfa-v2");
}

#[tokio::test]
async fn con_el_loader_al_dia_se_instala_la_ultima_y_no_hay_nada_retenido() {
    let srv = Servidor::arrancar(api_alfa(tres_versiones()));
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa(&game, "alfa-v1", "1.0.0");

    let r = apply_updates_pinned(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", Some("0.19.2"), None, &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert_eq!(r.updated, vec!["alfa".to_string()]);
    assert!(r.held_back.is_empty() && r.failed.is_empty());
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-3.0.0.jar".to_string()]);
}

#[tokio::test]
async fn sin_versiones_de_respaldo_un_rechazo_por_loader_se_anota_con_su_rango() {
    // `fallbacks = false` es la primera pasada del núcleo: solo la última, y el rechazo trae el rango.
    let srv = Servidor::arrancar(api_alfa(tres_versiones()));
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa(&game, "alfa-v1", "1.0.0");

    let r = apply_updates_policy(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", Some("0.18.4"), None, false, &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert!(r.updated.is_empty() && r.held_back.is_empty());
    assert_eq!(r.failed.len(), 1);
    assert_eq!(r.failed[0].loader_range.as_deref(), Some(">=0.19.0"));
    assert!(r.failed[0].message.contains("0.19.0") && r.failed[0].message.contains("0.18.4"), "{}", r.failed[0].message);
    // Lo instalado sigue intacto y no queda el jar rechazado suelto.
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-1.0.0.jar".to_string()]);
    assert_eq!(kp_content::list_installed(&game).unwrap()[0].version_id, "alfa-v1");
}

#[tokio::test]
async fn si_ninguna_version_nueva_funciona_el_mod_se_queda_como_estaba() {
    let versiones = vec![
        Alfa { id: "alfa-v3", numero: "3.0.0", fecha: "2026-03-01T00:00:00Z", loader: ">=0.20.0" },
        Alfa { id: "alfa-v2", numero: "2.0.0", fecha: "2026-02-01T00:00:00Z", loader: ">=0.19.0" },
        Alfa { id: "alfa-v1", numero: "1.0.0", fecha: "2026-01-01T00:00:00Z", loader: ">=0.14.0" },
    ];
    let srv = Servidor::arrancar(api_alfa(versiones));
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa(&game, "alfa-v1", "1.0.0");

    let r = apply_updates_pinned(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", Some("0.18.4"), None, &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert!(r.updated.is_empty() && r.held_back.is_empty());
    assert_eq!(r.failed.len(), 1);
    // El motivo es el de la última versión y dice que la intermedia tampoco sirve.
    assert!(r.failed[0].message.contains("0.20.0") && r.failed[0].message.contains("intermedia"), "{}", r.failed[0].message);
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-1.0.0.jar".to_string()]);
    assert_eq!(kp_content::list_installed(&game).unwrap()[0].version_id, "alfa-v1");
}

#[tokio::test]
async fn solo_se_prueban_unas_pocas_versiones_para_no_descargar_de_mas() {
    // Siete versiones nuevas y ninguna funciona: se descargan como mucho `MAX_COMPATIBLE_TRIES`.
    let mut versiones = vec![Alfa { id: "alfa-v1", numero: "1.0.0", fecha: "2026-01-01T00:00:00Z", loader: ">=0.14.0" }];
    let nuevas: [(&'static str, &'static str, &'static str); 7] = [
        ("alfa-v8", "8.0.0", "2026-08-01T00:00:00Z"),
        ("alfa-v7", "7.0.0", "2026-07-01T00:00:00Z"),
        ("alfa-v6", "6.0.0", "2026-06-01T00:00:00Z"),
        ("alfa-v5", "5.0.0", "2026-05-01T00:00:00Z"),
        ("alfa-v4", "4.0.0", "2026-04-01T00:00:00Z"),
        ("alfa-v3", "3.0.0", "2026-03-01T00:00:00Z"),
        ("alfa-v2", "2.0.0", "2026-02-01T00:00:00Z"),
    ];
    for (id, numero, fecha) in nuevas {
        versiones.push(Alfa { id, numero, fecha, loader: ">=0.30.0" });
    }
    let pedidas: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let registro = pedidas.clone();
    let api = api_alfa(versiones);
    let srv = Servidor::arrancar(move |base, target| {
        registro.lock().unwrap().push(target.to_string());
        api(base, target)
    });
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa(&game, "alfa-v1", "1.0.0");

    let r = apply_updates_pinned(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", Some("0.18.4"), None, &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert_eq!(r.failed.len(), 1);
    let descargas = pedidas.lock().unwrap().iter().filter(|t| t.starts_with("/files/")).count();
    assert_eq!(descargas, MAX_COMPATIBLE_TRIES, "se descargaron {descargas} jars");
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-1.0.0.jar".to_string()]);
}

#[tokio::test]
async fn sin_version_de_loader_conocida_no_se_comprueba_nada_y_se_instala_la_ultima() {
    let srv = Servidor::arrancar(api_alfa(tres_versiones()));
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    instalar_alfa(&game, "alfa-v1", "1.0.0");

    let r = apply_updates_pinned(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", None, None, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(r.updated, vec!["alfa".to_string()]);
    assert!(r.held_back.is_empty());
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-3.0.0.jar".to_string()]);
}

#[test]
fn los_mods_instalados_se_leen_sin_los_desactivados() {
    let dir = TempDir::new().unwrap();
    let mods = dir.path().join("mods");
    escribir(mods.join("activo.jar"), fabric_jar("activo", "1.0", json!({ "fabricloader": ">=0.14.0" })));
    escribir(mods.join("apagado.jar.disabled"), fabric_jar("apagado", "1.0", json!({ "fabricloader": ">=0.14.0" })));
    escribir(mods.join("roto.jar"), b"no es un zip");
    let metas = presence::installed_jar_metas(&mods);
    let ids: Vec<_> = metas.iter().filter_map(|m| m.mod_id.as_deref()).collect();
    assert_eq!(ids, vec!["activo"], "un jar desactivado no carga y uno ilegible no tiene metadatos");
    // Sin carpeta: vacío, sin error.
    assert!(presence::installed_jar_metas(&dir.path().join("no-existe")).is_empty());
}
