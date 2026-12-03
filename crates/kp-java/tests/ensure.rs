//! Tests de `ensure_runtime` con un servidor HTTP local (127.0.0.1, puerto 0). Sin red externa.

use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

use kp_download::Downloader;
use kp_java::{ensure_runtime, ensure_runtime_with_api, JavaSource};
use kp_types::{CancelToken, ErrorCode, Event, MemorySink, NullSink};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

// ------------------------------------------------------------------ servidor

#[derive(Default)]
struct Site {
    routes: Mutex<HashMap<String, Vec<u8>>>,
    hits: Mutex<HashMap<String, usize>>,
}

impl Site {
    fn put(&self, path: &str, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(path.to_string(), body);
    }
    fn hits(&self, path: &str) -> usize {
        self.hits.lock().unwrap().get(path).copied().unwrap_or(0)
    }
}

async fn start(site: Arc<Site>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { break };
            let site = site.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut tmp = [0u8; 1024];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut tmp).await {
                        Ok(n) if n > 0 => head.extend_from_slice(&tmp[..n]),
                        _ => return,
                    }
                }
                let text = String::from_utf8_lossy(&head).into_owned();
                let target = text.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/");
                let path = target.split('?').next().unwrap_or("/").to_string();
                *site.hits.lock().unwrap().entry(path.clone()).or_default() += 1;
                let body = site.routes.lock().unwrap().get(&path).cloned();
                let resp = match body {
                    Some(b) => {
                        let mut r = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                            b.len()
                        )
                        .into_bytes();
                        r.extend(b);
                        r
                    }
                    None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                };
                let _ = sock.write_all(&resp).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    addr
}

const API_PATH: &str = "/v3/assets/latest/17/hotspot";

/// Sirve un paquete `name` con su JSON de Adoptium. `checksum` por defecto es el sha256 real.
async fn serve_package(name: &str, bytes: Vec<u8>, checksum: Option<String>) -> (Arc<Site>, String) {
    let site = Arc::new(Site::default());
    let addr = start(site.clone()).await;
    let base = format!("http://{addr}");
    let sha = checksum.unwrap_or_else(|| hex::encode(Sha256::digest(&bytes)));
    let json = format!(
        r#"[{{"binary":{{"architecture":"x64","heap_size":"normal","image_type":"jre","jvm_impl":"hotspot","os":"windows","package":{{"checksum":"{sha}","checksum_link":"{base}/x.sha256.txt","link":"{base}/files/{name}","name":"{name}","size":{size}}},"project":"jdk"}},"release_name":"jdk-17.0.1+12","vendor":"eclipse","version":{{"major":17,"minor":0,"security":1,"build":12,"openjdk_version":"17.0.1+12","semver":"17.0.1+12"}}}}]"#,
        size = bytes.len()
    );
    site.put(API_PATH, json.into_bytes());
    site.put(&format!("/files/{name}"), bytes);
    (site, base)
}

// ------------------------------------------------------------ paquetes falsos

fn base_entries() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("jdk-17-fake/bin/java.exe", b"fake java.exe".to_vec()),
        ("jdk-17-fake/bin/java", b"fake java".to_vec()),
        (
            "jdk-17-fake/release",
            b"IMPLEMENTOR=\"Test Vendor\"\nOS_ARCH=\"x86_64\"\nJAVA_VERSION=\"17.0.1\"\n".to_vec(),
        ),
    ]
}

