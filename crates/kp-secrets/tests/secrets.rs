use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use kp_secrets::*;
use kp_types::ErrorCode;
use serde::{Deserialize, Serialize};

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Cifra como lo hace safeStorage: "v10" + nonce + texto cifrado + etiqueta.
fn v10_encrypt(key: &[u8; 32], nonce: [u8; 12], plain: &[u8]) -> Vec<u8> {
    let k = Key::<Aes256Gcm>::try_from(&key[..]).unwrap();
    let cipher = Aes256Gcm::new(&k);
    let n = Nonce::<aes_gcm::aes::cipher::consts::U12>::try_from(&nonce[..]).unwrap();
    let ct = cipher.encrypt(&n, plain).unwrap();
    let mut out = b"v10".to_vec();
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
struct Accounts {
    name: String,
    tokens: Vec<String>,
}

fn sample() -> Accounts {
    Accounts { name: "Fixture".into(), tokens: vec!["TOKEN-SECRETO-12345".into(), "REFRESH-SECRETO-67890".into()] }
}

// ---------------------------------------------------------------- DPAPI

#[cfg(windows)]
#[test]
fn protect_roundtrip_y_sin_texto_en_claro() {
    let plain = b"texto-muy-secreto-ABCDEF";
    let blob = protect(plain).unwrap();
    assert!(!contains(&blob, plain));
    assert_eq!(unprotect(&blob).unwrap(), plain);
}

#[cfg(windows)]
#[test]
fn unprotect_basura_es_err() {
    for junk in [&b""[..], &b"basura"[..], &[0u8; 64][..], &[0xFFu8; 300][..]] {
        assert!(unprotect(junk).is_err());
    }
}

// En Unix el cifrado es AES-256-GCM con clave en archivo 0600 (se fuerza `KINDYR_NO_KEYRING` para no tocar
// el llavero real de quien ejecute los tests).
#[cfg(unix)]
fn sin_llavero() {
    std::env::set_var("KINDYR_NO_KEYRING", "1");
}

#[cfg(unix)]
#[test]
fn unix_protect_in_ida_y_vuelta_y_permisos() {
    use std::os::unix::fs::PermissionsExt;
    sin_llavero();
    let dir = tempfile::tempdir().unwrap();
    let plain = b"texto-muy-secreto-ABCDEF";
    let blob = protect_in(dir.path(), plain).unwrap();
    assert!(!contains(&blob, plain));
    assert_eq!(unprotect_in(dir.path(), &blob).unwrap(), plain);
    let key = dir.path().join(".kindyr-keys").join("master.key");
    assert_eq!(std::fs::metadata(&key).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(key.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(unprotect_in(dir.path(), b"basura").is_err());
}

#[cfg(unix)]
#[test]
fn unix_secret_store_ida_y_vuelta_y_permisos() {
    use std::os::unix::fs::PermissionsExt;
    sin_llavero();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts.dat");
    let store = SecretStore::new(&path);
    store.save(&sample()).unwrap();
    let raw = std::fs::read(&path).unwrap();
    assert!(!contains(&raw, b"TOKEN-SECRETO-12345"));
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(store.load::<Accounts>().unwrap(), Some(sample()));
    // Sin el archivo de clave no se puede leer (y no se inventa otra clave).
    std::fs::remove_dir_all(dir.path().join(".kindyr-keys")).unwrap();
    assert!(store.load::<Accounts>().is_err());
}

// ---------------------------------------------------------- SecretStore

#[cfg(windows)]
#[test]
fn store_roundtrip_y_archivo_cifrado() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sub").join("accounts.dat");
    let store = SecretStore::new(&path);
    assert!(store.load::<Accounts>().unwrap().is_none());
    store.save(&sample()).unwrap();
    let on_disk = std::fs::read(&path).unwrap();
    assert!(!contains(&on_disk, b"TOKEN-SECRETO-12345"));
    assert!(!contains(&on_disk, b"REFRESH-SECRETO"));
    let v: serde_json::Value = serde_json::from_slice(&on_disk).unwrap();
    assert_eq!(v["version"], 1);
    assert!(v["protected"].is_string());
    assert_eq!(store.load::<Accounts>().unwrap().unwrap(), sample());
    // sobrescribir no deja temporales
    store.save(&sample()).unwrap();
    let n = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
    assert_eq!(n, 1);
    store.delete().unwrap();
    assert!(!path.exists());
    assert!(store.load::<Accounts>().unwrap().is_none());
    store.delete().unwrap(); // idempotente
}

#[test]
fn store_inexistente_es_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = SecretStore::new(dir.path().join("no-existe.dat"));
    assert!(store.load::<Accounts>().unwrap().is_none());
}

#[test]
fn store_corrupto_o_version_desconocida_es_err_y_no_borra() {
    let dir = tempfile::tempdir().unwrap();
    let cases: [&[u8]; 5] = [
        b"esto no es json",
        br#"{"version":99,"protected":"AAAA"}"#,
        br#"{"version":1}"#,
        br#"{"version":1,"protected":"%%%no-base64%%%"}"#,
        br#"{"version":1,"protected":"AAAAAAAA"}"#,
    ];
    for (i, c) in cases.iter().enumerate() {
        let path = dir.path().join(format!("c{i}.dat"));
        std::fs::write(&path, c).unwrap();
        let err = SecretStore::new(&path).load::<Accounts>().unwrap_err();
        assert_eq!(err.code, ErrorCode::Auth);
        assert_eq!(std::fs::read(&path).unwrap(), *c, "el archivo no debe tocarse");
    }
}

// ------------------------------------------------------ chromium_decrypt

#[test]
fn chromium_decrypt_ok() {
    let key = [7u8; 32];
    let enc = v10_encrypt(&key, [1u8; 12], b"hola");
    assert_eq!(chromium_decrypt(&key, &enc).unwrap(), b"hola");
}

#[test]
fn chromium_decrypt_entradas_invalidas() {
    let key = [7u8; 32];
    let enc = v10_encrypt(&key, [1u8; 12], b"hola");
    // clave de longitud incorrecta
    assert!(chromium_decrypt(&key[..16], &enc).is_err());
    assert!(chromium_decrypt(&[], &enc).is_err());
    // prefijo distinto
    let mut v11 = enc.clone();
    v11[2] = b'1';
    assert!(chromium_decrypt(&key, &v11).is_err());
    // demasiado corto
    assert!(chromium_decrypt(&key, b"v10").is_err());
    assert!(chromium_decrypt(&key, &enc[..3 + 12 + 15]).is_err());
    assert!(chromium_decrypt(&key, b"").is_err());
    // etiqueta alterada
    let mut t = enc.clone();
    let last = t.len() - 1;
    t[last] ^= 1;
    assert!(chromium_decrypt(&key, &t).is_err());
    // texto cifrado alterado
    let mut c = enc.clone();
    c[3 + 12] ^= 1;
    assert!(chromium_decrypt(&key, &c).is_err());
    // clave equivocada
    assert!(chromium_decrypt(&[8u8; 32], &enc).is_err());
}

// ------------------------------------------------- read_electron_accounts

#[test]
fn accounts_inexistente_es_vacio() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read_electron_accounts(dir.path()).unwrap().is_empty());
}

