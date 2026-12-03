//! Auditoría de estabilidad (STB): selección de Java ignora la arquitectura.
//! Ejecutar: cargo test -p kp-java --test audit_stab_java_arch -- --nocapture

use std::path::PathBuf;

use kp_java::{select, JavaRuntime, JavaSource};

fn rt(arch: &str, version: &str, home: &str) -> JavaRuntime {
    JavaRuntime {
        home: PathBuf::from(home),
        executable: PathBuf::from(home).join("bin").join("javaw.exe"),
        major: 17,
        version: version.into(),
        vendor: Some("Test".into()),
        arch: Some(arch.into()),
        source: JavaSource::System,
    }
}

/// STB-12: `select` elige la versión más alta del major sin mirar `arch`. Un JRE de 32 bits
/// (p. ej. `C:\Program Files (x86)\Java\...`) con un parche más alto gana al de 64 bits y el juego no
/// arranca con -Xmx grandes ("Could not reserve enough space for object heap").
#[test]
fn select_ignores_arch_and_can_pick_32bit() {
    let list = vec![
        rt("x86_64", "17.0.9", r"C:\Program Files\Eclipse Adoptium\jdk-17.0.9"),
        rt("x86", "17.0.12", r"C:\Program Files (x86)\Java\jre-17.0.12"),
    ];
    let chosen = select(&list, 17).unwrap();
    println!("STB-12 elegido: {} arch={:?}", chosen.home.display(), chosen.arch);
    assert_eq!(chosen.arch.as_deref(), Some("x86_64"), "se eligió un Java de 32 bits habiendo uno de 64");
}
