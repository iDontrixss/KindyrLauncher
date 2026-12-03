//! `valid_dir` solo acepta carpetas locales absolutas: nada de rutas de red ni de dispositivo.

use kp_instance::external::valid_dir;

#[test]
fn valid_dir_acepta_una_carpeta_local_y_rechaza_unc_y_dispositivos() {
    let tmp = tempfile::tempdir().unwrap();
    let local = tmp.path().to_string_lossy().to_string();
    assert!(valid_dir(&local).is_some(), "una carpeta local absoluta vale");
    assert!(valid_dir(&format!("  {local}  ")).is_some(), "se recorta");
    for malo in [
        r"\servidor\recurso\carpeta",
        r"\?\C:\Windows",
        r"\.\pipe\x",
        "//servidor/recurso",
        "",
        "relativa/carpeta",
    ] {
        assert!(valid_dir(malo).is_none(), "debe rechazarse: {malo}");
    }
}