#[test]
fn accounts_array_en_claro() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("ms-accounts.json"), br#"[{"name":"A"},{"name":"B"}]"#).unwrap();
    let v = read_electron_accounts(dir.path()).unwrap();
    assert_eq!(v.len(), 2);
    assert_eq!(v[1]["name"], "B");
}

#[test]
fn accounts_formatos_invalidos_son_err() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("ms-accounts.json");
    for c in [
        &br#"{"version":3,"encrypted":"AAAA"}"#[..],
        br#"{"version":2}"#,
        br#"{"foo":1}"#,
        br#""cadena""#,
        b"no es json",
    ] {
        std::fs::write(&p, c).unwrap();
        assert!(read_electron_accounts(dir.path()).is_err());
    }
}

// ------------------------------------------------ errores sin secretos

#[test]
fn errores_no_contienen_secretos() {
    let key = [0x5Au8; 32];
    let secret = "TOKEN-SECRETO-12345";
    let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let key_b64 = B64.encode(key);
    let enc = v10_encrypt(&key, [3u8; 12], secret.as_bytes());

    let mut errs = vec![];
    // etiqueta alterada, clave equivocada, prefijo, longitud
    let mut t = enc.clone();
    *t.last_mut().unwrap() ^= 1;
    errs.push(chromium_decrypt(&key, &t).unwrap_err());
    errs.push(chromium_decrypt(&[1u8; 32], &enc).unwrap_err());
    errs.push(chromium_decrypt(&key, b"v11xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx").unwrap_err());
    errs.push(chromium_decrypt(&key[..5], &enc).unwrap_err());

    // almacén con JSON válido pero de otra forma: el contenido no debe filtrarse
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.dat");
    std::fs::write(&path, format!(r#"{{"version":1,"protected":"{}"}}"#, B64.encode(secret))).unwrap();
    errs.push(SecretStore::new(&path).load::<Accounts>().unwrap_err());
    #[cfg(windows)]
    {
        let store = SecretStore::new(dir.path().join("t.dat"));
        store.save(&serde_json::json!({ "tokens": secret })).unwrap();
        errs.push(store.load::<Accounts>().unwrap_err());
    }
    std::fs::write(dir.path().join("ms-accounts.json"), format!(r#"{{"version":3,"x":"{secret}"}}"#)).unwrap();
    errs.push(read_electron_accounts(dir.path()).unwrap_err());

    for e in errs {
        let text = format!("{e} {e:?} {}", serde_json::to_string(&e).unwrap());
        assert!(!text.contains(secret), "filtra el secreto: {text}");
        assert!(!text.contains(&key_hex) && !text.contains(&key_b64), "filtra la clave");
    }
}
