//! Auditoría de estabilidad (STB): cuentas y ajustes en `kp-core`.
//! Aserta el comportamiento DESEADO; falla si el bug existe.
//! Ejecutar: cargo test -p kp-core --test audit_stab_accounts_settings -- --nocapture --test-threads=1
//! (solo Windows: el almacén de cuentas usa DPAPI)

use kp_core::accounts::AccountManager;
use kp_core::kp_auth::AuthEndpoints;
use kp_core::kp_secrets::SecretStore;
use kp_core::kp_types::NullSink;
use kp_core::Core;
use serde_json::json;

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

fn seed_expired_account(root: &std::path::Path) {
    let store = SecretStore::new(root.join("accounts.dat"));
    store
        .save(&json!({
            "accounts": [{
                "id": "0123456789abcdef0123456789abcdef", "name": "Jugador", "xuid": "1",
                "accessToken": "FAKE-ACCESS", "refreshToken": "FAKE-REFRESH",
                "expiresAt": 1000u64, // caducada hace décadas
                "clientId": "00000000402b5328"
            }],
            "active": "0123456789abcdef0123456789abcdef"
        }))
        .unwrap();
}

/// STB-06: el lanzamiento (`run_launch` / `instance_launch`) hace `fresh_active().await?`. Con la cuenta
/// activa caducada y sin red, `fresh_active` devuelve error y el juego NO se lanza, aunque el jugador
/// podría jugar offline (el access token de Minecraft dura ~24 h).
#[cfg(windows)]
#[tokio::test]
async fn expired_token_without_network_blocks_launch() {
    let root = tempfile::tempdir().unwrap();
    seed_expired_account(root.path());
    let mgr = AccountManager::new(root.path(), dead_endpoints()).unwrap();
    let r = mgr.fresh_active_for_launch(&NullSink).await;
    println!("STB-06 fresh_active_for_launch con token caducado y sin red => {:?}", r.as_ref().map(|l| (l.online.is_some(), l.offline_name.clone())).map_err(|e| e.to_string()));
    // Deseado: degradar a offline con el nombre de la cuenta (y aviso) en vez de abortar el lanzamiento.
    let launch = r.expect("sin red no debe abortar el lanzamiento");
    assert!(launch.online.is_none(), "sin red no se puede usar un token caducado");
    assert_eq!(launch.offline_name.as_deref(), Some("Jugador"));
}

/// STB-07: almacén de cuentas ilegible (otro usuario de Windows, DPAPI invalidado, archivo dañado).
/// `list()` y `fresh_active()` devuelven Err => el lanzamiento queda bloqueado, incluso en modo offline.
#[cfg(windows)]
#[tokio::test]
async fn corrupt_accounts_store_blocks_launch() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("accounts.dat"), b"{ esto no es json").unwrap();
    let mgr = AccountManager::new(root.path(), dead_endpoints()).unwrap();
    let r = mgr.fresh_active_for_launch(&NullSink).await;
    println!("STB-07 fresh_active_for_launch con accounts.dat corrupto => {:?}", r.as_ref().map(|l| l.online.is_some()).map_err(|e| e.to_string()));
    assert!(r.is_ok(), "un accounts.dat corrupto impide lanzar incluso con nombre offline");
    let launch = r.unwrap();
    assert!(launch.online.is_none());
    // El archivo ilegible no se borra ni se sustituye.
    assert_eq!(std::fs::read(root.path().join("accounts.dat")).unwrap(), b"{ esto no es json");
}

/// STB-08 (informativo, no reproducido como bug): `settings.json` corrupto se aparta como
/// `settings.json.corrupt-<ts>` y se usa el valor por defecto; no hay panic. Se comprueba que se conserva copia.
#[test]
fn corrupt_settings_is_quarantined_not_panicking() {
    let root = tempfile::tempdir().unwrap();
    let core = Core::new(root.path(), None, 4).unwrap();
    std::fs::write(root.path().join("settings.json"), b"\0\0\0 basura").unwrap();
    let v = core.settings_get().unwrap();
    let backups: Vec<_> = std::fs::read_dir(root.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("settings.json.corrupt-")).collect();
    println!("STB-08 settings corrupto: defaults={} copia_de_seguridad={}", v["maxConcurrentDownloads"], backups.len());
    assert_eq!(backups.len(), 1);
}

/// STB-09: aprobaciones de Java (`approvedJavaBinaries`) y rutas (`javaInstalls`) viven en el mismo
/// `settings.json`. Si se trunca, la copia `settings.json.bak` (último ajuste válido) se restaura y las
/// aprobaciones sobreviven; el archivo dañado queda en cuarentena.
#[test]
fn corrupt_settings_recovers_java_trust_list_from_backup() {
    let root = tempfile::tempdir().unwrap();
    let core = Core::new(root.path(), None, 4).unwrap();
    core.java_approve(r"C:\Java\jdk-21\bin\javaw.exe").unwrap();
    assert_eq!(core.java_approved().unwrap().len(), 1);
    // Truncado a mitad (escritura interrumpida por apagón en un disco sin journaling de datos).
    let raw = std::fs::read(root.path().join("settings.json")).unwrap();
    std::fs::write(root.path().join("settings.json"), &raw[..raw.len() / 2]).unwrap();
    let after = core.java_approved().unwrap();
    println!("STB-09 aprobaciones tras settings.json truncado: {} (antes 1)", after.len());
    assert_eq!(after.len(), 1, "se pierden las aprobaciones de Java sin aviso al usuario");
}
