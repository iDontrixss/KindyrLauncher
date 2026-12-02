//! Cifrado de credenciales en reposo, almacén de cuentas y lector del almacén de la versión Electron
//! (safeStorage de Chromium en Windows).
//!
//! En Windows se cifra con DPAPI. En Linux y otros Unix se cifra con AES-256-GCM con una clave aleatoria
//! guardada en el llavero del sistema (si hay) o en un archivo 0600 junto a los datos (ver `unix_backend`).
//!
//! Regla: ningún mensaje de error contiene texto en claro, claves ni tokens.

use std::path::{Path, PathBuf};

use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use kp_types::{ErrorCode, KpError, KpResult};
use serde::{de::DeserializeOwned, Serialize};

mod soft;
#[cfg(unix)]
mod unix_backend;

fn auth(msg: &str) -> KpError {
    KpError::new(ErrorCode::Auth, msg)
}

// ---------------------------------------------------------------- DPAPI

#[cfg(windows)]
mod dpapi {
    use super::*;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn blob_of(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
    }

    /// Copia el resultado de DPAPI y libera el búfer de Windows.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let v = if out.pbData.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec()
        };
        if !out.pbData.is_null() {
            LocalFree(out.pbData as *mut core::ffi::c_void);
        }
        v
    }

    pub fn protect(plaintext: &[u8]) -> KpResult<Vec<u8>> {
        if plaintext.len() > u32::MAX as usize {
            return Err(auth("Datos demasiado grandes para DPAPI."));
        }
        let input = blob_of(plaintext);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: punteros válidos durante la llamada; `out` se libera en `take`.
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(auth("DPAPI no pudo cifrar los datos."));
        }
        Ok(unsafe { take(out) })
    }

    pub fn unprotect(blob: &[u8]) -> KpResult<Vec<u8>> {
        if blob.is_empty() || blob.len() > u32::MAX as usize {
            return Err(auth("DPAPI no pudo descifrar los datos."));
        }
        let input = blob_of(blob);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: igual que en `protect`.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(auth("DPAPI no pudo descifrar los datos (otro usuario o datos dañados)."));
        }
        Ok(unsafe { take(out) })
    }
}

/// Cifra con DPAPI para el usuario actual de Windows (CryptProtectData, sin interfaz).
#[cfg(windows)]
pub fn protect(plaintext: &[u8]) -> KpResult<Vec<u8>> {
    dpapi::protect(plaintext)
}
/// Descifra un blob de DPAPI del usuario actual.
#[cfg(windows)]
pub fn unprotect(blob: &[u8]) -> KpResult<Vec<u8>> {
    dpapi::unprotect(blob)
}

/// Cifra con DPAPI (Windows) o con AES-256-GCM y clave en llavero/archivo (Linux), usando la carpeta de
/// datos por defecto para el archivo de clave. Para una carpeta concreta, `protect_in`.
#[cfg(unix)]
pub fn protect(plaintext: &[u8]) -> KpResult<Vec<u8>> {
    unix_backend::protect_in(&unix_backend::default_key_dir(), plaintext)
}
/// Descifra un blob de `protect` (clave por defecto; ver `protect`).
#[cfg(unix)]
pub fn unprotect(blob: &[u8]) -> KpResult<Vec<u8>> {
    unix_backend::unprotect_in(&unix_backend::default_key_dir(), blob)
}

#[cfg(not(any(windows, unix)))]
fn unsupported() -> KpError {
    KpError::new(ErrorCode::Auth, "Cifrado de secretos no soportado en esta plataforma.")
}
/// Cifrado no soportado en esta plataforma.
#[cfg(not(any(windows, unix)))]
pub fn protect(_plaintext: &[u8]) -> KpResult<Vec<u8>> {
    Err(unsupported())
}
/// Cifrado no soportado en esta plataforma.
#[cfg(not(any(windows, unix)))]
pub fn unprotect(_blob: &[u8]) -> KpResult<Vec<u8>> {
    Err(unsupported())
}

