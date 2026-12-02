use kp_skins::validate_username;

#[test]
fn acepta_nombres_validos() {
    for name in ["Notch", "jeb_", "abc", "A_b_C_1234567890", "  Steve  "] {
        assert!(validate_username(name).is_ok(), "{name}");
    }
    assert_eq!(validate_username("  Steve  ").unwrap(), "Steve");
}

#[test]
fn rechaza_nombres_invalidos() {
    for name in ["", "ab", "a b", "esteNombreEsDemasiadoLargo", "ñandú", "a/b", "a..b", "../x", "Notch?x=1", "a\u{0}b"] {
        assert!(validate_username(name).is_err(), "{name:?}");
    }
}
