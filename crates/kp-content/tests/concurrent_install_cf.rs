//! Instalaciones simultáneas de mods de CurseForge en una misma instancia: la dependencia compartida se baja una
//! sola vez y el manifiesto no pierde entradas. Servidor local que imita /v1 de CurseForge; sin red.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kp_content::curseforge;
use kp_content::list_installed;
use kp_curseforge::CurseForgeClient;
use kp_download::Downloader;
use kp_types::{CancelToken, NullSink};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MC: &str = "1.21.1";

/// (id del mod, nombre, dependencias obligatorias)
const MODS: &[(u64, &str, &[u64])] = &[
    (600001, "shared", &[]),
    (600002, "cfa", &[600001]),
    (600003, "cfb", &[600001]),
    (600004, "cfc", &[600001]),
    (600005, "solo", &[]),
];

fn bytes_of(name: &str) -> Vec<u8> {
    format!("cf-jar-{name}").into_bytes()
}

fn file_json(base: &str, id: u64, name: &str, deps: &[u64]) -> Value {
    let bytes = bytes_of(name);
    json!({
        "id": id + 1000,
        "modId": id,
        "fileName": format!("{name}.jar"),
        "displayName": format!("{name}.jar"),
        "fileLength": bytes.len(),
        "downloadUrl": format!("{base}/dl/{name}.jar"),
        "hashes": [{ "value": hex::encode(Sha1::digest(&bytes)), "algo": 1 }],
        "gameVersions": [MC, "Fabric"],
        "fileDate": "2026-01-01T00:00:00Z",
        "dependencies": deps.iter().map(|m| json!({ "modId": m, "relationType": 3 })).collect::<Vec<_>>(),
    })
}

fn respond(base: &str, path: &str, downloads: &Mutex<Vec<String>>) -> (u16, Vec<u8>, bool) {
    if let Some(name) = path.strip_prefix("/dl/") {
        downloads.lock().unwrap().push(name.to_string());
        return (200, bytes_of(name.trim_end_matches(".jar")), name.starts_with("shared"));
    }
    let Some(rest) = path.strip_prefix("/v1/mods/") else { return (404, b"{}".to_vec(), false) };
    if let Some(id) = rest.strip_suffix("/files") {
        let Ok(mod_id) = id.parse::<u64>() else { return (404, b"{}".to_vec(), false) };
        let data: Vec<Value> = MODS.iter().filter(|m| m.0 == mod_id).map(|(i, n, d)| file_json(base, *i, n, d)).collect();
        return (200, json!({ "data": data, "pagination": { "index": 0, "pageSize": 20, "resultCount": data.len(), "totalCount": data.len() } }).to_string().into_bytes(), false);
    }
    let Ok(mod_id) = rest.parse::<u64>() else { return (404, b"{}".to_vec(), false) };
    match MODS.iter().find(|m| m.0 == mod_id) {
        Some((id, name, _)) => (
            200,
            json!({ "data": { "id": id, "slug": name, "name": name, "classId": 6, "allowModDistribution": true, "downloadCount": 1 } }).to_string().into_bytes(),
            false,
        ),
        None => (404, b"{}".to_vec(), false),
    }
}

struct Server {
    base: String,
    downloads: Arc<Mutex<Vec<String>>>,
}

impl Server {
    async fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let downloads: Arc<Mutex<Vec<String>>> = Arc::default();
        let (b, d) = (base.clone(), downloads.clone());
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let (b, d) = (b.clone(), d.clone());
                tokio::spawn(async move {
                    let _ = serve(sock, &b, &d).await;
                });
            }
        });
        Server { base, downloads }
    }

    fn cf(&self) -> CurseForgeClient {
        CurseForgeClient::with_base_url("CLAVE-DE-PRUEBA-NO-REAL", format!("{}/v1", self.base)).unwrap()
    }

    fn downloads_of(&self, name: &str) -> usize {
        self.downloads.lock().unwrap().iter().filter(|n| n.starts_with(name)).count()
    }
}

async fn serve(mut sock: TcpStream, base: &str, downloads: &Mutex<Vec<String>>) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let text = String::from_utf8_lossy(&buf).to_string();
    let target = text.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/").to_string();
    let path = target.split('?').next().unwrap_or("");
    let (status, body, slow) = respond(base, path, downloads);
    if slow {
        // La dependencia compartida tarda: las otras instalaciones planifican mientras se descarga.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let head = format!("HTTP/1.1 {status} OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(&body).await?;
    sock.shutdown().await
}

async fn install(client: &CurseForgeClient, dl: &Downloader, game: &Path, mod_id: u64) -> kp_types::KpResult<curseforge::CfGatedInstall> {
    curseforge::install_gated(client, dl, game, MC, "fabric", mod_id, &NullSink, &CancelToken::new()).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mods_de_curseforge_con_la_misma_dependencia_la_instalan_una_sola_vez() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let client = server.cf();
    let dl = Downloader::new(4).unwrap();
    let ids = [600002u64, 600003, 600004, 600005];
    let results = futures_util::future::join_all(ids.iter().map(|id| install(&client, &dl, game.path(), *id))).await;
    for (id, r) in ids.iter().zip(results) {
        r.unwrap_or_else(|e| panic!("{id}: {}", e.message));
    }
    assert_eq!(server.downloads_of("shared"), 1, "la dependencia compartida se descargó más de una vez");
    let manifest = list_installed(game.path()).unwrap();
    let mut got: Vec<&str> = manifest.iter().map(|m| m.project_id.as_str()).collect();
    got.sort();
    assert_eq!(got, vec!["600001", "600002", "600003", "600004", "600005"]);
    let shared = manifest.iter().find(|m| m.project_id == "600001").unwrap();
    assert!(shared.required_by.is_some(), "la dependencia debe constar como tal");
    let mut jars: Vec<String> = std::fs::read_dir(game.path().join("mods")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    jars.sort();
    assert_eq!(jars, vec!["cfa.jar", "cfb.jar", "cfc.jar", "shared.jar", "solo.jar"]);
}
