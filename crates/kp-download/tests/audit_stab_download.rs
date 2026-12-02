//! Auditoría de estabilidad (STB): carreras en la caché de descargas (mismo `.part`).
//! Aserta el comportamiento DESEADO; falla si el bug existe. Imprime la tasa de reproducción.
//! Ejecutar: cargo test -p kp-download --test audit_stab_download -- --nocapture --test-threads=1

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use kp_download::{Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, NullSink};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const ROUNDS: usize = 15;

/// Servidor lento: responde 200 con el cuerpo en trozos de 16 KiB con una pausa entre ellos, ignorando `Range`.
async fn slow_server(body: Arc<Vec<u8>>) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let h = tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else { break };
            let body = body.clone();
            tokio::spawn(async move { let _ = serve(sock, body).await; });
        }
    });
    (addr, h)
}

async fn serve(mut sock: TcpStream, body: Arc<Vec<u8>>) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut tmp).await?;
        if n == 0 { return Ok(()); }
        buf.extend_from_slice(&tmp[..n]);
    }
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    sock.write_all(head.as_bytes()).await?;
    for chunk in body.chunks(16 * 1024) {
        sock.write_all(chunk).await?;
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    sock.shutdown().await
}

fn sha1_hex(data: &[u8]) -> String {
    hex::encode(Sha1::digest(data))
}

fn payload() -> Vec<u8> {
    (0..256 * 1024u32).map(|i| (i.wrapping_mul(31) % 251) as u8).collect()
}

/// STB-05a: dos `fetch_one` simultáneos al mismo destino (p. ej. dos procesos del launcher o dos tareas
/// que comparten una librería) usan el mismo `<dest>.part`: uno trunca/rompe al otro.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_fetch_one_same_dest_share_part_file() {
    let body = Arc::new(payload());
    let (addr, srv) = slow_server(body.clone()).await;
    let dl = Arc::new(Downloader::new(4).unwrap().with_retries(0));
    let mut bad_rounds = 0usize;
    let mut errs = Vec::new();
    for _ in 0..ROUNDS {
        let dir = tempfile::tempdir().unwrap();
        let item = DownloadItem {
            url: format!("http://{addr}/lib.jar"),
            dest: dir.path().join("lib.jar"),
            checksum: Some(Checksum::Sha1(sha1_hex(&body))),
            size: Some(body.len() as u64),
        };
        let cancel = CancelToken::new();
        let (a, b) = {
            let (dl1, it1, c1) = (dl.clone(), item.clone(), cancel.clone());
            let (dl2, it2, c2) = (dl.clone(), item.clone(), cancel.clone());
            let ta = tokio::spawn(async move { dl1.fetch_one(&it1, "t", &NullSink, &c1).await });
            // Segundo descargador arranca con el primero a medias.
            tokio::time::sleep(Duration::from_millis(60)).await;
            let tb = tokio::spawn(async move { dl2.fetch_one(&it2, "t", &NullSink, &c2).await });
            (ta.await.unwrap(), tb.await.unwrap())
        };
        let final_ok = std::fs::read(&item.dest).map(|d| d == *body).unwrap_or(false);
        if a.is_err() || b.is_err() || !final_ok {
            bad_rounds += 1;
            if let Err(e) = &a { errs.push(format!("A: {e}")); }
            if let Err(e) = &b { errs.push(format!("B: {e}")); }
            if !final_ok { errs.push("destino final ausente o corrupto".into()); }
        }
    }
    srv.abort();
    println!("STB-05a rondas con fallo: {bad_rounds}/{ROUNDS}");
    for e in errs.iter().take(4) { println!("   ej.: {e}"); }
    assert_eq!(bad_rounds, 0, "{bad_rounds}/{ROUNDS} rondas con error o archivo corrupto por compartir .part");
}

/// STB-05b: `fetch_all` con el mismo destino repetido en la lista (concurrencia > 1) también comparte `.part`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fetch_all_duplicate_dest_in_items() {
    let body = Arc::new(payload());
    let (addr, srv) = slow_server(body.clone()).await;
    let dl = Downloader::new(6).unwrap().with_retries(0);
    let mut bad_rounds = 0usize;
    let mut errs = Vec::new();
    for _ in 0..ROUNDS {
        let dir = tempfile::tempdir().unwrap();
        let mk = || DownloadItem {
            url: format!("http://{addr}/lib.jar"),
            dest: dir.path().join("libraries").join("lib.jar"),
            checksum: Some(Checksum::Sha1(sha1_hex(&body))),
            size: Some(body.len() as u64),
        };
        let r = dl.fetch_all(vec![mk(), mk()], "libraries", &NullSink, &CancelToken::new()).await;
        let final_ok = std::fs::read(dir.path().join("libraries").join("lib.jar")).map(|d| d == *body).unwrap_or(false);
        if r.is_err() || !final_ok {
            bad_rounds += 1;
            if let Err(e) = &r { errs.push(format!("{e}")); }
        }
    }
    srv.abort();
    println!("STB-05b rondas con fallo: {bad_rounds}/{ROUNDS}");
    for e in errs.iter().take(4) { println!("   ej.: {e}"); }
    assert_eq!(bad_rounds, 0, "{bad_rounds}/{ROUNDS} rondas fallan con un destino duplicado");
}
