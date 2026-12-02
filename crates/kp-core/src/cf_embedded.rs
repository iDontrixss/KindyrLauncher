//! Clave de la API de CurseForge embebida y ofuscada (mismo esquema que la versión Electron):
//! base64 -> cada byte `(b - 37) mod 256` -> invertir -> XOR con la clave derivada -> UTF-8 -> trim.
//! El descifrado es perezoso (solo se llama si no hay clave del usuario ni de entorno) y no registra nada.
//! La clave derivada se monta por fragmentos base64 para no aparecer como literal entero.

const ROT: u8 = 37;

/// Fragmentos base64 de `KindyrLauncher-CurseForge-2026`, concatenados al derivar la clave XOR.
const KEY_FRAGMENTS: [&str; 6] = ["S2luZHly", "TGF1bmNoZXI=", "LQ==", "Q3Vyc2VGb3JnZQ==", "LQ==", "MjAyNg=="];

fn base64_value(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Decodificador base64 tolerante (como `Buffer.from(x, 'base64')`): ignora caracteres no válidos.
fn base64_decode(input: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in input.bytes() {
        if c == b'=' {
            break;
        }
        let Some(v) = base64_value(c) else { continue };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn derive_xor_key() -> Vec<u8> {
    KEY_FRAGMENTS.iter().flat_map(|f| base64_decode(f)).collect()
}

/// Descifra el valor `k` de `curseforge-embedded.json`. Devuelve None si está vacío o no es UTF-8 válido.
/// Los buffers intermedios se borran antes de devolver; el resultado es la clave en claro para el cliente.
pub fn decode_obfuscated(k: &str) -> Option<String> {
    if k.is_empty() {
        return None;
    }
    let mut buf = base64_decode(k);
    for b in buf.iter_mut() {
        *b = b.wrapping_sub(ROT);
    }
    buf.reverse();
    let mut key = derive_xor_key();
    if key.is_empty() {
        return None;
    }
    for (i, b) in buf.iter_mut().enumerate() {
        *b ^= key[i % key.len()];
    }
    let text = std::str::from_utf8(&buf).ok().map(|s| s.trim().to_string());
    buf.fill(0);
    key.fill(0);
    text.filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn base64_encode(data: &[u8]) -> String {
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    /// Inversa del descifrado, solo para el test: XOR con la clave, invertir, sumar ROT, base64.
    fn obfuscate_for_test(plain: &str) -> String {
        let key = derive_xor_key();
        let mut buf: Vec<u8> = plain.bytes().enumerate().map(|(i, b)| b ^ key[i % key.len()]).collect();
        buf.reverse();
        for b in buf.iter_mut() {
            *b = b.wrapping_add(ROT);
        }
        base64_encode(&buf)
    }

    #[test]
    fn base64_decode_known_values() {
        assert_eq!(base64_decode("TWFu"), b"Man");
        assert_eq!(base64_decode("TWE="), b"Ma");
        assert_eq!(base64_decode("S2luZHly"), b"Kindyr");
    }

    #[test]
    fn derived_key_matches_launcher_name() {
        assert_eq!(derive_xor_key(), b"KindyrLauncher-CurseForge-2026");
    }

    #[test]
    fn decodes_synthetic_obfuscated_value() {
        // Valor sintético generado por el propio test; nunca es la clave real.
        let synthetic = "SYNTHETIC-TEST-KEY-0123456789";
        let k = obfuscate_for_test(synthetic);
        assert_eq!(decode_obfuscated(&k).as_deref(), Some(synthetic));
    }

    #[test]
    fn empty_or_garbage_yields_none() {
        assert_eq!(decode_obfuscated(""), None);
        assert_eq!(decode_obfuscated("!!!!"), None);
    }
}
