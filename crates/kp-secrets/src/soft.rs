//! Formato del blob cifrado por software (AES-256-GCM) para sistemas sin DPAPI (Linux y otros Unix).
//!
//! Esta parte es independiente del sistema (no toca disco ni procesos), así que se compila y se prueba
//! también en Windows. De dónde sale la clave lo decide `unix_backend`.
//!
//! Formato: `"KPS1"` (4) + esquema (1: clave en el llavero; 2: clave en archivo) + nonce (12) + texto cifrado
//! + etiqueta (16). Los 5 primeros bytes van como datos asociados (AAD): cambiar el esquema invalida el blob.

#![cfg_attr(windows, allow(dead_code))]

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};
use kp_types::KpResult;

use crate::auth;

pub(crate) const MAGIC: &[u8; 4] = b"KPS1";
pub(crate) const SCHEME_KEYRING: u8 = 1;
pub(crate) const SCHEME_FILE: u8 = 2;
const HEADER_LEN: usize = 5;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

fn cipher(key: &[u8; 32]) -> KpResult<Aes256Gcm> {
    let k = Key::<Aes256Gcm>::try_from(&key[..]).map_err(|_| auth("La clave de cifrado debe tener 32 bytes."))?;
    Ok(Aes256Gcm::new(&k))
}

fn nonce_of(n: &[u8]) -> KpResult<Nonce<aes_gcm::aes::cipher::consts::U12>> {
    Nonce::<aes_gcm::aes::cipher::consts::U12>::try_from(n).map_err(|_| auth("Nonce inválido."))
}

/// Cifra `plain` con `key` y `nonce` (que el llamador debe generar aleatorio y no repetir con la misma clave).
pub(crate) fn seal(key: &[u8; 32], scheme: u8, nonce: [u8; NONCE_LEN], plain: &[u8]) -> KpResult<Vec<u8>> {
    let mut head = Vec::with_capacity(HEADER_LEN);
    head.extend_from_slice(MAGIC);
    head.push(scheme);
    let ct = cipher(key)?
        .encrypt(&nonce_of(&nonce)?, Payload { msg: plain, aad: &head })
        .map_err(|_| auth("No se pudieron cifrar los datos."))?;
    let mut out = head;
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Esquema declarado en la cabecera del blob (sin descifrar).
pub(crate) fn scheme_of(blob: &[u8]) -> KpResult<u8> {
    if blob.len() < HEADER_LEN + NONCE_LEN + TAG_LEN || &blob[..4] != MAGIC {
        return Err(auth("Los datos cifrados no tienen un formato reconocido."));
    }
    Ok(blob[4])
}

/// Descifra un blob producido por `seal`.
pub(crate) fn open(key: &[u8; 32], blob: &[u8]) -> KpResult<Vec<u8>> {
    scheme_of(blob)?;
    let (head, rest) = blob.split_at(HEADER_LEN);
    let (nonce, ct) = rest.split_at(NONCE_LEN);
    cipher(key)?
        .decrypt(&nonce_of(nonce)?, Payload { msg: ct, aad: head })
        .map_err(|_| auth("No se pudo descifrar: clave incorrecta o datos alterados."))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7u8; 32];

    #[test]
    fn ida_y_vuelta_sin_texto_en_claro() {
        let plain = b"token-muy-secreto-123";
        let blob = seal(&KEY, SCHEME_FILE, [1u8; 12], plain).unwrap();
        assert!(!blob.windows(plain.len()).any(|w| w == plain));
        assert_eq!(scheme_of(&blob).unwrap(), SCHEME_FILE);
        assert_eq!(open(&KEY, &blob).unwrap(), plain);
    }

    #[test]
    fn clave_incorrecta_o_blob_alterado_falla() {
        let blob = seal(&KEY, SCHEME_FILE, [2u8; 12], b"hola").unwrap();
        assert!(open(&[8u8; 32], &blob).is_err());
        let mut t = blob.clone();
        let last = t.len() - 1;
        t[last] ^= 1;
        assert!(open(&KEY, &t).is_err());
        // Cambiar el esquema de la cabecera invalida la etiqueta (va como AAD).
        let mut s = blob.clone();
        s[4] = SCHEME_KEYRING;
        assert!(open(&KEY, &s).is_err());
    }

    #[test]
    fn basura_y_blobs_cortos_son_err() {
        for junk in [&b""[..], &b"basura"[..], &[0u8; 64][..], &b"KPS1\x02"[..]] {
            assert!(scheme_of(junk).is_err());
            assert!(open(&KEY, junk).is_err());
        }
    }
}
