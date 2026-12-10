//! "Actualizar todo" y un mod que pide un Fabric Loader más nuevo que el de la instancia.
//!
//! Dos salidas, en este orden: (1) subir el loader (misma versión de Minecraft, solo versiones estables) y dejar el mod
//! en su última versión; (2) si no se puede, dejar el mod en la última versión que sí funciona con el loader actual.
//! Contra un servidor local en 127.0.0.1 que simula Modrinth y `meta.fabricmc.net`.

use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use kp_core::kp_instance::Loader;
use kp_core::kp_modrinth::ModrinthClient;
use kp_core::kp_types::{CancelToken, NullSink};
use kp_core::Core;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

const MC: &str = "1.21.1";

fn sha1_hex(datos: &[u8]) -> String {
    hex::encode(Sha1::digest(datos))
}

fn jar(id: &str, version: &str, depends: Value) -> Vec<u8> {
    let meta = json!({ "schemaVersion": 1, "id": id, "version": version, "depends": depends }).to_string();
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zw.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
    zw.write_all(meta.as_bytes()).unwrap();
    zw.finish().unwrap().into_inner()
}

/// Una versión de `alfa` y el rango de `fabricloader` que pide su jar.
struct Alfa {
    id: &'static str,
    numero: &'static str,
    fecha: &'static str,
    loader: &'static str,
}

/// Versiones de Fabric Loader para `MC`, de la más nueva a la más antigua (como las lista la API).
const LOADERS: [(&str, bool); 5] = [("0.21.0-beta.1", false), ("0.19.2", true), ("0.19.1", true), ("0.18.4", true), ("0.17.3", true)];

fn perfil(loader: &str) -> Value {
    json!({
        "id": format!("fabric-loader-{loader}-{MC}"),
        "inheritsFrom": MC,
        "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
        "libraries": [{ "name": format!("net.fabricmc:fabric-loader:{loader}"), "url": "https://maven.fabricmc.net/" }],
    })
}

/// Servidor con `alfa` en `versiones`, y los metadatos de Fabric Loader.
fn servidor(versiones: Vec<Alfa>) -> String {
    // Los jars se construyen una vez: la lista y la descarga deben dar los mismos bytes (se verifica el sha1).
    let con_jar: Arc<Vec<(Alfa, Vec<u8>)>> = Arc::new(
        versiones
            .into_iter()
            .map(|a| {
                let j = jar("alfa", a.numero, json!({ "fabricloader": a.loader }));
                (a, j)
            })
            .collect(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let b = base.clone();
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
            let path = target.split('?').next().unwrap_or("").to_string();
            let (status, body): (u16, Vec<u8>) = if path == "/v2/project/alfa/version" {
                let lista: Vec<Value> = con_jar
                    .iter()
                    .map(|(a, j)| {
                        json!({
                            "id": a.id, "project_id": "alfa", "name": a.numero, "version_number": a.numero, "version_type": "release",
                            "game_versions": [MC], "loaders": ["fabric"], "date_published": a.fecha,
                            "files": [{ "url": format!("{b}/files/alfa-{}.jar", a.numero), "filename": format!("alfa-{}.jar", a.numero),
                                        "primary": true, "size": j.len(), "hashes": { "sha1": sha1_hex(j) } }],
                            "dependencies": []
                        })
                    })
                    .collect();
                (200, Value::Array(lista).to_string().into_bytes())
            } else if path == format!("/v2/versions/loader/{MC}") {
                let lista: Vec<Value> = LOADERS.iter().map(|(v, stable)| json!({ "loader": { "version": v, "stable": stable } })).collect();
                (200, Value::Array(lista).to_string().into_bytes())
            } else if let Some(loader) = path.strip_prefix(&format!("/v2/versions/loader/{MC}/")).and_then(|r| r.strip_suffix("/profile/json")) {
                (200, perfil(loader).to_string().into_bytes())
            } else if let Some((_, j)) = con_jar.iter().find(|(a, _)| path == format!("/files/alfa-{}.jar", a.numero)) {
                (200, j.clone())
            } else {
                (404, b"{}".to_vec())
            };
            let reason = if status == 200 { "OK" } else { "Not Found" };
            let head = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = sock.write_all(head.as_bytes());
            let _ = sock.write_all(&body);
        }
    });
    base
}

fn escribir(p: &Path, datos: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, datos).unwrap();
}

fn nombres(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v
}

struct Escenario {
    _tmp: tempfile::TempDir,
    core: Core,
    id: String,
}

impl Escenario {
    fn game(&self) -> std::path::PathBuf {
        self.core.instances.game_dir(&self.id).unwrap()
    }

