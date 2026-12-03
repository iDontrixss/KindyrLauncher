//! Tests de integración con un servidor HTTP local mínimo (127.0.0.1, puerto 0).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kp_download::{file_matches, Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, ErrorCode, Event, MemorySink, NullSink};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

// ------------------------------------------------------------------ servidor

struct Route {
    body: Vec<u8>,
    fail_500: AtomicUsize,
    slow: AtomicBool,
    hits: AtomicUsize,
    /// Estado HTTP fijo (0 = respuesta normal con `body`).
    fixed_status: AtomicUsize,
}

type Routes = Arc<Mutex<HashMap<String, Arc<Route>>>>;
type Ranges = Arc<Mutex<Vec<String>>>;

struct Server {
    addr: SocketAddr,
    routes: Routes,
    ranges: Ranges,
    handle: tokio::task::JoinHandle<()>,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let routes: Routes = Default::default();
        let ranges: Ranges = Default::default();
        let (r, g) = (routes.clone(), ranges.clone());
        let handle = tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let (r, g) = (r.clone(), g.clone());
                tokio::spawn(async move {
                    let _ = handle_conn(sock, r, g).await;
                });
            }
        });
        Server { addr, routes, ranges, handle }
    }

    fn add(&self, path: &str, body: Vec<u8>) -> Arc<Route> {
        let route = Arc::new(Route {
            body,
            fail_500: AtomicUsize::new(0),
            slow: AtomicBool::new(false),
            hits: AtomicUsize::new(0),
            fixed_status: AtomicUsize::new(0),
        });
        self.routes.lock().unwrap().insert(path.to_string(), route.clone());
        route
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }

    async fn stop(self) {
        self.handle.abort();
        let _ = self.handle.await;
    }
}

