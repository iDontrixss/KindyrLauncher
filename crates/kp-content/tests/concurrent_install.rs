//! Instalaciones simultáneas en una misma instancia (multi-mods): una dependencia compartida se instala una sola
//! vez, el manifiesto no pierde entradas, y si la instalación que tenía la dependencia falla, la otra la completa.
//! Servidor HTTP local (127.0.0.1) que sirve una API de Modrinth inventada; sin red.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kp_content::gate::gate_for;
use kp_content::{install_gated, list_installed, presence};
use kp_download::Downloader;
use kp_modrinth::ModrinthClient;
use kp_types::{CancelToken, NullSink};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MC: &str = "1.21.1";

/// (proyecto, dependencias obligatorias)
const UNIVERSE: &[(&str, &[&str])] = &[
    ("shared", &[]),
    ("shared2", &[]),
    ("ma", &["shared"]),
    ("mb", &["shared"]),
    ("mc", &["shared", "shared2"]),
    ("md", &["shared2"]),
    ("flaky", &[]),
    ("fa", &["flaky"]),
    ("fb", &["flaky"]),
    ("solo1", &[]),
    ("solo2", &[]),
    ("solo3", &[]),
    ("solo4", &[]),
    ("solo5", &[]),
    ("solo6", &[]),
];

fn content_of(project: &str) -> Vec<u8> {
    format!("jar-{project}").into_bytes()
}

struct State {
    /// Descargas de cada archivo.
    files: Mutex<HashMap<String, usize>>,
    /// Peticiones de metadatos.
    meta: AtomicUsize,
}

struct Server {
    base: String,
    state: Arc<State>,
}

impl Server {
    async fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let state = Arc::new(State { files: Mutex::default(), meta: AtomicUsize::new(0) });
        let (b, s) = (base.clone(), state.clone());
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let (b, s) = (b.clone(), s.clone());
                tokio::spawn(async move {
                    let _ = serve(sock, &b, &s).await;
                });
            }
        });
        Server { base, state }
    }

    /// Cliente nuevo con su propia caché (cada test es independiente).
    fn client(&self) -> ModrinthClient {
        ModrinthClient::with_base_url(format!("{}/v2", self.base))
    }

    fn downloads(&self, project: &str) -> usize {
        self.state.files.lock().unwrap().get(project).copied().unwrap_or(0)
    }
}

fn version_json(base: &str, project: &str, deps: &[&str]) -> Value {
    let content = content_of(project);
    json!({
        "id": format!("{project}-v1"),
        "project_id": project,
        "name": "1.0.0",
        "version_number": "1.0.0",
        "version_type": "release",
        "game_versions": [MC],
        "loaders": ["fabric"],
        "date_published": "2025-01-01T00:00:00Z",
        "files": [{
            "url": format!("{base}/files/{project}.jar"),
            "filename": format!("{project}.jar"),
            "primary": true,
            "size": content.len(),
            "hashes": { "sha1": hex::encode(Sha1::digest(&content)) }
        }],
        "dependencies": deps.iter().map(|d| json!({ "project_id": d, "version_id": null, "dependency_type": "required" })).collect::<Vec<_>>()
    })
}

