//! `fetch_all_bytes`: el avance de un conjunto de archivos se informa en bytes (suave aunque haya un solo
//! archivo grande), nunca retrocede ni pasa del total; sin tamaños conocidos vuelve a contar archivos.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use kp_download::{Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, Event, MemorySink, Unit};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn server(body: Arc<Vec<u8>>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else { break };
            let body = body.clone();
            tokio::spawn(async move {
                let _ = serve(sock, body).await;
            });
        }
    });
    addr
}

async fn serve(mut sock: TcpStream, body: Arc<Vec<u8>>) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    sock.write_all(head.as_bytes()).await?;
    for chunk in body.chunks(32 * 1024) {
        sock.write_all(chunk).await?;
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    sock.shutdown().await
}

fn payload() -> Vec<u8> {
    (0..400 * 1024u32).map(|i| (i.wrapping_mul(7) % 253) as u8).collect()
}

fn progress(sink: &MemorySink) -> Vec<(u64, u64, Unit)> {
    sink.events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            Event::Progress { done, total, unit, .. } => Some((*done, *total, *unit)),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn el_avance_en_bytes_es_gradual_y_termina_en_el_total() {
    let body = Arc::new(payload());
    let addr = server(body.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let sha = hex::encode(Sha1::digest(&*body));
    let items: Vec<DownloadItem> = ["a.bin", "b.bin"]
        .iter()
        .map(|n| DownloadItem {
            url: format!("http://{addr}/{n}"),
            dest: dir.path().join(n),
            checksum: Some(Checksum::Sha1(sha.clone())),
            size: Some(body.len() as u64),
        })
        .collect();
    let sink = MemorySink::default();
    Downloader::new(2).unwrap().fetch_all_bytes(items, "mods", &sink, &CancelToken::new()).await.unwrap();

    let p = progress(&sink);
    assert!(p.len() > 3, "debía haber varios avances intermedios, no uno solo: {p:?}");
    assert!(p.iter().all(|(_, _, u)| *u == Unit::Bytes));
    let total = 2 * body.len() as u64;
    assert!(p.iter().all(|(d, t, _)| *t == total && *d <= total));
    assert!(p.windows(2).all(|w| w[1].0 >= w[0].0), "el avance no debe retroceder: {p:?}");
    assert_eq!(p.last().unwrap().0, total);
    assert!(p.iter().any(|(d, _, _)| *d > 0 && *d < total), "sin avance intermedio");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sin_tamanos_conocidos_cuenta_archivos() {
    let body = Arc::new(payload());
    let addr = server(body.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let items = vec![DownloadItem { url: format!("http://{addr}/x.bin"), dest: dir.path().join("x.bin"), checksum: None, size: None }];
    let sink = MemorySink::default();
    Downloader::new(2).unwrap().fetch_all_bytes(items, "mods", &sink, &CancelToken::new()).await.unwrap();
    let p = progress(&sink);
    assert!(p.iter().all(|(_, _, u)| *u == Unit::Files));
    assert_eq!(p.last().unwrap(), &(1, 1, Unit::Files));
}