    fn loader_version(&self) -> String {
        self.core.instances.get(&self.id).unwrap().loader_version.unwrap_or_default()
    }
}

/// Instancia de Fabric 0.18.4 con `alfa` 1.0.0 instalada. `extra` son mods ya instalados (id, rango de loader).
fn escenario(versiones: Vec<Alfa>, extra: &[(&str, &str)]) -> Escenario {
    let base = servidor(versiones);
    let tmp = tempfile::tempdir().unwrap();
    let mut core = Core::new(tmp.path().join("data"), None, 1).unwrap();
    core.modrinth = ModrinthClient::with_base_url(format!("{base}/v2"));
    core.loader_meta_base = Some(base);
    let id = core.instances.create("t", MC, Loader::Fabric, Some("0.18.4"), &format!("fabric-loader-0.18.4-{MC}"), 1024).unwrap().id;
    let game = core.instances.game_dir(&id).unwrap();
    let alfa1 = jar("alfa", "1.0.0", json!({ "fabricloader": ">=0.14.0" }));
    escribir(&game.join("mods/alfa-1.0.0.jar"), &alfa1);
    let mods = vec![json!({
        "projectId": "alfa", "title": "Alfa", "versionId": "alfa-v1", "versionNumber": "1.0.0",
        "filename": "alfa-1.0.0.jar", "sha1": sha1_hex(&alfa1), "requiredBy": null, "source": "modrinth", "kind": null
    })];
    // Mods que ya funcionan y no tienen actualización: solo cuentan para saber qué loader los rompe.
    for (nombre, rango) in extra {
        escribir(&game.join(format!("mods/{nombre}.jar")), &jar(nombre, "1.0.0", json!({ "fabricloader": rango })));
    }
    std::fs::write(game.join("kindyr-content.json"), json!({ "version": 1, "requires": {}, "mods": mods }).to_string()).unwrap();
    Escenario { _tmp: tmp, core, id }
}

/// alfa 3.0.0 pide `>=0.19.0`; la 2.0.0 `>=0.18.0`; la 1.0.0 está instalada.
fn versiones_normales() -> Vec<Alfa> {
    vec![
        Alfa { id: "alfa-v3", numero: "3.0.0", fecha: "2026-03-01T00:00:00Z", loader: ">=0.19.0" },
        Alfa { id: "alfa-v2", numero: "2.0.0", fecha: "2026-02-01T00:00:00Z", loader: ">=0.18.0" },
        Alfa { id: "alfa-v1", numero: "1.0.0", fecha: "2026-01-01T00:00:00Z", loader: ">=0.14.0" },
    ]
}

fn manifiesto_version(e: &Escenario) -> String {
    kp_core::kp_content::list_installed(&e.game()).unwrap()[0].version_id.clone()
}

#[tokio::test]
async fn actualizar_todo_sube_el_loader_y_deja_el_mod_en_su_ultima_version() {
    let e = escenario(versiones_normales(), &[]);
    let r = e.core.mods_apply_updates_auto(&e.id, None, true, &NullSink, &CancelToken::new()).await.unwrap();

    assert!(r.failed.is_empty(), "{:?}", r.failed.iter().map(|f| &f.message).collect::<Vec<_>>());
    assert_eq!(r.updated, vec!["alfa".to_string()]);
    assert!(r.held_back.is_empty(), "con el loader al día no queda nada retenido");
    let subido = r.loader_updated.expect("el loader debía subir");
    assert_eq!((subido.loader.as_str(), subido.from.as_str(), subido.to.as_str()), ("fabric", "0.18.4", "0.19.2"));
    // Estable más nueva (0.19.2), no la beta 0.21.0-beta.1.
    assert_eq!(e.loader_version(), "0.19.2");
    let instancia = e.core.instances.get(&e.id).unwrap();
    assert_eq!(instancia.mc_version, MC, "la versión de Minecraft no cambia");
    assert_eq!(instancia.version_id, format!("fabric-loader-0.19.2-{MC}"));
    assert_eq!(nombres(&e.game().join("mods")), vec!["alfa-3.0.0.jar".to_string()]);
    assert_eq!(manifiesto_version(&e), "alfa-v3");
}

