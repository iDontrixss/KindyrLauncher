//! Cobertura de `replace_file` (cambio de versión), `install_single` (instalación de un archivo) y
//! `check_updates` / `apply_updates` (actualizaciones de mods). Contra un servidor HTTP local en 127.0.0.1
//! que simula la API de Modrinth. Sin red externa: las URL no locales se rechazan antes de conectar.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use kp_content::list_installed;
use kp_content::replace::{replace_file, NewFile};
use kp_content::single::{install_single, SingleEntry, SingleFile};
use kp_content::update::{apply_updates, check_updates};
use kp_download::Downloader;
use kp_modrinth::ModrinthClient;
use kp_types::{CancelToken, ErrorCode, NullSink};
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

/// Nombres de los archivos de una carpeta, ordenados (vacío si no existe).
fn nombres(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = match fs::read_dir(dir) {
        Ok(rd) => rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect(),
        Err(_) => Vec::new(),
    };
    v.sort();
    v
}

/// Escribe el manifiesto de mods (`kindyr-content.json`) con las entradas dadas.
fn manifiesto(game: &Path, mods: Value) {
    escribir(game.join("kindyr-content.json"), json!({"version": 1, "mods": mods, "requires": {}}).to_string());
}

fn entrada(proyecto: &str, titulo: &str, version_id: &str, numero: &str, filename: &str, sha1: &str, fuente: &str, kind: Option<&str>) -> Value {
    json!({
        "projectId": proyecto, "title": titulo, "versionId": version_id, "versionNumber": numero,
        "filename": filename, "sha1": sha1, "requiredBy": null, "source": fuente, "kind": kind
    })
}

/// Versión con la forma de la API de Modrinth. `archivo` = (nombre, contenido); sin él no tiene archivos.
fn version(base: &str, id: &str, proyecto: &str, numero: &str, fecha: &str, archivo: Option<(&str, &[u8])>) -> Value {
    let files = match archivo {
        Some((nombre, datos)) => json!([{
            "url": format!("{base}/files/{nombre}"), "filename": nombre, "primary": true,
            "size": datos.len(), "hashes": { "sha1": sha1_hex(datos) }
        }]),
        None => json!([]),
    };
    json!({
        "id": id, "project_id": proyecto, "name": numero, "version_number": numero, "version_type": "release",
        "game_versions": ["1.21.1"], "loaders": ["fabric"], "date_published": fecha,
        "files": files, "dependencies": []
    })
}

/// Servidor HTTP mínimo en 127.0.0.1 (puerto efímero). `resp(base, ruta_con_query)` devuelve (estado, cuerpo).
/// Guarda las rutas pedidas para comprobar qué se consultó y qué se descargó.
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

/// Respuesta de la API falsa para alfa (3 versiones), beta (al día) y los archivos de alfa 2.0.0 y beta.
fn api_falsa(base: &str, target: &str) -> (u16, Vec<u8>) {
    let path = target.split('?').next().unwrap_or("");
    let cuerpo = |v: Value| (200u16, v.to_string().into_bytes());
    match path {
        // alfa: la 3.0.0 es la más nueva pero no tiene archivo; la 2.0.0 es la que cuenta.
        "/v2/project/alfa/version" => cuerpo(json!([
            version(base, "alfa-v3", "alfa", "3.0.0", "2026-03-01T00:00:00Z", None),
            version(base, "alfa-v2", "alfa", "2.0.0", "2026-01-01T00:00:00Z", Some(("alfa-2.0.0.jar", b"alfa2-nuevo"))),
            version(base, "alfa-v1", "alfa", "1.0.0", "2025-01-01T00:00:00Z", Some(("alfa-1.0.0.jar", b"alfa1")))
        ])),
        "/v2/project/beta/version" => cuerpo(json!([
            version(base, "beta-v1", "beta", "1.0.0", "2025-06-01T00:00:00Z", Some(("beta-1.0.0.jar", b"beta1")))
        ])),
        "/files/alfa-2.0.0.jar" => (200, b"alfa2-nuevo".to_vec()),
        _ => (404, b"{}".to_vec()),
    }
}

