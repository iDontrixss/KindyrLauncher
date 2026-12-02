//! Tests del cliente Modrinth contra un servidor HTTP local (127.0.0.1, puerto 0).
//! Sirven fixtures reducidas de respuestas reales de la API v2. Sin red, salvo el test
//! `#[ignore]` al final, que consulta la API pública.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use kp_download::Downloader;
use kp_modrinth::{ModrinthClient, SearchFilter, Version};
use kp_types::ErrorCode;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

const SEARCH: &[u8] = include_bytes!("fixtures/search_sodium.json");
const PROJECT: &[u8] = include_bytes!("fixtures/project_sodium_extra.json");
const VERSIONS: &[u8] = include_bytes!("fixtures/versions_sodium_extra_1.21.1_fabric.json");

// ------------------------------------------------------------------ servidor

#[derive(Clone, Debug)]
struct Seen {
    target: String,
    user_agent: String,
}

type Log = Arc<Mutex<Vec<Seen>>>;

/// Servidor mínimo: sirve el cuerpo de cada ruta (sin query) y registra cada petición.
/// Las rutas no declaradas responden 404.
struct Mock {
    base: String,
    log: Log,
}

impl Mock {
    async fn start(routes: Vec<(&str, Vec<u8>)>) -> Mock {
        let routes: Arc<HashMap<String, Vec<u8>>> =
            Arc::new(routes.into_iter().map(|(p, b)| (p.to_string(), b)).collect());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let log: Log = Default::default();
        let log2 = log.clone();
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let (routes, log) = (routes.clone(), log2.clone());
                tokio::spawn(async move {
                    let _ = handle(sock, routes, log).await;
                });
            }
        });
        Mock { base: format!("http://{addr}/v2"), log }
    }

    fn client(&self) -> ModrinthClient {
        ModrinthClient::with_base_url(self.base.clone())
    }

    fn seen(&self) -> Vec<Seen> {
        self.log.lock().unwrap().clone()
    }
}

async fn handle(mut sock: TcpStream, routes: Arc<HashMap<String, Vec<u8>>>, log: Log) -> std::io::Result<()> {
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
    let mut lines = text.lines();
    let target = lines.next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/").to_string();
    let user_agent = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("user-agent"))
        .map(|(_, v)| v.trim().to_string())
        .unwrap_or_default();
    log.lock().unwrap().push(Seen { target: target.clone(), user_agent });

    let path = target.split('?').next().unwrap_or("").to_string();
    let (status, body) = match routes.get(&path) {
        Some(body) => ("200 OK", body.clone()),
        None => ("404 Not Found", br#"{"error":"not_found","description":"no encontrado"}"#.to_vec()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(&body).await?;
    sock.shutdown().await
}

// ------------------------------------------------------------------- helpers

fn dl() -> Downloader {
    Downloader::new(2).unwrap().with_retries(0)
}

/// Parámetros de la query ya decodificados.
fn query_of(target: &str) -> HashMap<String, String> {
    Url::parse(&format!("http://localhost{target}")).unwrap().query_pairs().into_owned().collect()
}

fn versions_fixture() -> Vec<serde_json::Value> {
    serde_json::from_slice(VERSIONS).unwrap()
}

// --------------------------------------------------------------------- tests

#[tokio::test]
async fn busqueda_sin_filtros_no_envia_facets() {
    let mock = Mock::start(vec![("/v2/search", SEARCH.to_vec())]).await;
    let page = mock.client().search(&dl(), "sodium", &SearchFilter::default(), 2, 0).await.unwrap();

    assert_eq!(page.hits.len(), 2);
    assert_eq!(page.total_hits, 49);
    assert_eq!(page.hits[0].slug, "sodium");
    assert_eq!(page.hits[0].project_id, "AANobbMI");
    assert!(page.hits[0].icon_url.is_some());

    let seen = mock.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].user_agent, kp_download::default_user_agent());
    assert!(seen[0].user_agent.starts_with("KindyrLauncher/") && seen[0].user_agent.contains("github.com/iDontrixss/KindyrLauncher"));
    let q = query_of(&seen[0].target);
    assert_eq!(q.get("query").map(String::as_str), Some("sodium"));
    assert_eq!(q.get("limit").map(String::as_str), Some("2"));
    assert_eq!(q.get("offset").map(String::as_str), Some("0"));
    assert!(!q.contains_key("facets"), "sin filtros no debe haber facets: {}", seen[0].target);
}