#[tokio::test]
async fn con_el_juego_abierto_el_loader_no_se_toca_y_el_mod_queda_en_una_version_compatible() {
    let e = escenario(versiones_normales(), &[]);
    let r = e.core.mods_apply_updates_auto(&e.id, None, false, &NullSink, &CancelToken::new()).await.unwrap();

    assert!(r.failed.is_empty(), "{:?}", r.failed.iter().map(|f| &f.message).collect::<Vec<_>>());
    assert_eq!(r.updated, vec!["alfa".to_string()]);
    assert_eq!(r.held_back, vec!["alfa".to_string()], "quedó en la 2.0.0, que sí funciona con 0.18.4");
    assert!(r.loader_updated.is_none());
    assert_eq!(e.loader_version(), "0.18.4");
    assert_eq!(nombres(&e.game().join("mods")), vec!["alfa-2.0.0.jar".to_string()]);
    assert_eq!(manifiesto_version(&e), "alfa-v2");
}

#[tokio::test]
async fn el_camino_de_siempre_sin_loader_nuevo_no_cambia() {
    // `mods_apply_updates` (sin `_auto`) no sube el loader: instala la versión compatible más reciente.
    let e = escenario(versiones_normales(), &[]);
    let r = e.core.mods_apply_updates(&e.id, None, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(r.held_back, vec!["alfa".to_string()]);
    assert_eq!(e.loader_version(), "0.18.4");
}

#[tokio::test]
async fn si_ningun_loader_estable_llega_se_cae_a_una_version_antigua_y_no_se_toca_el_loader() {
    let versiones = vec![
        Alfa { id: "alfa-v3", numero: "3.0.0", fecha: "2026-03-01T00:00:00Z", loader: ">=0.25.0" },
        Alfa { id: "alfa-v2", numero: "2.0.0", fecha: "2026-02-01T00:00:00Z", loader: ">=0.18.0" },
        Alfa { id: "alfa-v1", numero: "1.0.0", fecha: "2026-01-01T00:00:00Z", loader: ">=0.14.0" },
    ];
    let e = escenario(versiones, &[]);
    let r = e.core.mods_apply_updates_auto(&e.id, None, true, &NullSink, &CancelToken::new()).await.unwrap();

    assert!(r.loader_updated.is_none(), "ningún loader estable llega a 0.25: no se sube a uno que no sirve");
    assert_eq!(e.loader_version(), "0.18.4");
    assert_eq!(r.held_back, vec!["alfa".to_string()]);
    assert_eq!(manifiesto_version(&e), "alfa-v2");
}

#[tokio::test]
async fn no_se_sube_el_loader_si_rompe_un_mod_que_hoy_funciona() {
    // `viejo` declara un tope (`<0.19.0`): con 0.19.2 dejaría de cargar. Más vale quedarse en una versión de alfa
    // que funcione que romper `viejo`.
    let e = escenario(versiones_normales(), &[("viejo", ">=0.14.0 <0.19.0")]);
    let r = e.core.mods_apply_updates_auto(&e.id, None, true, &NullSink, &CancelToken::new()).await.unwrap();

    assert!(r.loader_updated.is_none());
    assert_eq!(e.loader_version(), "0.18.4");
    assert_eq!(r.held_back, vec!["alfa".to_string()]);
    assert_eq!(manifiesto_version(&e), "alfa-v2");
    assert!(e.game().join("mods/viejo.jar").is_file(), "el otro mod no se toca");
}

#[tokio::test]
async fn si_ninguna_version_del_mod_funciona_queda_como_estaba_y_dice_por_que() {
    let versiones = vec![
        Alfa { id: "alfa-v3", numero: "3.0.0", fecha: "2026-03-01T00:00:00Z", loader: ">=0.30.0" },
        Alfa { id: "alfa-v2", numero: "2.0.0", fecha: "2026-02-01T00:00:00Z", loader: ">=0.25.0" },
        Alfa { id: "alfa-v1", numero: "1.0.0", fecha: "2026-01-01T00:00:00Z", loader: ">=0.14.0" },
    ];
    let e = escenario(versiones, &[]);
    let r = e.core.mods_apply_updates_auto(&e.id, None, true, &NullSink, &CancelToken::new()).await.unwrap();

    assert!(r.updated.is_empty() && r.held_back.is_empty() && r.loader_updated.is_none());
    assert_eq!(r.failed.len(), 1);
    assert!(r.failed[0].message.contains("0.30.0") && r.failed[0].message.contains("0.18.4"), "{}", r.failed[0].message);
    assert_eq!(nombres(&e.game().join("mods")), vec!["alfa-1.0.0.jar".to_string()]);
    assert_eq!(manifiesto_version(&e), "alfa-v1");
}

#[tokio::test]
async fn sin_nada_que_actualizar_no_se_toca_el_loader() {
    // El loader solo se sube si un mod lo necesita, no por cada "Actualizar todo".
    let versiones = vec![Alfa { id: "alfa-v1", numero: "1.0.0", fecha: "2026-01-01T00:00:00Z", loader: ">=0.14.0" }];
    let e = escenario(versiones, &[]);
    let r = e.core.mods_apply_updates_auto(&e.id, None, true, &NullSink, &CancelToken::new()).await.unwrap();
    assert!(r.updated.is_empty() && r.failed.is_empty() && r.loader_updated.is_none());
    assert_eq!(e.loader_version(), "0.18.4");
}

#[tokio::test]
async fn un_mod_sin_problema_de_loader_se_actualiza_sin_tocar_el_loader() {
    let versiones = vec![
        Alfa { id: "alfa-v2", numero: "2.0.0", fecha: "2026-02-01T00:00:00Z", loader: ">=0.18.0" },
        Alfa { id: "alfa-v1", numero: "1.0.0", fecha: "2026-01-01T00:00:00Z", loader: ">=0.14.0" },
    ];
    let e = escenario(versiones, &[]);
    let r = e.core.mods_apply_updates_auto(&e.id, None, true, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(r.updated, vec!["alfa".to_string()]);
    assert!(r.held_back.is_empty() && r.loader_updated.is_none());
    assert_eq!(e.loader_version(), "0.18.4", "el loader no sube si ningún mod lo pide");
}

#[tokio::test]
async fn un_informe_serializa_el_loader_subido_para_la_interfaz() {
    let e = escenario(versiones_normales(), &[]);
    let r = e.core.mods_apply_updates_auto(&e.id, None, true, &NullSink, &CancelToken::new()).await.unwrap();
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(v["loaderUpdated"], json!({ "loader": "fabric", "from": "0.18.4", "to": "0.19.2" }));
    assert_eq!(v["updated"], json!(["alfa"]));
    // Lo que no aplica no ensucia el JSON.
    assert!(v.get("heldBack").is_none());
}

// ------------------------------------------------------------------ revisar lo ya instalado (sin actualizaciones)

/// `alfa` está al día y un mod ya instalado pide un loader más nuevo: "Actualizar todo" no tenía nada que actualizar,
/// decía "Todo está actualizado" y el juego abortaba con "Incompatible mods found!".
fn al_dia(extra: &[(&str, &str)]) -> Escenario {
    escenario(vec![Alfa { id: "alfa-v1", numero: "1.0.0", fecha: "2026-01-01T00:00:00Z", loader: ">=0.14.0" }], extra)
}

#[tokio::test]
async fn revisar_los_mods_sube_el_loader_aunque_no_haya_actualizaciones() {
    let e = al_dia(&[("beta", ">=0.19.1"), ("gamma", ">=0.19.2")]);
    let r = e.core.instance_fix_mods(&e.id, true, &NullSink, &CancelToken::new()).await.unwrap();
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert_eq!(e.loader_version(), "0.19.2");
    let instancia = e.core.instances.get(&e.id).unwrap();
    assert_eq!(instancia.version_id, format!("fabric-loader-0.19.2-{MC}"));
    assert_eq!(instancia.mc_version, MC);
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(v["loaderUpdated"], json!({ "loader": "fabric", "from": "0.18.4", "to": "0.19.2" }));
    assert_eq!(v["problems"], json!([]));
}

#[tokio::test]
async fn revisar_sin_permiso_para_cambiar_el_loader_solo_informa() {
    let e = al_dia(&[("beta", ">=0.19.0")]);
    let r = e.core.instance_fix_mods(&e.id, false, &NullSink, &CancelToken::new()).await.unwrap();
    assert!(r.loader_updated.is_none());
    assert_eq!(e.loader_version(), "0.18.4");
    assert_eq!(r.problems.len(), 1, "{:?}", r.problems);
    assert!(r.problems[0].contains("beta.jar") && r.problems[0].contains(">=0.19.0"), "{:?}", r.problems);
}

#[tokio::test]
async fn un_mod_que_pide_un_loader_que_no_existe_no_impide_arreglar_los_demas() {
    let e = al_dia(&[("beta", ">=0.19.0"), ("imposible", ">=0.99.0")]);
    let r = e.core.instance_fix_mods(&e.id, true, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(e.loader_version(), "0.19.2");
    assert_eq!(r.problems.len(), 1, "{:?}", r.problems);
    assert!(r.problems[0].contains("imposible.jar"), "{:?}", r.problems);
}

#[tokio::test]
async fn una_instancia_sana_se_revisa_sin_cambiar_nada() {
    let e = al_dia(&[("beta", ">=0.18.0")]);
    let r = e.core.instance_fix_mods(&e.id, true, &NullSink, &CancelToken::new()).await.unwrap();
    assert!(r.loader_updated.is_none() && r.problems.is_empty());
    assert_eq!(e.loader_version(), "0.18.4");
}
