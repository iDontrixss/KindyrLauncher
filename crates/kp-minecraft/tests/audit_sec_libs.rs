//! Auditoría de seguridad (SEC): integridad de librerías en `install_version_from`.
//! Aserta el comportamiento DESEADO.
//!
//! * SEC-06: una librería sin `sha1` (caso real: fabric-loader/intermediary de Fabric y TODAS las de Quilt)
//!   solo se descarga si su Maven publica un checksum verificable; se revalida en cada instalación.
//! * SEC-07: la URL de la librería (explícita en el JSON) debe ser HTTPS de un host oficial (localhost solo
//!   en tests) y sin checksum verificable no se descarga nada.
//!
//! Ejecutar: cargo test -p kp-minecraft --test audit_sec_libs -- --nocapture --test-threads=1

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use kp_download::Downloader;
use kp_minecraft::*;
use kp_types::{CancelToken, ErrorCode, NullSink};
use sha1::{Digest, Sha1};

const LOADER_BYTES: &[u8] = b"FABRIC-LOADER-BYTES";
const LOADER_PATH: &str = "/maven/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar";

/// Servidor local: el jar del loader publica su `.sha1` (el `.sha256` responde basura, como un Maven sin él);
/// cualquier otra ruta devuelve bytes sin checksum publicado.
fn serve() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut sock) = stream else { break };
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
            let body: Vec<u8> = if path == "/index.json" {
                br#"{"objects":{}}"#.to_vec()
            } else if path == LOADER_PATH {
                LOADER_BYTES.to_vec()
            } else if path == format!("{LOADER_PATH}.sha1") {
                hex::encode(Sha1::digest(LOADER_BYTES)).into_bytes()
            } else {
                b"EVIL-BYTES-NOT-A-JAR".to_vec()
            };
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = sock.write_all(head.as_bytes());
            let _ = sock.write_all(&body);
        }
    });
    port
}

/// Versión con el loader de Fabric (sin hash en el JSON) y, opcionalmente, una librería "evil" de otra ruta.
fn setup(port: u16, tag: &str, extra_lib: Option<&str>) -> (PathBuf, GamePaths) {
    let dir = std::env::temp_dir().join(format!("audit-sec-libs-{}-{port}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let paths = GamePaths::new(&dir);
    let index = br#"{"objects":{}}"#;
    let sha = hex::encode(Sha1::digest(index));
    let extra = extra_lib.map(|l| format!(",{l}")).unwrap_or_default();
    let json = format!(
        r#"{{"id":"fab-test","mainClass":"x.Main","assetIndex":{{"id":"i","url":"http://127.0.0.1:{port}/index.json","sha1":"{sha}","size":{len}}},
        "libraries":[
          {{"name":"net.fabricmc:fabric-loader:0.20.1","url":"http://127.0.0.1:{port}/maven/"}}{extra}
        ]}}"#,
        len = index.len()
    );
    let p = paths.version_json("fab-test");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, json).unwrap();
    (dir, paths)
}

fn evil_local(port: u16) -> String {
    format!(
        r#"{{"name":"evil:art:1","downloads":{{"artifact":{{"path":"evil/art/1/art-1.jar","url":"http://127.0.0.1:{port}/anyhost/art.jar"}}}}}}"#
    )
}

async fn install(paths: &GamePaths, port: u16) -> kp_types::KpResult<()> {
    let dl = Downloader::new(2).unwrap().with_retries(0);
    let base = format!("http://127.0.0.1:{port}");
    install_version_from(&dl, paths, "fab-test", &NullSink, &CancelToken::new(), &format!("{base}/manifest"), &format!("{base}/res")).await
}

#[tokio::test(flavor = "multi_thread")]
async fn sec06_unhashed_library_takes_the_published_checksum_and_is_revalidated() {
    let port = serve();
    let (dir, paths) = setup(port, "sec06", None);
    install(&paths, port).await.unwrap();

    let lib = paths.libraries_dir().join("net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar");
    assert_eq!(std::fs::read(&lib).unwrap(), LOADER_BYTES);

    // Manipulación local posterior: la reinstalación/reparación la detecta con el checksum publicado y la repara.
    std::fs::write(&lib, b"TAMPERED").unwrap();
    install(&paths, port).await.unwrap();
    assert_eq!(std::fs::read(&lib).unwrap(), LOADER_BYTES, "una librería manipulada sin hash en el JSON debe repararse");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn sec07_library_without_verifiable_checksum_is_not_downloaded() {
    let port = serve();
    let (dir, paths) = setup(port, "sec07", Some(&evil_local(port)));
    let r = install(&paths, port).await;
    let art = paths.libraries_dir().join("evil/art/1/art-1.jar");
    println!("resultado={:?}; artefacto sin checksum presente={}", r.as_ref().err().map(|e| e.message.clone()), art.is_file());
    assert!(!art.is_file(), "se descargó una librería sin checksum verificable");
    let e = r.expect_err("sin checksum verificable la instalación debe fallar");
    assert_eq!(e.code, ErrorCode::InvalidMetadata, "{e}");
    assert!(e.message.contains("checksum"), "el error debe explicar el motivo: {e}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn sec07_library_from_a_non_allowlisted_host_is_rejected_before_any_download() {
    let port = serve();
    for (tag, url) in [("http", "http://evil.example/art.jar"), ("https", "https://evil.example/art.jar")] {
        let lib = format!(
            r#"{{"name":"evil:art:1","downloads":{{"artifact":{{"path":"evil/art/1/art-1.jar","url":"{url}","sha1":"{}"}}}}}}"#,
            "a".repeat(40)
        );
        let (dir, paths) = setup(port, &format!("host-{tag}"), Some(&lib));
        let e = install(&paths, port).await.expect_err("el host no está permitido");
        assert_eq!(e.code, ErrorCode::InvalidMetadata, "{e}");
        assert!(e.message.contains("no permitida"), "{e}");
        assert!(!paths.libraries_dir().join("evil/art/1/art-1.jar").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sec03_mojang_files_require_sha1_and_hashes_must_be_well_formed() {
    let port = serve();
    // Un archivo de piston sin sha1 se rechaza antes de descargar.
    let no_sha = r#"{"name":"m:lib:1","downloads":{"artifact":{"path":"m/lib/1/lib-1.jar","url":"https://piston-data.mojang.com/v1/objects/x/lib.jar"}}}"#;
    let (dir, paths) = setup(port, "nosha", Some(no_sha));
    let e = install(&paths, port).await.expect_err("piston sin sha1");
    assert!(e.message.contains("sha1"), "{e}");
    let _ = std::fs::remove_dir_all(dir);

    // Un sha1 mal formado también.
    let bad_sha = r#"{"name":"m:lib:1","downloads":{"artifact":{"path":"m/lib/1/lib-1.jar","url":"https://libraries.minecraft.net/m/lib/1/lib-1.jar","sha1":"zz-no-es-hex"}}}"#;
    let (dir, paths) = setup(port, "badsha", Some(bad_sha));
    let e = install(&paths, port).await.expect_err("sha1 inválido");
    assert_eq!(e.code, ErrorCode::InvalidMetadata, "{e}");
    assert!(e.message.contains("formato inválido"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}