fn fake_zip(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    let mut entries: Vec<(String, Vec<u8>)> = base_entries().into_iter().map(|(n, d)| (n.to_string(), d)).collect();
    entries.extend(extra.iter().map(|(n, d)| (n.to_string(), d.to_vec())));
    for (name, data) in entries {
        w.start_file(name, opts).unwrap();
        w.write_all(&data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn fake_tar_gz(extra_symlink: bool) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    for (name, data) in base_entries() {
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(0o755);
        tar.append_data(&mut h, name, &data[..]).unwrap();
    }
    if extra_symlink {
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        h.set_mode(0o777);
        h.set_link_name("../../../etc").unwrap();
        tar.append_data(&mut h, "jdk-17-fake/lib/enlace", std::io::empty()).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

// ------------------------------------------------------------------- utilidades

fn downloader() -> Downloader {
    Downloader::new(2).unwrap().with_retries(0)
}

/// ¿Hay alguna carpeta final `temurin-*` en `managed`?
fn has_final_dirs(managed: &Path) -> bool {
    std::fs::read_dir(managed)
        .map(|rd| rd.filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().starts_with("temurin-")))
        .unwrap_or(false)
}

// ------------------------------------------------------------------------ tests

#[tokio::test]
async fn downloads_verifies_extracts_and_detects_17() {
    let name = "OpenJDK17U-jre_test.zip";
    let (site, base) = serve_package(name, fake_zip(&[]), None).await;
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("runtime");
    let sink = MemorySink::default();

    let rt = ensure_runtime_with_api(&downloader(), &managed, 17, &base, &sink, &CancelToken::new())
        .await
        .expect("debe instalar el runtime");

    assert_eq!(rt.major, 17);
    assert_eq!(rt.version, "17.0.1");
    assert_eq!(rt.source, JavaSource::Managed);
    assert!(rt.home.starts_with(&managed));
    assert!(rt.home.file_name().unwrap().to_string_lossy().starts_with("temurin-17-"));
    assert!(rt.executable.is_file());
    assert!(!managed.join(".downloads").join(name).exists(), "el zip debe borrarse");
    assert!(!managed.join(".staging").exists(), "no deben quedar temporales");
    assert_eq!(site.hits("/files/OpenJDK17U-jre_test.zip"), 1);

    let events = sink.events.lock().unwrap();
    let started = |s: &str| events.iter().any(|e| matches!(e, Event::StageStarted { stage } if stage == s));
    let finished = |s: &str| events.iter().any(|e| matches!(e, Event::StageFinished { stage } if stage == s));
    assert!(started("java-download") && finished("java-download"));
    assert!(started("java-extract") && finished("java-extract"));
}

#[tokio::test]
async fn second_call_uses_managed_runtime_without_network() {
    let name = "OpenJDK17U-jre_test.zip";
    let (site, base) = serve_package(name, fake_zip(&[]), None).await;
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("runtime");
    let cancel = CancelToken::new();

    let first = ensure_runtime_with_api(&downloader(), &managed, 17, &base, &NullSink, &cancel).await.unwrap();
    let api_hits = site.hits(API_PATH);
    let file_hits = site.hits(&format!("/files/{name}"));

    let second = ensure_runtime_with_api(&downloader(), &managed, 17, &base, &NullSink, &cancel).await.unwrap();
    assert_eq!(first, second);
    assert_eq!(site.hits(API_PATH), api_hits, "no debe consultar la API");
    assert_eq!(site.hits(&format!("/files/{name}")), file_hits, "no debe volver a descargar");
}

#[tokio::test]
async fn wrong_sha256_is_hash_mismatch_and_leaves_no_final_folder() {
    let name = "OpenJDK17U-jre_bad.zip";
    let bogus = "0".repeat(64);
    let (_site, base) = serve_package(name, fake_zip(&[]), Some(bogus)).await;
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("runtime");

    let err = ensure_runtime_with_api(&downloader(), &managed, 17, &base, &NullSink, &CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::HashMismatch, "{err}");
    assert!(!has_final_dirs(&managed), "no debe quedar carpeta final");
}

#[tokio::test]
async fn zip_slip_entry_is_rejected_and_nothing_written_outside() {
    let name = "OpenJDK17U-jre_evil.zip";
    let archive = fake_zip(&[("../../../evil-java-test", b"pwned")]);
    let (_site, base) = serve_package(name, archive, None).await;
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("runtime");

    let err = ensure_runtime_with_api(&downloader(), &managed, 17, &base, &NullSink, &CancelToken::new())
        .await
        .unwrap_err();
    assert!(err.message.contains("ruta no permitida"), "{err}");
    assert!(!tmp.path().join("evil-java-test").exists(), "escritura fuera del destino");
    assert!(!managed.join("evil-java-test").exists());
    assert!(!has_final_dirs(&managed));
}

#[tokio::test]
async fn unknown_major_is_java_missing() {
    let site = Arc::new(Site::default());
    let addr = start(site.clone()).await;
    site.put("/v3/assets/latest/99/hotspot", b"[]".to_vec());
    let tmp = tempfile::tempdir().unwrap();

    let err = ensure_runtime_with_api(
        &downloader(),
        &tmp.path().join("runtime"),
        99,
        &format!("http://{addr}"),
        &NullSink,
        &CancelToken::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::JavaMissing, "{err}");
    assert!(err.message.contains("99"), "{}", err.message);
}

#[tokio::test]
async fn cancelled_before_start_creates_nothing() {
    let (_site, base) = serve_package("OpenJDK17U-jre_test.zip", fake_zip(&[]), None).await;
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("runtime");
    let cancel = CancelToken::new();
    cancel.cancel();

    let err = ensure_runtime_with_api(&downloader(), &managed, 17, &base, &NullSink, &cancel).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert!(!has_final_dirs(&managed));
}

#[tokio::test]
async fn tar_gz_package_is_extracted_on_any_platform() {
    let name = "OpenJDK17U-jre_test.tar.gz";
    let (_site, base) = serve_package(name, fake_tar_gz(false), None).await;
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("runtime");

    let rt = ensure_runtime_with_api(&downloader(), &managed, 17, &base, &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert_eq!(rt.major, 17);
    assert_eq!(rt.version, "17.0.1");
    assert!(rt.executable.is_file());
}

#[tokio::test]
async fn tar_gz_symlink_is_rejected() {
    let name = "OpenJDK17U-jre_link.tar.gz";
    let (_site, base) = serve_package(name, fake_tar_gz(true), None).await;
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("runtime");

    let err = ensure_runtime_with_api(&downloader(), &managed, 17, &base, &NullSink, &CancelToken::new())
        .await
        .unwrap_err();
    assert!(err.message.contains("enlaces no permitidos"), "{err}");
    assert!(!has_final_dirs(&managed));
}

/// S4-07: dos instalaciones simultáneas del mismo major no se pisan; el paquete se descarga una sola vez.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_installs_of_the_same_major_download_once() {
    let name = "OpenJDK17U-jre_test.zip";
    let (site, base) = serve_package(name, fake_zip(&[]), None).await;
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("runtime");
    let (d1, d2) = (downloader(), downloader());
    let (c1, c2) = (CancelToken::new(), CancelToken::new());

    let (a, b) = tokio::join!(
        ensure_runtime_with_api(&d1, &managed, 17, &base, &NullSink, &c1),
        ensure_runtime_with_api(&d2, &managed, 17, &base, &NullSink, &c2),
    );
    let (a, b) = (a.expect("primera instalación"), b.expect("segunda instalación"));
    assert_eq!(a, b);
    assert_eq!(site.hits(&format!("/files/{name}")), 1, "el segundo debe reutilizar el runtime ya instalado");
    assert!(!managed.join(".staging").exists(), "no deben quedar temporales");
}

/// S4-01: el enlace de descarga de Adoptium solo puede apuntar a GitHub (o a localhost en tests).
#[tokio::test]
async fn package_link_from_an_untrusted_host_is_rejected() {
    let name = "OpenJDK17U-jre_evil.zip";
    let (site, base) = serve_package(name, fake_zip(&[]), None).await;
    let json = String::from_utf8(site.routes.lock().unwrap().get(API_PATH).unwrap().clone())
        .unwrap()
        .replace(&format!("{base}/files/{name}"), "https://evil.example/OpenJDK17U-jre_evil.zip");
    site.put(API_PATH, json.into_bytes());
    let tmp = tempfile::tempdir().unwrap();
    let managed = tmp.path().join("runtime");

    let err = ensure_runtime_with_api(&downloader(), &managed, 17, &base, &NullSink, &CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidMetadata, "{err}");
    assert!(err.message.contains("enlace"), "{err}");
    assert_eq!(site.hits(&format!("/files/{name}")), 0);
    assert!(!has_final_dirs(&managed));
}

/// Prueba real contra Adoptium (requiere red). Ejecutar con `cargo test -p kp-java -- --ignored`.
#[ignore = "red real: descarga Temurin 17 de Adoptium"]
#[tokio::test]
async fn real_adoptium_17() {
    let tmp = tempfile::tempdir().unwrap();
    let rt = ensure_runtime(&Downloader::new(4).unwrap(), tmp.path(), 17, &NullSink, &CancelToken::new())
        .await
        .expect("descarga real de Temurin 17");
    assert_eq!(rt.major, 17);
    assert!(rt.executable.is_file());
}