async fn serve(mut sock: TcpStream, base: &str, state: &State) -> std::io::Result<()> {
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
    let (status, body): (u16, Vec<u8>) = if let Some(name) = path.strip_prefix("/files/") {
        let project = name.trim_end_matches(".jar").to_string();
        let n = {
            let mut files = state.files.lock().unwrap();
            let n = files.entry(project.clone()).or_default();
            *n += 1;
            *n
        };
        // El archivo compartido tarda: el resto de instalaciones planifican mientras se descarga.
        if project.starts_with("shared") || project == "flaky" {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        // `flaky` falla la primera vez con un 404 (no reintentable); la segunda entrega el archivo bueno.
        if project == "flaky" && n == 1 {
            (404, Vec::new())
        } else {
            (200, content_of(&project))
        }
    } else {
        state.meta.fetch_add(1, Ordering::Relaxed);
        respond_meta(base, path)
    };
    let head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(&body).await?;
    sock.shutdown().await
}

fn respond_meta(base: &str, path: &str) -> (u16, Vec<u8>) {
    if let Some(rest) = path.strip_prefix("/v2/project/") {
        if let Some(id) = rest.strip_suffix("/version") {
            return match UNIVERSE.iter().find(|(p, _)| *p == id) {
                Some((p, deps)) => (200, serde_json::to_vec(&vec![version_json(base, p, deps)]).unwrap()),
                None => (404, b"{}".to_vec()),
            };
        }
        return match UNIVERSE.iter().find(|(p, _)| *p == rest) {
            Some((p, _)) => (200, serde_json::to_vec(&json!({ "id": p, "slug": p, "title": p, "project_type": "mod" })).unwrap()),
            None => (404, b"{}".to_vec()),
        };
    }
    if let Some(vid) = path.strip_prefix("/v2/version/") {
        let project = vid.trim_end_matches("-v1");
        return match UNIVERSE.iter().find(|(p, _)| *p == project) {
            Some((p, deps)) => (200, serde_json::to_vec(&version_json(base, p, deps)).unwrap()),
            None => (404, b"{}".to_vec()),
        };
    }
    (404, b"{}".to_vec())
}

async fn install(server: &Server, client: &ModrinthClient, dl: &Downloader, game: &Path, project: &str) -> kp_types::KpResult<kp_content::GatedInstall> {
    install_gated(
        client,
        dl,
        game,
        MC,
        "fabric",
        &[(project.to_string(), None)],
        false,
        true,
        &HashSet::new(),
        &NullSink,
        &CancelToken::new(),
    )
    .await
    .inspect(|_| {
        let _ = server;
    })
}

fn jars(game: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(game.join("mods"))
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dos_mods_con_la_misma_dependencia_la_instalan_una_sola_vez() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let client = server.client();
    let dl = Downloader::new(4).unwrap();
    let (a, b) = tokio::join!(
        install(&server, &client, &dl, game.path(), "ma"),
        install(&server, &client, &dl, game.path(), "mb"),
    );
    a.unwrap();
    b.unwrap();

    // Una sola descarga y una sola entrada de `shared`.
    assert_eq!(server.downloads("shared"), 1, "la dependencia compartida se descargó más de una vez");
    let manifest = list_installed(game.path()).unwrap();
    let mut ids: Vec<&str> = manifest.iter().map(|m| m.project_id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, vec!["ma", "mb", "shared"]);
    assert_eq!(jars(game.path()), vec!["ma.jar", "mb.jar", "shared.jar"]);
    // Quién la pidió: la instalación que la reservó (una de las dos); los mods pedidos por el usuario, no.
    let shared = manifest.iter().find(|m| m.project_id == "shared").unwrap();
    assert!(matches!(shared.required_by.as_deref(), Some("ma") | Some("mb")));
    assert!(manifest.iter().filter(|m| m.project_id != "shared").all(|m| m.required_by.is_none()));
    // El manifiesto registra que los dos necesitan a `shared` (para no quitarla mientras uno siga).
    let raw: Value = serde_json::from_slice(&std::fs::read(game.path().join("kindyr-content.json")).unwrap()).unwrap();
    assert_eq!(raw["requires"]["ma"], json!(["shared"]));
    assert_eq!(raw["requires"]["mb"], json!(["shared"]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn muchos_mods_a_la_vez_no_pierden_entradas_del_manifiesto() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let client = server.client();
    let dl = Downloader::new(4).unwrap();
    // Cuatro con dependencias solapadas y seis independientes, todos a la vez.
    let projects = ["ma", "mb", "mc", "md", "solo1", "solo2", "solo3", "solo4", "solo5", "solo6"];
    let results = futures_util::future::join_all(projects.iter().map(|p| install(&server, &client, &dl, game.path(), p))).await;
    for (p, r) in projects.iter().zip(results) {
        r.unwrap_or_else(|e| panic!("{p}: {}", e.message));
    }
    let manifest = list_installed(game.path()).unwrap();
    let mut got: Vec<String> = manifest.iter().map(|m| m.project_id.clone()).collect();
    got.sort();
    let mut want: Vec<String> = projects.iter().map(|s| s.to_string()).chain(["shared".to_string(), "shared2".to_string()]).collect();
    want.sort();
    assert_eq!(got, want, "faltan o sobran entradas en el manifiesto");
    // Sin duplicados y cada jar existe una vez.
    assert_eq!(got.len(), got.iter().collect::<HashSet<_>>().len());
    assert_eq!(jars(game.path()).len(), want.len());
    assert_eq!(server.downloads("shared"), 1);
    assert_eq!(server.downloads("shared2"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn si_falla_la_instalacion_que_tenia_la_dependencia_la_otra_la_completa() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let client = server.client();
    let dl = Downloader::new(4).unwrap();
    // `fa` llega primero y reserva `flaky`, cuya primera descarga falla (404). `fb` espera.
    let first = install(&server, &client, &dl, game.path(), "fa");
    let second = async {
        tokio::time::sleep(Duration::from_millis(80)).await;
        install(&server, &client, &dl, game.path(), "fb").await
    };
    let (a, b) = tokio::join!(first, second);
    assert!(a.is_err(), "la instalación cuya descarga de la dependencia falla debía fallar");
    b.expect("la otra instalación debía completarse con su propia descarga de la dependencia");

    let manifest = list_installed(game.path()).unwrap();
    let mut ids: Vec<&str> = manifest.iter().map(|m| m.project_id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, vec!["fb", "flaky"], "fa no debe quedar a medias y fb debe tener su dependencia");
    assert_eq!(jars(game.path()), vec!["fb.jar", "flaky.jar"]);
    assert_eq!(server.downloads("flaky"), 2, "una descarga fallida y una buena");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn en_dos_instancias_distintas_se_instala_cada_una_en_paralelo() {
    let server = Server::start().await;
    let (g1, g2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let client = server.client();
    let dl = Downloader::new(4).unwrap();
    let (a, b) = tokio::join!(
        install(&server, &client, &dl, g1.path(), "ma"),
        install(&server, &client, &dl, g2.path(), "ma"),
    );
    a.unwrap();
    b.unwrap();
    // Cada instancia tiene su propia copia (no se comparten reservas entre instancias).
    assert_eq!(jars(g1.path()), vec!["ma.jar", "shared.jar"]);
    assert_eq!(jars(g2.path()), vec!["ma.jar", "shared.jar"]);
    assert_eq!(server.downloads("shared"), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn la_reserva_se_libera_al_soltarla_aunque_falle() {
    let game = tempfile::tempdir().unwrap();
    let gate = gate_for(game.path());
    let cancel = CancelToken::new();
    let first = gate.acquire("mr:x".to_string(), &cancel).await.unwrap();
    assert!(gate.reserved().contains("mr:x"));
    // Una segunda reserva de lo mismo espera a que se suelte la primera.
    let g2 = gate.clone();
    let waiter = tokio::spawn(async move { g2.acquire("mr:x".to_string(), &CancelToken::new()).await.map(|_| ()) });
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!waiter.is_finished(), "debía seguir esperando");
    drop(first);
    waiter.await.unwrap().unwrap();
    assert!(gate.reserved().is_empty());
}

#[test]
fn el_escaneo_recuerda_los_jars_y_se_entera_de_los_cambios() {
    let game = tempfile::tempdir().unwrap();
    let mods = game.path().join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    let jar = mods.join("a.jar");
    std::fs::write(&jar, b"uno").unwrap();
    let sha = |bytes: &[u8]| hex::encode(Sha1::digest(bytes));
    let first = presence::scan(game.path(), &[]);
    assert!(first.find_sha1(&sha(b"uno")).is_some());
    // Segundo escaneo sin cambios: mismo resultado (sale de la caché).
    assert!(presence::scan(game.path(), &[]).find_sha1(&sha(b"uno")).is_some());
    // El archivo cambia (otro tamaño): se vuelve a leer.
    std::fs::write(&jar, b"dos-distinto").unwrap();
    let after = presence::scan(game.path(), &[]);
    assert!(after.find_sha1(&sha(b"uno")).is_none());
    assert!(after.find_sha1(&sha(b"dos-distinto")).is_some());
}
