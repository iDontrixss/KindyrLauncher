//! Renovación de cuentas (kp-core::accounts): candado por cuenta y reautenticación clara.
//! Solo Windows: el almacén de cuentas usa DPAPI.
#![cfg(windows)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use kp_core::accounts::AccountManager;
use kp_core::kp_auth::{AuthEndpoints, CLIENT_ID, MSG_RELOGIN};
use kp_core::kp_secrets::SecretStore;
use kp_core::kp_types::{ErrorCode, NullSink};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const ID: &str = "0123456789abcdef0123456789abcdef";
/// JWT de prueba cuyo payload es {"xuid":"123"} (solo se lee el xuid; no se verifica la firma).
const MC_TOKEN: &str = "h.eyJ4dWlkIjoiMTIzIn0.s";

fn dead_endpoints() -> AuthEndpoints {
    // Puerto 1 en loopback: conexión rechazada al instante (equivale a "sin internet").
    let dead = "http://127.0.0.1:1/x".to_string();
    AuthEndpoints {
        authorize: dead.clone(),
        token: dead.clone(),
        xbox_user: dead.clone(),
        xsts: dead.clone(),
        mc_login: dead.clone(),
        mc_profile: dead.clone(),
        mc_entitlements: dead,
    }
}

fn seed_expired_account(root: &std::path::Path, client_id: &str) {
    SecretStore::new(root.join("accounts.dat"))
        .save(&json!({
            "accounts": [{
                "id": ID, "name": "Jugador", "xuid": "123",
                "accessToken": "FAKE-ACCESS", "refreshToken": "ms-refresh-1",
                "expiresAt": 1000u64, // caducada hace décadas
                "clientId": client_id
            }],
            "active": ID
        }))
        .unwrap();
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Servidor HTTP mínimo que imita la cadena Microsoft -> Xbox -> XSTS -> Minecraft. Cuenta las peticiones
/// al endpoint de token de Microsoft y tarda 200 ms en responder, para que dos renovaciones se solapen.
async fn mock_chain(token_hits: Arc<AtomicUsize>) -> AuthEndpoints {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { return };
            let hits = token_hits.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let head_end = loop {
                    if let Some(p) = find(&buf, b"\r\n\r\n") {
                        break p + 4;
                    }
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                let len: usize = head
                    .lines()
                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                    .unwrap_or(0);
                while buf.len() < head_end + len {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let (status, body) = match path.as_str() {
                    "/token" => {
                        hits.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        ("200 OK", json!({ "access_token": "ms-access-2", "refresh_token": "ms-refresh-2", "expires_in": 3600 }))
                    }
                    "/xbl" => ("200 OK", json!({ "Token": "xbl" })),
                    "/xsts" => ("200 OK", json!({ "Token": "xsts", "DisplayClaims": { "xui": [{ "uhs": "1" }] } })),
                    "/mc" => ("200 OK", json!({ "access_token": MC_TOKEN, "expires_in": 86400 })),
                    "/profile" => ("200 OK", json!({ "id": ID, "name": "Jugador" })),
                    _ => ("404 Not Found", json!({ "error": "no existe" })),
                };
                let payload = body.to_string();
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    AuthEndpoints {
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        xbox_user: format!("{base}/xbl"),
        xsts: format!("{base}/xsts"),
        mc_login: format!("{base}/mc"),
        mc_profile: format!("{base}/profile"),
        mc_entitlements: format!("{base}/entitlements"),
    }
}

/// Dos renovaciones simultáneas de la misma cuenta: Microsoft se llama una sola vez (el segundo espera el
/// candado, relee el almacén y ve la cuenta ya renovada). Antes, cada una usaba el refresh token por separado.
#[tokio::test]
async fn dos_renovaciones_simultaneas_llaman_a_microsoft_una_vez() {
    let root = tempfile::tempdir().unwrap();
    seed_expired_account(root.path(), CLIENT_ID);
    let hits = Arc::new(AtomicUsize::new(0));
    let mgr = AccountManager::new(root.path(), mock_chain(hits.clone()).await).unwrap();
    let (a, b) = tokio::join!(mgr.fresh_active(), mgr.fresh_active());
    let a = a.expect("primera renovación").expect("hay cuenta activa");
    let b = b.expect("segunda renovación").expect("hay cuenta activa");
    println!("refrescos a Microsoft: {}", hits.load(Ordering::SeqCst));
    assert_eq!(hits.load(Ordering::SeqCst), 1, "solo una renovación debe llegar a Microsoft");
    assert_eq!(a.refresh_token, "ms-refresh-2");
    assert_eq!(b.refresh_token, "ms-refresh-2");
    // Y el almacén conserva una sola cuenta, la renovada.
    let list = mgr.list().unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].active);
}

/// Cuenta guardada con el client ID del launcher oficial: no se intenta la red. `fresh_active` pide volver a
/// iniciar sesión (`Auth`); el lanzamiento no se bloquea: va offline con el nombre de la cuenta y avisa.
#[tokio::test]
async fn cuenta_de_otro_client_id_pide_reautenticacion_sin_red() {
    let root = tempfile::tempdir().unwrap();
    seed_expired_account(root.path(), "00000000402b5328");
    let mgr = AccountManager::new(root.path(), dead_endpoints()).unwrap();

    let e = mgr.fresh_active().await.expect_err("debe pedir reautenticación");
    assert_eq!(e.code, ErrorCode::Auth);
    assert_eq!(e.message, MSG_RELOGIN);

    let launch = mgr.fresh_active_for_launch(&NullSink).await.expect("el lanzamiento no se bloquea");
    assert!(launch.online.is_none(), "no debe fingir una sesión online");
    assert_eq!(launch.offline_name.as_deref(), Some("Jugador"));
}

/// Sin red y con cuenta del client ID actual: sigue lanzando offline con el nombre de la cuenta.
#[tokio::test]
async fn sin_red_con_client_id_actual_lanza_offline() {
    let root = tempfile::tempdir().unwrap();
    seed_expired_account(root.path(), CLIENT_ID);
    let mgr = AccountManager::new(root.path(), dead_endpoints()).unwrap();
    let launch = mgr.fresh_active_for_launch(&NullSink).await.expect("sin red no debe abortar");
    assert!(launch.online.is_none());
    assert_eq!(launch.offline_name.as_deref(), Some("Jugador"));
}