// ---------------------------------------------------------------- check_updates / apply_updates

#[tokio::test]
async fn check_updates_elige_la_version_mas_nueva_con_archivo_y_omite_lo_que_no_aplica() {
    let srv = Servidor::arrancar(api_falsa);
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    manifiesto(
        &game,
        json!([
            entrada("alfa", "Alfa", "alfa-v1", "1.0.0", "alfa-1.0.0.jar", &sha1_hex(b"alfa1"), "modrinth", None),
            entrada("beta", "Beta", "beta-v1", "1.0.0", "beta-1.0.0.jar", &sha1_hex(b"beta1"), "modrinth", None),
            entrada("retirado", "Retirado", "ret-v1", "1.0.0", "ret.jar", "00", "modrinth", None),
            entrada("gamma", "Gamma CF", "gamma-v1", "1.0.0", "gamma.jar", "00", "curseforge", None),
            entrada("tex", "Textura", "tex-v1", "1.0.0", "tex.zip", "00", "modrinth", Some("resourcepack"))
        ]),
    );

    let ups = check_updates(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric").await.unwrap();
    let ids: Vec<&str> = ups.iter().map(|u| u.project_id.as_str()).collect();
    assert_eq!(ids, vec!["alfa"], "solo alfa tiene una versión nueva con archivo");
    assert_eq!(ups[0].installed_version_id, "alfa-v1");
    assert_eq!(ups[0].latest.id, "alfa-v2", "la 3.0.0 no tiene archivo y no se elige");

    assert!(srv.pidio("/v2/project/alfa/version?"));
    assert!(srv.pidio("game_versions="), "se filtra por versión de Minecraft");
    assert!(srv.pidio("loaders="), "se filtra por loader real");
    assert!(srv.pidio("/v2/project/beta/version"), "beta se consulta");
    assert!(srv.pidio("/v2/project/retirado/version"), "un proyecto retirado se consulta y se omite");
    assert!(!srv.pidio("gamma"), "los de CurseForge no se consultan en Modrinth");
    assert!(!srv.pidio("/v2/project/tex"), "solo mods se comprueban");
}

#[tokio::test]
async fn apply_updates_actualiza_desde_servidor_local_loopback() {
    // `apply_updates` usa la misma política que el resto de descargas (`is_secure_download_url`): https, o http
    // solo a loopback (servidor de pruebas). Camino feliz: baja la 2.0.0, verifica el sha1, registra y borra la 1.0.0.
    let srv = Servidor::arrancar(api_falsa);
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    escribir(game.join("mods/alfa-1.0.0.jar"), b"alfa1");
    manifiesto(&game, json!([entrada("alfa", "Alfa", "alfa-v1", "1.0.0", "alfa-1.0.0.jar", &sha1_hex(b"alfa1"), "modrinth", None)]));

    let report = apply_updates(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", None, &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert!(report.failed.is_empty(), "{:?}", report.failed.iter().map(|f| &f.message).collect::<Vec<_>>());
    assert_eq!(report.updated.len(), 1);
    assert!(srv.pidio("/files/alfa-2.0.0.jar"));
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-2.0.0.jar".to_string()]);
    assert_eq!(fs::read(game.join("mods/alfa-2.0.0.jar")).unwrap(), b"alfa2-nuevo");
    assert_eq!(list_installed(&game).unwrap()[0].version_id, "alfa-v2");
}

#[tokio::test]
async fn apply_updates_respeta_el_filtro_y_la_cancelacion() {
    let srv = Servidor::arrancar(api_falsa);
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    escribir(game.join("mods/alfa-1.0.0.jar"), b"alfa1");
    manifiesto(&game, json!([entrada("alfa", "Alfa", "alfa-v1", "1.0.0", "alfa-1.0.0.jar", &sha1_hex(b"alfa1"), "modrinth", None)]));

    // Filtro: solo se actualizan los ids pedidos; "otro" no hay, así que no se intenta nada con alfa.
    let solo = vec!["otro".to_string()];
    let r = apply_updates(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", Some(&solo), &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert!(r.updated.is_empty() && r.failed.is_empty());

    // Cancelado antes de aplicar: error de cancelación, sin descargas.
    let cancel = CancelToken::new();
    cancel.cancel();
    let err = apply_updates(&srv.cliente(), &descargador(), &game, "1.21.1", "fabric", None, &NullSink, &cancel)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert!(!srv.pidio("/files/"));
}

// ---------------------------------------------------------------- replace_file

#[tokio::test]
async fn replace_file_descarga_verifica_y_deja_una_sola_version() {
    let srv = Servidor::arrancar(api_falsa);
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    escribir(game.join("mods/alfa-1.0.0.jar"), b"alfa1");
    manifiesto(&game, json!([entrada("alfa", "Alfa", "alfa-v1", "1.0.0", "alfa-1.0.0.jar", &sha1_hex(b"alfa1"), "modrinth", None)]));

    let new = NewFile {
        url: format!("{}/files/alfa-2.0.0.jar", srv.base),
        filename: "alfa-2.0.0.jar".into(),
        sha1: sha1_hex(b"alfa2-nuevo"),
        size: b"alfa2-nuevo".len() as u64,
        version_id: "alfa-v2".into(),
        version_number: "2.0.0".into(),
    };
    let e = replace_file(&descargador(), &game, "mod", "alfa-1.0.0.jar", new, "modrinth", &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert_eq!(e.version_id, "alfa-v2");
    assert_eq!(e.filename, "alfa-2.0.0.jar");
    assert_eq!(e.sha1, sha1_hex(b"alfa2-nuevo"));
    assert_eq!(e.source.as_deref(), Some("modrinth"));

    assert_eq!(nombres(&game.join("mods")), vec!["alfa-2.0.0.jar".to_string()], "la versión anterior se quita");
    assert_eq!(fs::read(game.join("mods/alfa-2.0.0.jar")).unwrap(), b"alfa2-nuevo");
    let inst = list_installed(&game).unwrap();
    assert_eq!(inst.len(), 1, "una sola entrada");
    assert_eq!(inst[0].filename, "alfa-2.0.0.jar");
}

#[tokio::test]
async fn replace_file_con_hash_malo_no_toca_la_version_anterior() {
    let srv = Servidor::arrancar(api_falsa);
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    escribir(game.join("mods/alfa-1.0.0.jar"), b"alfa1");
    manifiesto(&game, json!([entrada("alfa", "Alfa", "alfa-v1", "1.0.0", "alfa-1.0.0.jar", &sha1_hex(b"alfa1"), "modrinth", None)]));

    let new = NewFile {
        url: format!("{}/files/alfa-2.0.0.jar", srv.base),
        filename: "alfa-2.0.0.jar".into(),
        sha1: sha1_hex(b"otra-cosa"),
        size: 0,
        version_id: "alfa-v2".into(),
        version_number: "2.0.0".into(),
    };
    let err = replace_file(&descargador(), &game, "mod", "alfa-1.0.0.jar", new, "modrinth", &NullSink, &CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::HashMismatch);
    assert_eq!(nombres(&game.join("mods")), vec!["alfa-1.0.0.jar".to_string()], "sin archivo nuevo ni temporales");
    assert_eq!(list_installed(&game).unwrap()[0].version_id, "alfa-v1", "el manifiesto no cambia");
}

#[tokio::test]
async fn replace_file_si_el_manifiesto_ya_no_tiene_el_viejo_borra_lo_descargado() {
    let srv = Servidor::arrancar(api_falsa);
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    // El manifiesto solo tiene beta: el "viejo" alfa ya no está.
    manifiesto(&game, json!([entrada("beta", "Beta", "beta-v1", "1.0.0", "beta-1.0.0.jar", "00", "modrinth", None)]));
    let new = NewFile {
        url: format!("{}/files/alfa-2.0.0.jar", srv.base),
        filename: "alfa-2.0.0.jar".into(),
        sha1: sha1_hex(b"alfa2-nuevo"),
        size: 0,
        version_id: "alfa-v2".into(),
        version_number: "2.0.0".into(),
    };
    let err = replace_file(&descargador(), &game, "mod", "alfa-1.0.0.jar", new, "modrinth", &NullSink, &CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid);
    assert!(!game.join("mods/alfa-2.0.0.jar").exists(), "lo descargado sin registro se borra");
}

#[tokio::test]
async fn replace_file_rechaza_entradas_peligrosas_antes_de_descargar() {
    let srv = Servidor::arrancar(api_falsa);
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    manifiesto(
        &game,
        json!([
            entrada("alfa", "Alfa", "alfa-v1", "1.0.0", "alfa-1.0.0.jar", "00", "modrinth", None),
            entrada("beta", "Beta", "beta-v1", "1.0.0", "beta-1.0.0.jar", "00", "modrinth", None)
        ]),
    );
    let archivo = |filename: &str, url: String, sha1: String| NewFile {
        url,
        filename: filename.into(),
        sha1,
        size: 0,
        version_id: "v2".into(),
        version_number: "2.0.0".into(),
    };
    let ok_url = format!("{}/files/alfa-2.0.0.jar", srv.base);
    let ok_sha = sha1_hex(b"alfa2-nuevo");
    let dl = descargador();
    let c = CancelToken::new();

    let e = replace_file(&dl, &game, "mod", "alfa-1.0.0.jar", archivo("../evil.jar", ok_url.clone(), ok_sha.clone()), "modrinth", &NullSink, &c)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata, "nombre con ruta");

    let e = replace_file(&dl, &game, "mod", "alfa-1.0.0.jar", archivo("beta-1.0.0.jar", ok_url.clone(), ok_sha.clone()), "modrinth", &NullSink, &c)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InstanceInvalid, "ya hay otro contenido con ese archivo");

    let e = replace_file(&dl, &game, "mod", "alfa-1.0.0.jar", archivo("x.jar", "http://example.com/x.jar".into(), ok_sha.clone()), "modrinth", &NullSink, &c)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata, "URL no segura (no loopback)");

    let e = replace_file(&dl, &game, "mod", "alfa-1.0.0.jar", archivo("alfa-2.0.0.jar", ok_url.clone(), String::new()), "modrinth", &NullSink, &c)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata, "sin hash no se descarga");

    let e = replace_file(&dl, &game, "tipo-raro", "alfa-1.0.0.jar", archivo("alfa-2.0.0.jar", ok_url, ok_sha), "modrinth", &NullSink, &c)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InstanceInvalid, "tipo de contenido inválido");

    assert!(!srv.pidio("/files/"), "ninguno de estos casos llega a descargar");
    assert!(nombres(&game.join("mods")).is_empty(), "y no se crea nada en mods/");
}

