//! Tests del cliente de CurseForge contra un servidor HTTP local (127.0.0.1, puerto 0).
//! Las respuestas JSON son fixtures escritas a mano siguiendo la forma que usa el
//! launcher JS de Kindyr. No hay peticiones reales a api.curseforge.com.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use kp_curseforge::{CfFilter, CfFile, CurseForgeClient};
use kp_types::{ErrorCode, KpError, KpResult};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Clave falsa con un patrón reconocible para buscarla en Debug y errores.
const KEY: &str = "KEY-SECRETO-9f3a7c";

const SEARCH_BODY: &str = r#"{
  "data": [
    {"id": 238222, "gameId": 432, "name": "Just Enough Items (JEI)", "slug": "jei",
     "summary": "Browse items", "downloadCount": 123456, "classId": 6,
     "logo": {"id": 1, "thumbnailUrl": "https://media.example/thumb.png", "url": "https://media.example/full.png"}},
    {"id": 1, "name": "Bare", "slug": "bare", "logo": null}
  ],
  "pagination": {"index": 0, "pageSize": 10, "resultCount": 2, "totalCount": 2}
}"#;

const FILES_BODY: &str = r#"{
  "data": [
    {"id": 100, "gameId": 432, "modId": 238222, "displayName": "jei-1.20.1.jar", "fileName": "jei-1.20.1.jar",
     "fileLength": 2048, "downloadUrl": "https://edge.example/jei-1.20.1.jar",
     "hashes": [{"value": "ABCDEF0123456789ABCDEF0123456789ABCDEF01", "algo": 1},
                {"value": "0123456789abcdef0123456789abcdef", "algo": 2}],
     "gameVersions": ["1.20.1", "Fabric"],
     "dependencies": [{"modId": 306612, "relationType": 3}, {"modId": 42, "relationType": 2}]},
    {"id": 101, "gameId": 432, "modId": 238222, "displayName": "jei-solo-web.jar", "fileName": "jei-solo-web.jar",
     "fileLength": 1024, "downloadUrl": null, "hashes": [], "gameVersions": ["1.20.1"], "dependencies": []}
  ],
  "pagination": {"index": 0, "pageSize": 20, "resultCount": 2, "totalCount": 2}
}"#;

const SINGLE_FILE_BODY: &str = r#"{"data": {"id": 100, "modId": 238222, "fileName": "jei-1.20.1.jar",
  "displayName": "jei-1.20.1.jar", "fileLength": 2048, "downloadUrl": "https://edge.example/jei-1.20.1.jar",
  "hashes": [], "gameVersions": ["1.20.1"], "dependencies": []}}"#;

// ------------------------------------------------------------------ servidor

#[derive(Clone, Debug)]
struct Recorded {
    target: String,
    headers: Vec<(String, String)>,
}

type Responder = Arc<dyn Fn(&str) -> (u16, String) + Send + Sync>;

struct Server {
    base: String,
    seen: Arc<Mutex<Vec<Recorded>>>,
}

impl Server {
    async fn start(responder: impl Fn(&str) -> (u16, String) + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let seen: Arc<Mutex<Vec<Recorded>>> = Arc::new(Mutex::new(Vec::new()));
        let responder: Responder = Arc::new(responder);
        let seen_for_loop = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let seen = seen_for_loop.clone();
                let responder = responder.clone();
                tokio::spawn(async move {
                    let _ = handle(sock, seen, responder).await;
                });
            }
        });
        Server { base: format!("http://{addr}/v1"), seen }
    }

    fn requests(&self) -> Vec<Recorded> {
        self.seen.lock().unwrap().clone()
    }
}

async fn handle(
    mut sock: TcpStream,
    seen: Arc<Mutex<Vec<Recorded>>>,
    responder: Responder,
) -> std::io::Result<()> {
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
    let mut lines = text.split("\r\n");
    let target = lines
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    seen.lock().unwrap().push(Recorded { target: target.clone(), headers });

    let (status, body) = responder(&target);
    let reason = match status {
        200 => "OK",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status",
    };
    // En un 3xx el `body` del responder es el destino (cabecera Location). Un 429 lleva Retry-After: 0
    // para que el reintento no espere en la prueba.
    let (extra, body) = match status {
        300..=399 => (format!("Location: {body}\r\n"), String::new()),
        429 => ("Retry-After: 0\r\n".to_string(), body),
        _ => (String::new(), body),
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    sock.write_all(response.as_bytes()).await?;
    sock.shutdown().await
}

// ------------------------------------------------------------------- helpers

fn path_of(target: &str) -> &str {
    target.split('?').next().unwrap_or("")
}

fn query_of(target: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Some((_, q)) = target.split_once('?') {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                map.insert(k.to_string(), v.to_string());
            }
        }
    }
    map
}

