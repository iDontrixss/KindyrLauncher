//! "Actualizar todo" desde la interfaz (`content_updates`): una versión estable no salta a beta/alpha.
//! Contra un servidor HTTP local en 127.0.0.1 que simula la API de Modrinth.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::thread;

use kp_core::kp_instance::Loader;
use kp_core::kp_modrinth::ModrinthClient;
use kp_core::Core;
use serde_json::{json, Value};

fn version(base: &str, id: &str, proyecto: &str, tipo: &str, fecha: &str) -> Value {
    json!({
        "id": id, "project_id": proyecto, "name": id, "version_number": id, "version_type": tipo,
        "game_versions": ["1.21.1"], "loaders": ["fabric"], "date_published": fecha,
        "files": [{ "url": format!("{base}/files/{id}.jar"), "filename": format!("{id}.jar"), "primary": true,
                    "size": 1, "hashes": { "sha1": "00" } }],
        "dependencies": []
    })
}

/// Servidor mínimo: `/v2/project/<p>/version` con las versiones de cada proyecto.
fn servidor() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let b = base.clone();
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
            let path = target.split('?').next().unwrap_or("");
            let (status, body) = match path {
                "/v2/project/alfa/version" => (
                    200,
                    json!([
                        version(&b, "alfa-v4", "alfa", "alpha", "2026-04-01T00:00:00Z"),
                        version(&b, "alfa-v3", "alfa", "beta", "2026-03-01T00:00:00Z"),
                        version(&b, "alfa-v2", "alfa", "release", "2026-02-01T00:00:00Z"),
                        version(&b, "alfa-v1", "alfa", "release", "2026-01-01T00:00:00Z"),
                    ]),
                ),
                // Un resource pack con una beta más nueva que su release: tampoco se ofrece.
                "/v2/project/tex/version" => (
                    200,
                    json!([version(&b, "tex-v2", "tex", "beta", "2026-02-01T00:00:00Z"), version(&b, "tex-v1", "tex", "release", "2026-01-01T00:00:00Z")]),
                ),
                // Quien ya tiene una beta sigue en el canal beta.
                "/v2/project/beta/version" => (
                    200,
                    json!([
                        version(&b, "beta-v3", "beta", "alpha", "2026-03-01T00:00:00Z"),
                        version(&b, "beta-v2", "beta", "beta", "2026-02-01T00:00:00Z"),
                        version(&b, "beta-v1", "beta", "beta", "2026-01-01T00:00:00Z"),
                    ]),
                ),
                _ => (404, json!({})),
            };
            let cuerpo = body.to_string();
            let reason = if status == 200 { "OK" } else { "Not Found" };
            let head = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", cuerpo.len());
            let _ = sock.write_all(head.as_bytes());
            let _ = sock.write_all(cuerpo.as_bytes());
        }
    });
    base
}

fn escribir(p: &Path, datos: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, datos).unwrap();
}

#[tokio::test]
async fn actualizar_todo_no_mete_betas_ni_alphas_a_quien_tiene_una_release() {
    let tmp = tempfile::tempdir().unwrap();
    let mut core = Core::new(tmp.path().join("data"), None, 1).unwrap();
    core.modrinth = ModrinthClient::with_base_url(format!("{}/v2", servidor()));
    let id = core.instances.create("t", "1.21.1", Loader::Fabric, Some("0.18.4"), "fabric-loader-0.18.4-1.21.1", 1024).unwrap().id;
    let game = core.instances.game_dir(&id).unwrap();
    escribir(&game.join("mods/alfa-v1.jar"), b"a1");
    escribir(&game.join("resourcepacks/tex-v1.zip"), b"t1");
    escribir(&game.join("mods/beta-v1.jar"), b"b1");
    std::fs::write(
        game.join("kindyr-content.json"),
        json!({ "version": 1, "requires": {}, "mods": [
            { "projectId": "alfa", "title": "Alfa", "versionId": "alfa-v1", "versionNumber": "alfa-v1", "filename": "alfa-v1.jar", "sha1": "00", "requiredBy": null, "source": "modrinth" },
            { "projectId": "tex", "title": "Tex", "versionId": "tex-v1", "versionNumber": "tex-v1", "filename": "tex-v1.zip", "sha1": "00", "requiredBy": null, "source": "modrinth", "kind": "resourcepack" },
            { "projectId": "beta", "title": "Beta", "versionId": "beta-v1", "versionNumber": "beta-v1", "filename": "beta-v1.jar", "sha1": "00", "requiredBy": null, "source": "modrinth" }
        ] })
        .to_string(),
    )
    .unwrap();

    let updates = core.content_updates(&id).await.unwrap();
    let mut vistos: Vec<(String, String)> = updates
        .iter()
        .map(|u| (u["projectId"].as_str().unwrap().to_string(), u["latestVersionId"].as_str().unwrap().to_string()))
        .collect();
    vistos.sort();
    assert_eq!(
        vistos,
        vec![
            // alfa tenía una release: pasa a la release 2 y no a la beta 3 ni a la alpha 4.
            ("alfa".to_string(), "alfa-v2".to_string()),
            // beta tenía una beta: sigue en betas (la 2) y no salta a la alpha 3.
            ("beta".to_string(), "beta-v2".to_string()),
            // tex tenía una release y la única más nueva es una beta: sin actualización.
        ]
    );
}