/// Como `protect`, pero el archivo de clave de respaldo (solo Unix) vive dentro de `dir`, junto a los datos.
/// En Windows `dir` se ignora y el blob es DPAPI, igual que `protect`.
pub fn protect_in(dir: &Path, plaintext: &[u8]) -> KpResult<Vec<u8>> {
    #[cfg(unix)]
    {
        unix_backend::protect_in(dir, plaintext)
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        protect(plaintext)
    }
}

/// Como `unprotect`, con la carpeta de la clave de respaldo explícita (ver `protect_in`).
pub fn unprotect_in(dir: &Path, blob: &[u8]) -> KpResult<Vec<u8>> {
    #[cfg(unix)]
    {
        unix_backend::unprotect_in(dir, blob)
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        unprotect(blob)
    }
}

// ---------------------------------------------------------- SecretStore

/// Almacén genérico cifrado en un archivo: `{ "version": 1, "protected": "<base64 del JSON cifrado>" }`
/// (DPAPI en Windows; AES-256-GCM con clave en llavero o archivo 0600 en Linux).
pub struct SecretStore {
    path: PathBuf,
}

impl SecretStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Carpeta del almacén: allí vive también el archivo de clave de respaldo en Unix.
    fn key_dir(&self) -> &Path {
        self.path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
    }

    /// Archivo inexistente -> `Ok(None)`. Corrupto, versión desconocida o indescifrable -> `Err(Auth)`; no borra nada.
    pub fn load<T: DeserializeOwned>(&self) -> KpResult<Option<T>> {
        let raw = match std::fs::read(&self.path) {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(KpError::from_io("No se pudo leer el almacén de secretos", &e)),
        };
        let bad = || auth("El almacén de secretos está dañado o es ilegible.");
        let v: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| bad())?;
        if v.get("version").and_then(|x| x.as_u64()) != Some(1) {
            return Err(auth("Versión desconocida del almacén de secretos."));
        }
        let b64 = v.get("protected").and_then(|x| x.as_str()).ok_or_else(bad)?;
        let blob = B64.decode(b64).map_err(|_| bad())?;
        let json = unprotect_in(self.key_dir(), &blob)?;
        // No se propaga el error de serde: puede citar fragmentos del contenido.
        serde_json::from_slice(&json)
            .map(Some)
            .map_err(|_| auth("El contenido del almacén de secretos no tiene la forma esperada."))
    }

    /// Escritura atómica (temporal en la misma carpeta + rename). El JSON en claro nunca toca el disco.
    pub fn save<T: Serialize>(&self, value: &T) -> KpResult<()> {
        let json = serde_json::to_vec(value)
            .map_err(|_| KpError::new(ErrorCode::Unknown, "No se pudo serializar el valor a guardar."))?;
        let blob = protect_in(self.key_dir(), &json)?;
        let doc = serde_json::json!({ "version": 1, "protected": B64.encode(blob) });
        let out = serde_json::to_vec_pretty(&doc)
            .map_err(|_| KpError::new(ErrorCode::Unknown, "No se pudo serializar el almacén."))?;

        let dir = self.path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir).map_err(|e| KpError::from_io("No se pudo crear la carpeta del almacén", &e))?;
        let name = self.path.file_name().and_then(|n| n.to_str()).unwrap_or("secrets");
        let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            let mut oo = std::fs::OpenOptions::new();
            oo.write(true).create(true).truncate(true);
            // En Unix el almacén nace con permisos 0600 (solo el usuario).
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                oo.mode(0o600);
            }
            let mut f = oo.open(&tmp)?;
            f.write_all(&out)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, &self.path)
        };
        write().map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            KpError::from_io("No se pudo escribir el almacén de secretos", &e)
        })
    }

    /// Borra el archivo; si no existe, no hace nada.
    pub fn delete(&self) -> KpResult<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(KpError::from_io("No se pudo borrar el almacén de secretos", &e)),
        }
    }
}