fn header<'a>(r: &'a Recorded, name: &str) -> Option<&'a str> {
    r.headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn err_of<T: std::fmt::Debug>(r: KpResult<T>) -> KpError {
    match r {
        Ok(v) => panic!("se esperaba un error y llegó {v:?}"),
        Err(e) => e,
    }
}

fn client(srv: &Server) -> CurseForgeClient {
    CurseForgeClient::with_base_url(KEY, srv.base.clone()).unwrap()
}

fn fixed(status: u16, body: &'static str) -> impl Fn(&str) -> (u16, String) + Send + Sync + 'static {
    move |_: &str| (status, body.to_string())
}

fn file_by_id(files: &[CfFile], id: u64) -> &CfFile {
    files.iter().find(|f| f.id == id).expect("archivo presente")
}

// --------------------------------------------------------------------- tests

#[tokio::test]
async fn sends_api_key_in_header() {
    let srv = Server::start(fixed(200, SEARCH_BODY)).await;
    let mods = client(&srv)
        .search("jei", &CfFilter::default(), 10, 0)
        .await
        .unwrap();
    assert_eq!(mods.len(), 2);
    let reqs = srv.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(header(&reqs[0], "x-api-key"), Some(KEY));
    assert_eq!(header(&reqs[0], "accept"), Some("application/json"));
    // La clave nunca viaja en la URL.
    assert!(!reqs[0].target.contains(KEY));
}

#[tokio::test]
async fn search_sends_expected_query_params() {
    let srv = Server::start(fixed(200, SEARCH_BODY)).await;
    let filter = CfFilter {
        class: Some("mod".into()),
        category_id: None,
        game_version: Some("1.20.1".into()),
        loader: Some("Fabric".into()),
        sort: None,
    };
    client(&srv).search("jei", &filter, 10, 20).await.unwrap();
    let req = &srv.requests()[0];
    assert_eq!(path_of(&req.target), "/v1/mods/search");
    let q = query_of(&req.target);
    assert_eq!(q.get("gameId").map(String::as_str), Some("432"));
    assert_eq!(q.get("searchFilter").map(String::as_str), Some("jei"));
    assert_eq!(q.get("classId").map(String::as_str), Some("6"));
    assert_eq!(q.get("gameVersion").map(String::as_str), Some("1.20.1"));
    assert_eq!(q.get("modLoaderType").map(String::as_str), Some("4"));
    assert_eq!(q.get("pageSize").map(String::as_str), Some("10"));
    assert_eq!(q.get("index").map(String::as_str), Some("20"));
}

#[tokio::test]
async fn search_without_filters_omits_optional_params_and_clamps_limits() {
    let srv = Server::start(fixed(200, SEARCH_BODY)).await;
    client(&srv)
        .search("   ", &CfFilter::default(), 500, 99_999)
        .await
        .unwrap();
    let q = query_of(&srv.requests()[0].target);
    for absent in ["searchFilter", "classId", "gameVersion", "modLoaderType"] {
        assert!(!q.contains_key(absent), "no debería enviar {absent}");
    }
    assert_eq!(q.get("pageSize").map(String::as_str), Some("50"));
    assert_eq!(q.get("index").map(String::as_str), Some("10000"));
}

#[tokio::test]
async fn loader_is_ignored_for_classes_that_do_not_filter_by_loader() {
    let srv = Server::start(fixed(200, SEARCH_BODY)).await;
    let c = client(&srv);
    let shader = CfFilter { class: Some("shader".into()), loader: Some("forge".into()), ..Default::default() };
    c.search("", &shader, 10, 0).await.unwrap();
    let modpack = CfFilter { class: Some("modpack".into()), loader: Some("neoforge".into()), ..Default::default() };
    c.search("", &modpack, 10, 0).await.unwrap();

    let reqs = srv.requests();
    let shader_q = query_of(&reqs[0].target);
    assert_eq!(shader_q.get("classId").map(String::as_str), Some("6552"));
    assert!(!shader_q.contains_key("modLoaderType"));
    let modpack_q = query_of(&reqs[1].target);
    assert_eq!(modpack_q.get("classId").map(String::as_str), Some("4471"));
    assert_eq!(modpack_q.get("modLoaderType").map(String::as_str), Some("6"));
}

#[tokio::test]
async fn loader_mapping_covers_all_loaders() {
    let srv = Server::start(fixed(200, SEARCH_BODY)).await;
    let c = client(&srv);
    for loader in ["forge", "fabric", "quilt", "neoforge"] {
        let f = CfFilter { class: Some("mod".into()), loader: Some(loader.into()), ..Default::default() };
        c.search("", &f, 10, 0).await.unwrap();
    }
    let ids: Vec<String> = srv
        .requests()
        .iter()
        .map(|r| query_of(&r.target).get("modLoaderType").cloned().unwrap_or_default())
        .collect();
    assert_eq!(ids, ["1", "4", "5", "6"]);
}

#[tokio::test]
async fn class_mapping_uses_curseforge_ids() {
    let srv = Server::start(fixed(200, SEARCH_BODY)).await;
    let c = client(&srv);
    let cases = [
        ("mod", "6"),
        ("modpack", "4471"),
        ("resourcepack", "12"),
        ("shader", "6552"),
        ("datapack", "6945"),
        ("plugin", "5"),
    ];
    for (class, _) in cases {
        let f = CfFilter { class: Some(class.into()), ..Default::default() };
        c.search("", &f, 10, 0).await.unwrap();
    }
    let got: Vec<String> = srv
        .requests()
        .iter()
        .map(|r| query_of(&r.target).get("classId").cloned().unwrap_or_default())
        .collect();
    let want: Vec<&str> = cases.iter().map(|(_, id)| *id).collect();
    assert_eq!(got, want);
}

#[tokio::test]
async fn unknown_class_or_loader_is_invalid_metadata_without_request() {
    let srv = Server::start(fixed(200, SEARCH_BODY)).await;
    let c = client(&srv);
    let bad_class = CfFilter { class: Some("worlds".into()), ..Default::default() };
    let e = err_of(c.search("", &bad_class, 10, 0).await);
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    let bad_loader = CfFilter { loader: Some("optifine".into()), ..Default::default() };
    let e = err_of(c.search("", &bad_loader, 10, 0).await);
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(srv.requests().is_empty());
}

#[tokio::test]
async fn search_parses_mods_and_defaults_missing_fields() {
    let srv = Server::start(fixed(200, SEARCH_BODY)).await;
    let mods = client(&srv).search("jei", &CfFilter::default(), 10, 0).await.unwrap();
    assert_eq!(mods[0].id, 238222);
    assert_eq!(mods[0].slug, "jei");
    assert_eq!(mods[0].name, "Just Enough Items (JEI)");
    assert_eq!(mods[0].summary, "Browse items");
    assert_eq!(mods[0].download_count, 123_456);
    // Se prefiere thumbnailUrl sobre url.
    assert_eq!(mods[0].logo_url.as_deref(), Some("https://media.example/thumb.png"));
    // Sin logo ni resumen no falla.
    assert_eq!(mods[1].id, 1);
    assert_eq!(mods[1].summary, "");
    assert_eq!(mods[1].logo_url, None);
}

#[tokio::test]
async fn files_sends_filters_and_parses_hash_and_dependencies() {
    let srv = Server::start(fixed(200, FILES_BODY)).await;
    let files = client(&srv)
        .files(238222, Some("1.20.1"), Some("fabric"))
        .await
        .unwrap();
    let req = &srv.requests()[0];
    assert_eq!(path_of(&req.target), "/v1/mods/238222/files");
    let q = query_of(&req.target);
    assert_eq!(q.get("gameVersion").map(String::as_str), Some("1.20.1"));
    assert_eq!(q.get("modLoaderType").map(String::as_str), Some("4"));
    assert_eq!(q.get("pageSize").map(String::as_str), Some("50"));
    assert_eq!(q.get("index").map(String::as_str), Some("0"));

    let f = file_by_id(&files, 100);
    assert_eq!(f.mod_id, 238222);
    assert_eq!(f.file_name, "jei-1.20.1.jar");
    assert_eq!(f.display_name, "jei-1.20.1.jar");
    assert_eq!(f.file_length, 2048);
    assert_eq!(f.sha1.as_deref(), Some("abcdef0123456789abcdef0123456789abcdef01"));
    assert_eq!(f.game_versions, ["1.20.1", "Fabric"]);
    let required: Vec<u64> = f.dependencies.iter().filter(|d| d.required).map(|d| d.mod_id).collect();
    assert_eq!(required, [306_612]);
    let optional: Vec<u64> = f.dependencies.iter().filter(|d| !d.required).map(|d| d.mod_id).collect();
    assert_eq!(optional, [42]);
}

#[tokio::test]
async fn files_without_game_version_or_loader_send_no_filters() {
    let srv = Server::start(fixed(200, FILES_BODY)).await;
    client(&srv).files(238222, None, None).await.unwrap();
    let q = query_of(&srv.requests()[0].target);
    assert!(!q.contains_key("gameVersion"));
    assert!(!q.contains_key("modLoaderType"));
}

#[tokio::test]
async fn file_endpoint_returns_single_file_with_download_url() {
    let srv = Server::start(fixed(200, SINGLE_FILE_BODY)).await;
    let f = client(&srv).file(238222, 100).await.unwrap();
    assert_eq!(path_of(&srv.requests()[0].target), "/v1/mods/238222/files/100");
    assert_eq!(f.id, 100);
    assert_eq!(f.mod_id, 238222);
    assert_eq!(f.downloadable_url().unwrap(), "https://edge.example/jei-1.20.1.jar");
}

#[tokio::test]
async fn file_without_download_url_gives_clear_error() {
    let srv = Server::start(fixed(200, FILES_BODY)).await;
    let files = client(&srv).files(238222, None, None).await.unwrap();
    // Ausente (null) en la respuesta.
    let f = file_by_id(&files, 101);
    assert_eq!(f.download_url, None);
    let e = err_of(f.downloadable_url());
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(!e.retryable);
    assert!(e.message.contains("no permite descargar"), "mensaje: {}", e.message);
    assert!(e.message.contains("jei-solo-web.jar"));
}

#[tokio::test]
async fn empty_download_url_is_treated_as_missing() {
    let f = CfFile {
        id: 5,
        mod_id: 9,
        file_name: "a.jar".into(),
        display_name: String::new(),
        file_length: 0,
        download_url: Some("   ".into()),
        sha1: None,
        game_versions: vec![],
        date_published: String::new(),
        download_count: 0,
        dependencies: vec![],
        release_type: 1,
    };
    let e = err_of(f.downloadable_url());
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
}

#[tokio::test]
async fn forbidden_and_unauthorized_are_auth_errors() {
    for status in [401u16, 403] {
        let srv = Server::start(fixed(status, r#"{"error":"nope"}"#)).await;
        let e = err_of(client(&srv).search("x", &CfFilter::default(), 10, 0).await);
        assert_eq!(e.code, ErrorCode::Auth, "status {status}");
        assert!(!e.retryable);
    }
}

#[tokio::test]
async fn not_found_is_invalid_metadata() {
    let srv = Server::start(fixed(404, "{}")).await;
    let e = err_of(client(&srv).file(238222, 999).await);
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(!e.retryable);
}

#[tokio::test]
async fn rate_limit_is_retryable_network_error() {
    let srv = Server::start(fixed(429, "{}")).await;
    let e = err_of(client(&srv).search("x", &CfFilter::default(), 10, 0).await);
    assert_eq!(e.code, ErrorCode::Network);
    assert!(e.retryable);
}

#[tokio::test]
async fn server_errors_are_retryable_network_errors() {
    for status in [500u16, 503] {
        let srv = Server::start(fixed(status, "{}")).await;
        let e = err_of(client(&srv).files(1, None, None).await);
        assert_eq!(e.code, ErrorCode::Network, "status {status}");
        assert!(e.retryable);
    }
}

#[tokio::test]
async fn malformed_json_is_invalid_metadata() {
    let srv = Server::start(fixed(200, "{not json")).await;
    let e = err_of(client(&srv).search("x", &CfFilter::default(), 10, 0).await);
    assert_eq!(e.code, ErrorCode::InvalidMetadata);

    // JSON válido pero sin el sobre "data".
    let srv = Server::start(fixed(200, r#"{"nodata": 1}"#)).await;
    let e = err_of(client(&srv).file(1, 2).await);
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
}

#[tokio::test]
async fn connection_refused_is_retryable_network_error() {
    // Puerto libre que se cierra enseguida: nadie escucha en él.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let c = CurseForgeClient::with_base_url(KEY, format!("http://{addr}/v1")).unwrap();
    let e = err_of(c.search("x", &CfFilter::default(), 10, 0).await);
    assert_eq!(e.code, ErrorCode::Network);
    assert!(e.retryable);
}

#[tokio::test]
async fn empty_key_is_auth_error_without_request() {
    for key in ["", "   "] {
        let e = err_of(CurseForgeClient::new(key));
        assert_eq!(e.code, ErrorCode::Auth);
        assert_eq!(e.message, "Falta la clave de CurseForge");
    }
}

#[tokio::test]
async fn api_key_never_appears_in_debug_or_errors() {
    let c = CurseForgeClient::new(KEY).unwrap();
    let dbg = format!("{c:?}");
    assert!(!dbg.contains(KEY), "Debug expone la clave: {dbg}");

    let srv = Server::start(fixed(401, r#"{"error":"bad key"}"#)).await;
    let c = client(&srv);
    let e = err_of(c.search("x", &CfFilter::default(), 10, 0).await);
    assert_no_key(&e);

    let srv = Server::start(fixed(200, "{broken")).await;
    let e = err_of(client(&srv).search("x", &CfFilter::default(), 10, 0).await);
    assert_no_key(&e);

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let c = CurseForgeClient::with_base_url(KEY, format!("http://{addr}/v1")).unwrap();
    let e = err_of(c.file(1, 2).await);
    assert_no_key(&e);
}

fn assert_no_key(e: &KpError) {
    let text = format!("{e} {e:?} {}", serde_json::to_string(e).unwrap());
    assert!(!text.contains(KEY), "el error expone la clave: {text}");
}

// --------------------------------------------------- límites de cuota y redirecciones

#[tokio::test]
async fn rate_limit_429_is_retried_then_succeeds() {
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    let srv = Server::start(move |_: &str| {
        if h.fetch_add(1, Ordering::SeqCst) < 2 {
            (429, String::new())
        } else {
            (200, SEARCH_BODY.to_string())
        }
    })
    .await;
    let mods = client(&srv).search("jei", &CfFilter::default(), 10, 0).await.unwrap();
    assert_eq!(mods.len(), 2);
    assert_eq!(srv.requests().len(), 3, "dos 429 y luego 200");
}

#[tokio::test]
async fn rate_limit_gives_up_after_two_retries() {
    let srv = Server::start(fixed(429, "")).await;
    let err = err_of(client(&srv).search("jei", &CfFilter::default(), 10, 0).await);
    assert_eq!(err.code, ErrorCode::Network);
    assert_eq!(srv.requests().len(), 3, "1 intento + 2 reintentos");
}

#[tokio::test]
async fn api_key_is_not_sent_to_another_origin_on_redirect() {
    let other = Server::start(fixed(200, SEARCH_BODY)).await;
    let other_target = format!("{}/mods/search", other.base);
    let first = Server::start(move |_: &str| (302, other_target.clone())).await;
    // La redirección sale del origen: no se sigue y la respuesta 3xx se trata como error HTTP.
    let err = err_of(client(&first).search("jei", &CfFilter::default(), 10, 0).await);
    assert_eq!(err.code, ErrorCode::Unknown);
    assert_eq!(first.requests().len(), 1);
    assert_eq!(header(&first.requests()[0], "x-api-key"), Some(KEY));
    assert!(other.requests().is_empty(), "la clave no debe llegar a otro origen");
}