#[tokio::test]
async fn busqueda_con_filtros_codifica_facets() {
    let mock = Mock::start(vec![("/v2/search", SEARCH.to_vec())]).await;
    let filter = SearchFilter {
        project_type: Some("mod".into()),
        game_version: Some("1.21.1".into()),
        loader: Some("Fabric".into()),
    };
    mock.client().search(&dl(), "sodium", &filter, 2, 0).await.unwrap();

    let seen = mock.seen();
    // Codificación en la URL cruda: los corchetes y comillas no van literales.
    assert!(
        seen[0].target.contains("facets=%5B%5B%22project_type%3Amod%22%5D"),
        "facets mal codificados: {}",
        seen[0].target
    );
    let q = query_of(&seen[0].target);
    assert_eq!(
        q.get("facets").map(String::as_str),
        Some(r#"[["project_type:mod"],["versions:1.21.1"],["categories:fabric"]]"#)
    );
}

#[tokio::test]
async fn proyecto_por_slug() {
    let mock = Mock::start(vec![("/v2/project/sodium-extra", PROJECT.to_vec())]).await;
    let p = mock.client().project(&dl(), "sodium-extra").await.unwrap();
    assert_eq!(p.id, "PtjYWJkn");
    assert_eq!(p.slug, "sodium-extra");
    assert_eq!(p.title, "Sodium Extra");
    assert_eq!(p.project_type, "mod");
    assert_eq!(mock.seen()[0].target, "/v2/project/sodium-extra");
}

#[tokio::test]
async fn versiones_con_filtros_y_primary_file() {
    let mock = Mock::start(vec![("/v2/project/sodium-extra/version", VERSIONS.to_vec())]).await;
    let versions = mock
        .client()
        .versions(&dl(), "sodium-extra", Some("1.21.1"), Some("Fabric"))
        .await
        .unwrap();

    let q = query_of(&mock.seen()[0].target);
    assert_eq!(q.get("game_versions").map(String::as_str), Some(r#"["1.21.1"]"#));
    assert_eq!(q.get("loaders").map(String::as_str), Some(r#"["fabric"]"#));

    assert_eq!(versions.len(), 2);
    // De más nueva a más antigua.
    assert!(versions[0].date_published > versions[1].date_published);
    let v = &versions[0];
    assert_eq!(v.version_number, "mc1.21.1-0.9.5+fabric");
    assert_eq!(v.version_type, "release");
    assert_eq!(v.loaders, vec!["fabric".to_string()]);
    assert_eq!(v.game_versions, vec!["1.21.1".to_string()]);

    let f = v.primary_file().expect("archivo principal");
    assert_eq!(f.filename, "sodium-extra-fabric-0.9.5+mc1.21.1.jar");
    assert!(f.primary);
    assert_eq!(f.size, 492939);
    assert_eq!(f.sha1.len(), 40);
    assert_eq!(f.sha512.len(), 128);
    assert!(f.url.starts_with("https://cdn.modrinth.com/"));

    let dep = &v.dependencies[1];
    assert_eq!(dep.dependency_type, "required");
    assert_eq!(dep.project_id.as_deref(), Some("AANobbMI"));
    assert!(dep.version_id.is_none());
}

#[tokio::test]
async fn versiones_sin_filtros_no_envian_parametros() {
    let mock = Mock::start(vec![("/v2/project/sodium-extra/version", VERSIONS.to_vec())]).await;
    mock.client().versions(&dl(), "sodium-extra", None, None).await.unwrap();
    assert_eq!(mock.seen()[0].target, "/v2/project/sodium-extra/version");
}

#[tokio::test]
async fn version_por_id() {
    let first = serde_json::to_vec(&versions_fixture()[0]).unwrap();
    let mock = Mock::start(vec![("/v2/version/CmiqMBZT", first)]).await;
    let v = mock.client().version(&dl(), "CmiqMBZT").await.unwrap();
    assert_eq!(v.id, "CmiqMBZT");
    assert_eq!(v.project_id, "PtjYWJkn");
}

#[test]
fn primary_file_sin_marcado_usa_el_primero_y_acepta_hashes_planos() {
    // Formato plano de hashes y ningún archivo marcado como primary.
    let json = r#"{
        "id": "x", "project_id": "p", "name": "n", "version_number": "1",
        "version_type": "beta", "date_published": "2026-01-01T00:00:00Z",
        "files": [
            {"url": "https://cdn.modrinth.com/a.jar", "filename": "a.jar", "size": 1,
             "sha1": "aa", "sha512": "bb"},
            {"url": "https://cdn.modrinth.com/b.jar", "filename": "b.jar", "primary": false,
             "hashes": {"sha1": "cc", "sha512": "dd"}}
        ]
    }"#;
    let v: Version = serde_json::from_str(json).unwrap();
    assert_eq!(v.primary_file().unwrap().filename, "a.jar");
    assert_eq!(v.primary_file().unwrap().sha1, "aa");
    assert_eq!(v.files[1].sha512, "dd");
    assert!(v.dependencies.is_empty());

    let vacio: Version = serde_json::from_str(
        r#"{"id":"x","project_id":"p","name":"n","version_number":"1","version_type":"alpha","date_published":"d"}"#,
    )
    .unwrap();
    assert!(vacio.primary_file().is_none());
}

#[tokio::test]
async fn id_invalido_se_rechaza_sin_peticion() {
    let mock = Mock::start(vec![]).await;
    let client = mock.client();
    let d = dl();
    for bad in ["../etc", "a/b", "", "x?y", "sodium extra", "a%2Fb", "a#b"] {
        assert_eq!(client.project(&d, bad).await.unwrap_err().code, ErrorCode::InvalidMetadata, "project {bad:?}");
        assert_eq!(
            client.versions(&d, bad, None, None).await.unwrap_err().code,
            ErrorCode::InvalidMetadata,
            "versions {bad:?}"
        );
        assert_eq!(client.version(&d, bad).await.unwrap_err().code, ErrorCode::InvalidMetadata, "version {bad:?}");
    }
    assert!(mock.seen().is_empty(), "no debe salir ninguna petición: {:?}", mock.seen());
}

#[tokio::test]
async fn not_found_se_traduce_a_invalid_metadata() {
    let mock = Mock::start(vec![]).await;
    let err = mock.client().project(&dl(), "no-existe").await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidMetadata);
    assert_eq!(err.message, "proyecto no encontrado");
    assert!(!err.retryable);

    let err = mock.client().version(&dl(), "NoExiste").await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidMetadata);
    assert_eq!(err.message, "versión no encontrada");
}

#[tokio::test]
async fn json_malformado_o_inesperado_es_invalid_metadata() {
    let mock = Mock::start(vec![
        ("/v2/project/roto", b"{ no es json".to_vec()),
        ("/v2/project/otro", br#"{"foo": 1}"#.to_vec()),
        ("/v2/search", b"[]".to_vec()),
        ("/v2/project/sodium-extra/version", br#"{"no": "lista"}"#.to_vec()),
    ])
    .await;
    let client = mock.client();
    assert_eq!(client.project(&dl(), "roto").await.unwrap_err().code, ErrorCode::InvalidMetadata);
    assert_eq!(client.project(&dl(), "otro").await.unwrap_err().code, ErrorCode::InvalidMetadata);
    let f = SearchFilter::default();
    assert_eq!(client.search(&dl(), "x", &f, 2, 0).await.unwrap_err().code, ErrorCode::InvalidMetadata);
    assert_eq!(
        client.versions(&dl(), "sodium-extra", None, None).await.unwrap_err().code,
        ErrorCode::InvalidMetadata
    );
}

#[tokio::test]
async fn red_caida_propaga_error_de_red() {
    // Puerto 1 en loopback: conexión rechazada. Sin caché, fetch_json lo reporta como Offline.
    let client = ModrinthClient::with_base_url("http://127.0.0.1:1/v2");
    let err = client.project(&dl(), "sodium").await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Offline);
}

/// Consulta la API real. Ejecutar con: cargo test -p kp-modrinth -- --ignored
#[tokio::test]
#[ignore = "red: consulta api.modrinth.com"]
async fn api_real_sodium_extra() {
    let client = ModrinthClient::new();
    let d = Downloader::new(2).unwrap();
    let filter = SearchFilter {
        project_type: Some("mod".into()),
        game_version: Some("1.21.1".into()),
        loader: Some("fabric".into()),
    };
    let page = client.search(&d, "sodium", &filter, 2, 0).await.unwrap();
    assert!(!page.hits.is_empty());
    let project = client.project(&d, "sodium-extra").await.unwrap();
    assert_eq!(project.slug, "sodium-extra");
    let versions = client.versions(&d, "sodium-extra", Some("1.21.1"), Some("fabric")).await.unwrap();
    assert!(versions.iter().any(|v| v.primary_file().is_some()));
}
