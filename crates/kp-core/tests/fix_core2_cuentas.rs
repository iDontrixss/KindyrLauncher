//! Arreglos F-CORE2 sobre cuentas: almacén corrupto apartado (K-07) y renovación que no resucita cuentas
//! quitadas ni cambia la activa (S3-03). Servidor HTTP local que imita Microsoft -> Xbox -> XSTS -> Minecraft.
//! Solo Windows: el almacén usa DPAPI.
#![cfg(windows)]

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use kp_core::accounts::AccountManager;
use kp_core::kp_auth::{AuthEndpoints, CLIENT_ID};
use kp_core::kp_secrets::SecretStore;
use kp_core::kp_types::ErrorCode;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const ID: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "fedcba9876543210fedcba9876543210";
/// JWT de prueba cuyo payload es {"xuid":"123"} (solo se lee el xuid; no se verifica la firma).
const MC_TOKEN: &str = "h.eyJ4dWlkIjoiMTIzIn0.s";
/// Año 2100 en milisegundos: cuenta válida durante toda la prueba.
const FAR: u64 = 4_102_444_800_000;

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Mismo servidor de prueba que `cuentas_refresco.rs`: `/token` tarda 200 ms, para que una renovación quede abierta.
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

fn account(id: &str, name: &str, expires_at: u64) -> Value {
    json!({
        "id": id, "name": name, "xuid": "123",
        "accessToken": "FAKE-ACCESS", "refreshToken": "ms-refresh-1",
        "expiresAt": expires_at, "clientId": CLIENT_ID
    })
}

fn seed(root: &Path, accounts: Vec<Value>, active: &str) {
    SecretStore::new(root.join("accounts.dat")).save(&json!({ "accounts": accounts, "active": active })).unwrap();
}

/// Archivos de la carpeta que empiezan por `accounts.dat.corrupt-`.
fn apartados(root: &Path) -> Vec<String> {
    std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("accounts.dat.corrupt-"))
        .collect()
}

/// K-07: un accounts.dat ilegible no bloquea el login. Se aparta (sin borrar) y se sigue con un almacén vacío.
#[tokio::test]
async fn login_con_almacen_corrupto_lo_aparta_y_guarda_la_cuenta() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("accounts.dat"), b"basura, no es un almacen").unwrap();
    let mgr = AccountManager::new(root.path(), mock_chain(Arc::new(AtomicUsize::new(0))).await).unwrap();
    assert!(!mgr.store_recovered());
    // Leer sigue informando del error y no toca el archivo.
    assert!(mgr.list().is_err());
    assert!(root.path().join("accounts.dat").is_file());
    assert!(!mgr.store_recovered());

    let public = mgr.finish_login("codigo-de-prueba").await.expect("el login debe completarse");
    assert_eq!(public.name, "Jugador");
    assert!(mgr.store_recovered(), "debe quedar constancia de la recuperación");
    let list = mgr.list().unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].active);

    let movidos = apartados(root.path());
    assert_eq!(movidos.len(), 1, "debe quedar exactamente un archivo apartado: {movidos:?}");
    assert_eq!(std::fs::read(root.path().join(&movidos[0])).unwrap(), b"basura, no es un almacen");
}

/// K-07: quitar y cambiar cuenta funcionan con el almacén dañado (antes devolvían el error de lectura).
#[tokio::test]
async fn quitar_y_cambiar_cuenta_funcionan_con_almacen_corrupto() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("accounts.dat"), b"{ roto").unwrap();
    let mgr = AccountManager::new(root.path(), AuthEndpoints::default()).unwrap();
    mgr.remove(ID).expect("quitar no debe fallar con el almacén dañado");
    assert!(mgr.store_recovered());
    let e = mgr.set_active(ID).expect_err("la cuenta ya no existe tras apartar el almacén");
    assert_eq!(e.code, ErrorCode::Auth);
    assert_eq!(e.message, "Esa cuenta no existe.");
    assert!(mgr.list().unwrap().is_empty());
    assert_eq!(apartados(root.path()).len(), 1);
}

/// S3-03: la cuenta se quita mientras su token se renueva: la renovación no la vuelve a meter.
#[tokio::test]
async fn renovacion_no_vuelve_a_meter_una_cuenta_quitada() {
    let root = tempfile::tempdir().unwrap();
    seed(root.path(), vec![account(ID, "Jugador", 1000), account(OTHER, "Otro", FAR)], ID);
    let hits = Arc::new(AtomicUsize::new(0));
    let mgr = AccountManager::new(root.path(), mock_chain(hits.clone()).await).unwrap();
    let (renovada, _) = tokio::join!(mgr.fresh_active(), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        mgr.remove(ID).unwrap();
    });
    assert!(renovada.unwrap().is_some(), "la renovación devuelve la sesión que ya tenía en curso");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    let list = mgr.list().unwrap();
    let nombres: Vec<_> = list.iter().map(|a| a.account.name.clone()).collect();
    assert_eq!(nombres, ["Otro"], "la cuenta quitada no debe reaparecer");
    assert!(list[0].active);
}

/// S3-03: el usuario cambia de cuenta activa mientras se renueva: la activa no vuelve a cambiar, pero la
/// cuenta renovada se guarda con su token nuevo.
#[tokio::test]
async fn renovacion_no_cambia_la_cuenta_activa() {
    let root = tempfile::tempdir().unwrap();
    seed(root.path(), vec![account(ID, "Jugador", 1000), account(OTHER, "Otro", FAR)], ID);
    let mgr = AccountManager::new(root.path(), mock_chain(Arc::new(AtomicUsize::new(0))).await).unwrap();
    let (renovada, _) = tokio::join!(mgr.fresh_active(), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        mgr.set_active(OTHER).unwrap();
    });
    assert!(renovada.unwrap().is_some());

    let list = mgr.list().unwrap();
    assert_eq!(list.len(), 2);
    let activa: Vec<_> = list.iter().filter(|a| a.active).map(|a| a.account.name.clone()).collect();
    assert_eq!(activa, ["Otro"], "la activa debe seguir siendo la elegida por el usuario");

    // El token renovado sí quedó guardado (en claro no: se lee con el almacén para comprobar la rotación).
    let stored: Value = SecretStore::new(root.path().join("accounts.dat")).load::<Value>().unwrap().unwrap();
    let jugador = stored["accounts"].as_array().unwrap().iter().find(|a| a["id"] == ID).unwrap();
    assert_eq!(jugador["refreshToken"], "ms-refresh-2");
}