// ---------------------------------------------------------------- install_single

#[tokio::test]
async fn install_single_instala_y_sustituye_la_version_anterior() {
    let srv = Servidor::arrancar(|_: &str, t: &str| match t {
        "/files/pack-1.0.0.zip" => (200, b"pack1".to_vec()),
        "/files/pack-1.1.0.zip" => (200, b"pack11".to_vec()),
        _ => (404, b"{}".to_vec()),
    });
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    let dl = descargador();
    let c = CancelToken::new();

    let f1 = SingleFile { url: format!("{}/files/pack-1.0.0.zip", srv.base), filename: "pack-1.0.0.zip".into(), sha1: sha1_hex(b"pack1"), size: 5 };
    let e1 = install_single(
        &dl,
        &game,
        "resourcepack",
        SingleEntry { project_id: "pack".into(), title: "Pack".into(), version_id: "pack-v1".into(), version_number: "1.0.0".into(), source: "modrinth".into() },
        &f1,
        &NullSink,
        &c,
    )
    .await
    .unwrap();
    assert_eq!(e1.kind.as_deref(), Some("resourcepack"), "fuera de mods el tipo se guarda");
    assert_eq!(nombres(&game.join("resourcepacks")), vec!["pack-1.0.0.zip".to_string()]);
    assert!(!game.join("mods").exists(), "un resource pack no va a mods/");

    let f2 = SingleFile { url: format!("{}/files/pack-1.1.0.zip", srv.base), filename: "pack-1.1.0.zip".into(), sha1: sha1_hex(b"pack11"), size: 6 };
    install_single(
        &dl,
        &game,
        "resourcepack",
        SingleEntry { project_id: "pack".into(), title: "Pack".into(), version_id: "pack-v2".into(), version_number: "1.1.0".into(), source: "modrinth".into() },
        &f2,
        &NullSink,
        &c,
    )
    .await
    .unwrap();
    assert_eq!(nombres(&game.join("resourcepacks")), vec!["pack-1.1.0.zip".to_string()], "la versión anterior se quita");
    let inst = list_installed(&game).unwrap();
    assert_eq!(inst.len(), 1, "mismo proyecto y tipo: una entrada");
    assert_eq!(inst[0].version_id, "pack-v2");
}

