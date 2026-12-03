//! Validación de fuentes de skins, de PNG, nombres de archivo y biblioteca local (sin red).

use kp_skins::{sanitize_skin_name, validate_skin_png, validate_skin_source_url, SkinLibrary, MAX_SKIN_BYTES};

/// PNG mínimo con firma e IHDR, de `w` x `h` píxeles (lo que mira `validate_skin_png`).
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v.extend_from_slice(&[0, 0, 0, 0]); // CRC (no se comprueba)
    v
}

// ------------------------------------------------------------ URLs de origen

#[test]
fn acepta_https_de_la_allowlist() {
    for url in [
        "https://mc-heads.net/skin/0123456789abcdef",
        "https://www.mc-heads.net/avatar/abc/48",
        "https://mc-heads.net:443/skin/abc",
        "https://MC-HEADS.net/skin/abc",
    ] {
        assert!(validate_skin_source_url(url).is_ok(), "{url}");
    }
}

#[test]
fn rechaza_hosts_maliciosos_y_parecidos() {
    for url in [
        "https://mc-heads.net.evil.com/skin/x",
        "https://evil.com/mc-heads.net/skin/x",
        "https://evil-mc-heads.net/skin/x",
        "https://sub.mc-heads.net/skin/x",
        "https://127.0.0.1/skin/x",
        "https://localhost/skin/x",
    ] {
        assert!(validate_skin_source_url(url).is_err(), "{url}");
    }
}

#[test]
fn rechaza_http_y_otros_esquemas() {
    for url in ["http://mc-heads.net/skin/x", "ftp://mc-heads.net/skin/x", "file:///etc/passwd", "javascript:alert(1)"] {
        assert!(validate_skin_source_url(url).is_err(), "{url}");
    }
}

#[test]
fn rechaza_credenciales_y_puertos_distintos_de_443() {
    for url in [
        "https://mc-heads.net@evil.com/skin/x",
        "https://user:pass@mc-heads.net/skin/x",
        "https://user@mc-heads.net/skin/x",
        "https://mc-heads.net:8443/skin/x",
        "https://mc-heads.net:80/skin/x",
    ] {
        assert!(validate_skin_source_url(url).is_err(), "{url}");
    }
}

#[test]
fn rechaza_texto_que_no_es_url() {
    for url in ["", "mc-heads.net/skin/x", "not a url", "https://"] {
        assert!(validate_skin_source_url(url).is_err(), "{url:?}");
    }
}

// ------------------------------------------------------------------- PNG

#[test]
fn acepta_64x64_y_64x32() {
    assert!(validate_skin_png(&png(64, 64)).is_ok());
    assert!(validate_skin_png(&png(64, 32)).is_ok());
}

#[test]
fn rechaza_dimensiones_que_no_son_de_skin() {
    for (w, h) in [(32, 32), (128, 128), (64, 48), (63, 64), (64, 0)] {
        assert!(validate_skin_png(&png(w, h)).is_err(), "{w}x{h}");
    }
}

#[test]
fn rechaza_firma_ihdr_y_longitud_incorrectas() {
    let mut bad_sig = png(64, 64);
    bad_sig[0] = 0x88;
    assert!(validate_skin_png(&bad_sig).is_err(), "firma");

    let mut no_ihdr = png(64, 64);
    no_ihdr[12..16].copy_from_slice(b"IDAT");
    assert!(validate_skin_png(&no_ihdr).is_err(), "IHDR");

    assert!(validate_skin_png(&png(64, 64)[..20]).is_err(), "truncado");
    assert!(validate_skin_png(&[]).is_err(), "vacío");
    assert!(validate_skin_png(b"texto cualquiera que no es un png").is_err());
}

#[test]
fn rechaza_mas_de_5_mib() {
    let mut big = png(64, 64);
    big.resize(MAX_SKIN_BYTES + 1, 0);
    assert!(validate_skin_png(&big).is_err());
    big.truncate(MAX_SKIN_BYTES);
    assert!(validate_skin_png(&big).is_ok());
}

// ------------------------------------------------------------ nombres de archivo

#[test]
fn nombres_reservados_de_windows_no_se_usan_tal_cual() {
    for name in ["nul.x", "NUL", "con.txt", "COM1.png", "lpt9.a", "aux.b", "prn"] {
        let s = sanitize_skin_name(name);
        let first = s.split('.').next().unwrap().to_ascii_uppercase();
        assert!(!matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "LPT9"), "{name} -> {s}");
        assert!(s.starts_with("skin-") || !s.contains('.'), "{name} -> {s}");
    }
    assert!(sanitize_skin_name("nul.x").starts_with("skin-"));
    assert_eq!(sanitize_skin_name("con"), "skin-con");
    assert_eq!(sanitize_skin_name("Mi Skin"), "Mi-Skin");
    assert_eq!(sanitize_skin_name("  "), "skin");
    assert_eq!(sanitize_skin_name("COM10"), "COM10");
}

#[test]
fn biblioteca_guarda_sin_temporales_y_lista_solo_pngs() {
    let dir = std::env::temp_dir().join(format!("kp-skins-validation-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let lib = SkinLibrary::new(&dir);
    let saved = lib.add("Prueba", &png(64, 64)).unwrap();
    assert!(saved.file_name.starts_with("Prueba-") && saved.file_name.ends_with(".png"));
    assert!(lib.add("Prueba", &png(32, 32)).is_err(), "PNG inválido no se guarda");
    std::fs::write(dir.join("ajeno.txt"), b"x").unwrap();
    let listed = lib.list().unwrap();
    assert_eq!(listed.len(), 1);
    let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
    assert_eq!(lib.read(&saved.file_name).unwrap(), png(64, 64));
    let _ = std::fs::remove_dir_all(&dir);
}