async fn handle_conn(mut sock: TcpStream, routes: Routes, ranges: Ranges) -> std::io::Result<()> {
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
    let path = lines.next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut range: Option<u64> = None;
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.eq_ignore_ascii_case("range") {
                let v = v.trim().to_string();
                range = v.strip_prefix("bytes=").and_then(|s| s.trim_end_matches('-').parse().ok());
                ranges.lock().unwrap().push(v);
            }
        }
    }
    let route = routes.lock().unwrap().get(&path).cloned();
    let Some(route) = route else {
        sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
        return Ok(());
    };
    route.hits.fetch_add(1, Ordering::SeqCst);
    let fixed = route.fixed_status.load(Ordering::SeqCst);
    if fixed != 0 {
        let head = format!("HTTP/1.1 {fixed} Status
Content-Length: 0
Connection: close

");
        sock.write_all(head.as_bytes()).await?;
        return Ok(());
    }
    if route.fail_500.load(Ordering::SeqCst) > 0 {
        route.fail_500.fetch_sub(1, Ordering::SeqCst);
        sock.write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        return Ok(());
    }
    let total = route.body.len();
    let (head, start) = match range {
        Some(s) if (s as usize) < total => (
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                total - s as usize,
                s,
                total - 1,
                total
            ),
            s as usize,
        ),
        _ => (format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"), 0),
    };
    sock.write_all(head.as_bytes()).await?;
    for chunk in route.body[start..].chunks(8192) {
        sock.write_all(chunk).await?;
        if route.slow.load(Ordering::SeqCst) {
            sock.flush().await?;
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
    sock.shutdown().await
}

// ------------------------------------------------------------------- helpers

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "kp-download-test-{}-{}-{tag}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sha256(d: &[u8]) -> String {
    hex::encode(Sha256::digest(d))
}
fn sha1(d: &[u8]) -> String {
    hex::encode(Sha1::digest(d))
}
fn data(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
}

// --------------------------------------------------------------------- tests

#[tokio::test]
async fn downloads_many_files_with_checksum_then_skips_them() {
    let srv = Server::start().await;
    let tmp = TempDir::new("many");
    let mut items = Vec::new();
    let mut routes = Vec::new();
    for i in 0..6u8 {
        let body = data(5000 + i as usize * 100, i);
        let checksum = if i % 2 == 0 { Checksum::Sha1(sha1(&body)) } else { Checksum::Sha256(sha256(&body)) };
        routes.push(srv.add(&format!("/f{i}"), body.clone()));
        items.push(DownloadItem {
            url: srv.url(&format!("/f{i}")),
            dest: tmp.path().join(format!("sub/dir{i}/f{i}.bin")),
            checksum: Some(checksum),
            size: Some(body.len() as u64),
        });
    }
    let dl = Downloader::new(3).unwrap();
    let sink = MemorySink::default();
    let cancel = CancelToken::new();
    let s = dl.fetch_all(items.clone(), "libraries", &sink, &cancel).await.unwrap();
    assert_eq!((s.total, s.downloaded, s.skipped), (6, 6, 0));
    assert_eq!(s.bytes, (0..6u64).map(|i| 5000 + i * 100).sum::<u64>());
    for it in &items {
        assert!(file_matches(&it.dest, it.checksum.as_ref(), it.size).await);
    }
    {
        let ev = sink.events.lock().unwrap();
        assert!(matches!(ev.first(), Some(Event::StageStarted { stage }) if stage == "libraries"));
        assert!(matches!(ev.last(), Some(Event::StageFinished { .. })));
        assert!(ev.len() <= 10, "demasiados eventos: {}", ev.len());
    }
    // Segunda llamada: todo se salta y no hay peticiones nuevas.
    let s2 = dl.fetch_all(items, "libraries", &NullSink, &cancel).await.unwrap();
    assert_eq!((s2.total, s2.downloaded, s2.skipped, s2.bytes), (6, 0, 6, 0));
    for r in &routes {
        assert_eq!(r.hits.load(Ordering::SeqCst), 1);
    }
    srv.stop().await;
}

#[tokio::test]
async fn wrong_checksum_gives_hash_mismatch_and_no_final_file() {
    let srv = Server::start().await;
    let tmp = TempDir::new("hash");
    let route = srv.add("/bad", data(3000, 1));
    let dest = tmp.path().join("bad.bin");
    let item = DownloadItem {
        url: srv.url("/bad"),
        dest: dest.clone(),
        checksum: Some(Checksum::Sha256("0".repeat(64))),
        size: None,
    };
    let dl = Downloader::new(2).unwrap().with_retries(1);
    let err = dl.fetch_all(vec![item], "x", &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::HashMismatch);
    assert!(!dest.exists());
    assert!(!tmp.path().join("bad.bin.part").exists());
    assert_eq!(route.hits.load(Ordering::SeqCst), 2);
    srv.stop().await;
}

#[tokio::test]
async fn retries_after_server_errors() {
    let srv = Server::start().await;
    let tmp = TempDir::new("retry");
    let body = data(4000, 2);
    let route = srv.add("/flaky", body.clone());
    route.fail_500.store(2, Ordering::SeqCst);
    let item = DownloadItem {
        url: srv.url("/flaky"),
        dest: tmp.path().join("flaky.bin"),
        checksum: Some(Checksum::Sha256(sha256(&body))),
        size: None,
    };
    let dl = Downloader::new(1).unwrap();
    let s = dl.fetch_all(vec![item], "x", &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(s.downloaded, 1);
    assert_eq!(route.hits.load(Ordering::SeqCst), 3);
    srv.stop().await;
}

#[tokio::test]
async fn published_checksum_501_or_404_means_no_checksum_without_retries() {
    let srv = Server::start().await;
    // Maven Central responde 501 ("HTTPS Required") a las URL http; el checksum publicado no existe.
    let s256 = srv.add("/lib/asm-7.0.jar.sha256", Vec::new());
    s256.fixed_status.store(501, Ordering::SeqCst);
    let s1 = srv.add("/lib/asm-7.0.jar.sha1", Vec::new());
    s1.fixed_status.store(501, Ordering::SeqCst);
    let dl = Downloader::new(2).unwrap();
    let got = dl.published_checksum(&srv.url("/lib/asm-7.0.jar"), &CancelToken::new()).await.unwrap();
    assert!(got.is_none());
    assert_eq!(s1.hits.load(Ordering::SeqCst), 1, "501 no se reintenta");
    assert_eq!(s256.hits.load(Ordering::SeqCst), 1, "501 no se reintenta");
    srv.stop().await;
}

#[tokio::test]
async fn published_checksum_uses_sha1_when_sha256_is_missing() {
    let srv = Server::start().await;
    let body = data(64, 9);
    let hex = sha1(&body);
    srv.add("/lib/x.jar.sha1", format!("{hex}  x.jar
").into_bytes());
    let dl = Downloader::new(1).unwrap();
    let got = dl.published_checksum(&srv.url("/lib/x.jar"), &CancelToken::new()).await.unwrap();
    assert!(matches!(got, Some(Checksum::Sha1(ref h)) if *h == hex), "{got:?}");
    srv.stop().await;
}

#[tokio::test]
async fn not_found_is_not_retryable() {
    let srv = Server::start().await;
    let tmp = TempDir::new("404");
    // Ruta registrada con estado 404 fijo: así cada petición queda contada en `hits`.
    let route = srv.add("/nope", Vec::new());
    route.fixed_status.store(404, Ordering::SeqCst);
    let item = DownloadItem { url: srv.url("/nope"), dest: tmp.path().join("n.bin"), checksum: None, size: None };
    let dl = Downloader::new(1).unwrap();
    let err = dl.fetch_one(&item, "x", &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Network);
    assert!(!err.retryable);
    let detail = err.detail.clone().unwrap();
    assert!(detail.contains("/nope") && detail.contains("404"), "{detail}");
    // Un 404 no se reintenta: una sola petición, sin depender del tiempo que tarde.
    assert_eq!(route.hits.load(Ordering::SeqCst), 1, "no debe reintentar");
    srv.stop().await;
}

#[tokio::test]
async fn fetch_one_cancel_keeps_part_and_resumes_with_range() {
    let srv = Server::start().await;
    let tmp = TempDir::new("resume");
    let body = data(200_000, 7);
    let route = srv.add("/big", body.clone());
    route.slow.store(true, Ordering::SeqCst);
    let dest = tmp.path().join("big.bin");
    let part = tmp.path().join("big.bin.part");
    let item = DownloadItem {
        url: srv.url("/big"),
        dest: dest.clone(),
        checksum: Some(Checksum::Sha256(sha256(&body))),
        size: Some(body.len() as u64),
    };
    let dl = Downloader::new(1).unwrap();
    let cancel = CancelToken::new();
    let c2 = cancel.clone();
    // Cancelar en cuanto han llegado bytes al .part (no a un tiempo fijo, que depende de la carga).
    let probe = part.clone();
    tokio::spawn(async move {
        for _ in 0..2000 {
            if std::fs::metadata(&probe).is_ok_and(|m| m.len() > 0) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        c2.cancel();
    });
    let err = dl.fetch_one(&item, "game", &NullSink, &cancel).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert!(!dest.exists());
    let part_len = std::fs::metadata(&part).unwrap().len();
    assert!(part_len > 0 && part_len < body.len() as u64, "part_len={part_len}");

    route.slow.store(false, Ordering::SeqCst);
    let sink = MemorySink::default();
    dl.fetch_one(&item, "game", &sink, &CancelToken::new()).await.unwrap();
    assert_eq!(srv.ranges.lock().unwrap().last().cloned().unwrap(), format!("bytes={part_len}-"));
    assert!(!part.exists());
    assert_eq!(sha256(&std::fs::read(&dest).unwrap()), sha256(&body));
    let ev = sink.events.lock().unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::Progress { unit: kp_types::Unit::Bytes, .. })));
    drop(ev);
    srv.stop().await;
}

#[tokio::test]
async fn resume_without_checksum_starts_from_zero() {
    let srv = Server::start().await;
    let tmp = TempDir::new("nosum");
    let body = data(10_000, 3);
    srv.add("/nosum", body.clone());
    // Un .part de otra versión del recurso: sin checksum no se reanuda.
    std::fs::write(tmp.path().join("x.bin.part"), b"parcial de otra version").unwrap();
    let dest = tmp.path().join("x.bin");
    let item = DownloadItem { url: srv.url("/nosum"), dest: dest.clone(), checksum: None, size: Some(body.len() as u64) };
    let dl = Downloader::new(1).unwrap();
    dl.fetch_one(&item, "x", &NullSink, &CancelToken::new()).await.unwrap();
    assert!(srv.ranges.lock().unwrap().is_empty(), "no debe enviar Range");
    assert_eq!(std::fs::read(&dest).unwrap(), body);
    srv.stop().await;
}

#[tokio::test]
async fn download_larger_than_expected_is_rejected_early() {
    let srv = Server::start().await;
    let tmp = TempDir::new("toolarge");
    srv.add("/big", data(5_000, 4));
    let dest = tmp.path().join("big.bin");
    let item = DownloadItem { url: srv.url("/big"), dest: dest.clone(), checksum: None, size: Some(1_000) };
    let dl = Downloader::new(1).unwrap().with_retries(0);
    let err = dl.fetch_all(vec![item], "x", &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::HashMismatch);
    assert!(!dest.exists());
    assert!(!tmp.path().join("big.bin.part").exists());
    srv.stop().await;
}

#[tokio::test]
async fn fetch_json_caches_and_works_offline() {
    #[derive(serde::Deserialize, Debug, PartialEq)]
    struct Doc {
        name: String,
        n: u32,
    }
    let srv = Server::start().await;
    let tmp = TempDir::new("json");
    srv.add("/doc.json", br#"{"name":"kindyr","n":7}"#.to_vec());
    let url = srv.url("/doc.json");
    let cache = tmp.path().join("cache/doc.json");
    let dl = Downloader::new(1).unwrap().with_retries(1);

    let d: Doc = dl.fetch_json(&url, Some(&cache)).await.unwrap();
    assert_eq!(d, Doc { name: "kindyr".into(), n: 7 });
    assert!(cache.exists());

    srv.stop().await;
    let d: Doc = dl.fetch_json(&url, Some(&cache)).await.unwrap();
    assert_eq!(d.n, 7);

    let missing = tmp.path().join("otra/none.json");
    let err = dl.fetch_json::<Doc>(&url, Some(&missing)).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Offline);
    let err = dl.fetch_json::<Doc>(&url, None).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Offline);
}

#[tokio::test]
async fn invalid_json_is_invalid_metadata() {
    let srv = Server::start().await;
    let tmp = TempDir::new("badjson");
    srv.add("/bad.json", b"{ esto no es json".to_vec());
    let cache = tmp.path().join("c.json");
    let dl = Downloader::new(1).unwrap();
    let err = dl.fetch_json::<serde_json::Value>(&srv.url("/bad.json"), Some(&cache)).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidMetadata);
    assert!(!cache.exists());
    srv.stop().await;
}

#[tokio::test]
async fn fetch_all_cancel_returns_cancelled() {
    let srv = Server::start().await;
    let tmp = TempDir::new("cancelall");
    let mut items = Vec::new();
    for i in 0..4 {
        let r = srv.add(&format!("/s{i}"), data(100_000, i as u8));
        r.slow.store(true, Ordering::SeqCst);
        items.push(DownloadItem {
            url: srv.url(&format!("/s{i}")),
            dest: tmp.path().join(format!("s{i}.bin")),
            checksum: None,
            size: None,
        });
    }
    let dl = Downloader::new(2).unwrap();
    let cancel = CancelToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    });
    let start = Instant::now();
    let err = dl.fetch_all(items.clone(), "assets", &NullSink, &cancel).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert!(start.elapsed() < Duration::from_secs(2));
    for it in &items {
        assert!(!it.dest.exists());
    }
    srv.stop().await;
}