// ------------------------------------------- Almacén de la versión Electron

const DPAPI_PREFIX: &[u8] = b"DPAPI";
const V10_PREFIX: &[u8] = b"v10";

/// Lee `<user_data_dir>/Local State`, toma `os_crypt.encrypted_key`, quita el prefijo "DPAPI" y lo
/// descifra con DPAPI: devuelve la clave AES-256 (32 bytes).
pub fn chromium_master_key(user_data_dir: &Path) -> KpResult<Vec<u8>> {
    let p = user_data_dir.join("Local State");
    let raw = std::fs::read(&p).map_err(|e| KpError::from_io("No se pudo leer 'Local State'", &e))?;
    let bad = || auth("'Local State' no contiene una clave de cifrado válida.");
    let v: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| bad())?;
    let b64 = v.pointer("/os_crypt/encrypted_key").and_then(|x| x.as_str()).ok_or_else(bad)?;
    let enc = B64.decode(b64).map_err(|_| bad())?;
    let blob = enc
        .strip_prefix(DPAPI_PREFIX)
        .ok_or_else(|| auth("La clave de cifrado no tiene el prefijo DPAPI esperado."))?;
    let key = unprotect(blob)?;
    if key.len() != 32 {
        return Err(auth("La clave de cifrado descifrada no tiene 32 bytes."));
    }
    Ok(key)
}

/// Descifra un valor de safeStorage: "v10" + nonce(12) + texto cifrado + etiqueta(16), AES-256-GCM.
pub fn chromium_decrypt(master_key: &[u8], ciphertext: &[u8]) -> KpResult<Vec<u8>> {
    if master_key.len() != 32 {
        return Err(auth("La clave maestra debe tener 32 bytes."));
    }
    let body = ciphertext
        .strip_prefix(V10_PREFIX)
        .ok_or_else(|| auth("Formato de cifrado desconocido (se esperaba el prefijo v10)."))?;
    if body.len() < 12 + 16 {
        return Err(auth("Datos cifrados demasiado cortos."));
    }
    let (nonce, rest) = body.split_at(12);
    let key = Key::<Aes256Gcm>::try_from(master_key).map_err(|_| auth("La clave maestra debe tener 32 bytes."))?;
    let cipher = Aes256Gcm::new(&key);
    let nonce = Nonce::<aes_gcm::aes::cipher::consts::U12>::try_from(nonce).map_err(|_| auth("Nonce inválido."))?;
    cipher
        .decrypt(&nonce, rest)
        .map_err(|_| auth("No se pudo descifrar: clave incorrecta o datos alterados."))
}

/// Lee `<user_data_dir>/ms-accounts.json`. Inexistente -> `Ok(vec![])`; array en claro (v1) -> tal cual;
/// `{version:2, encrypted}` -> descifrado; otro formato -> `Err`.
pub fn read_electron_accounts(user_data_dir: &Path) -> KpResult<Vec<serde_json::Value>> {
    let p = user_data_dir.join("ms-accounts.json");
    let raw = match std::fs::read(&p) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(KpError::from_io("No se pudo leer 'ms-accounts.json'", &e)),
    };
    let bad = || auth("'ms-accounts.json' tiene un formato no reconocido.");
    let v: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| bad())?;
    match v {
        serde_json::Value::Array(a) => Ok(a),
        serde_json::Value::Object(ref o) if o.get("version").and_then(|x| x.as_u64()) == Some(2) => {
            let b64 = o.get("encrypted").and_then(|x| x.as_str()).ok_or_else(bad)?;
            let enc = B64.decode(b64).map_err(|_| bad())?;
            let key = chromium_master_key(user_data_dir)?;
            let plain = chromium_decrypt(&key, &enc)?;
            match serde_json::from_slice::<serde_json::Value>(&plain) {
                Ok(serde_json::Value::Array(a)) => Ok(a),
                _ => Err(auth("Las cuentas descifradas no son una lista válida.")),
            }
        }
        _ => Err(bad()),
    }
}