#[tokio::test]
async fn install_single_exige_hash_url_segura_y_nombre_seguro() {
    let srv = Servidor::arrancar(|_: &str, t: &str| match t {
        "/files/pack.zip" => (200, b"pack".to_vec()),
        _ => (404, b"{}".to_vec()),
    });
    let tmp = TempDir::new().unwrap();
    let game = tmp.path().join("juego");
    let dl = descargador();
    let c = CancelToken::new();
    let entry = || SingleEntry { project_id: "p".into(), title: "P".into(), version_id: "v".into(), version_number: "1".into(), source: "modrinth".into() };

    let sin_hash = SingleFile { url: format!("{}/files/pack.zip", srv.base), filename: "pack.zip".into(), sha1: String::new(), size: 0 };
    let e = install_single(&dl, &game, "resourcepack", entry(), &sin_hash, &NullSink, &c).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);

    let http_ajena = SingleFile { url: "http://example.com/pack.zip".into(), filename: "pack.zip".into(), sha1: sha1_hex(b"pack"), size: 0 };
    let e = install_single(&dl, &game, "resourcepack", entry(), &http_ajena, &NullSink, &c).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);

    let ruta = SingleFile { url: format!("{}/files/pack.zip", srv.base), filename: "../pack.zip".into(), sha1: sha1_hex(b"pack"), size: 0 };
    let e = install_single(&dl, &game, "resourcepack", entry(), &ruta, &NullSink, &c).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);

    let tipo = SingleFile { url: format!("{}/files/pack.zip", srv.base), filename: "pack.zip".into(), sha1: sha1_hex(b"pack"), size: 0 };
    let e = install_single(&dl, &game, "desconocido", entry(), &tipo, &NullSink, &c).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InstanceInvalid);

    assert!(!game.join("resourcepacks").exists(), "ningún caso anterior crea carpetas");
    assert!(!srv.pidio("/files/"), "ninguno de esos casos descarga");

    // Hash que no coincide: se descarga, se rechaza y no queda ni el archivo ni el manifiesto.
    let malo = SingleFile { url: format!("{}/files/pack.zip", srv.base), filename: "pack.zip".into(), sha1: sha1_hex(b"otro"), size: 0 };
    let e = install_single(&dl, &game, "resourcepack", entry(), &malo, &NullSink, &c).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::HashMismatch);
    assert!(nombres(&game.join("resourcepacks")).is_empty(), "sin archivo tras el hash malo");
    assert!(!game.join("kindyr-content.json").exists(), "sin manifiesto tras el hash malo");
}
