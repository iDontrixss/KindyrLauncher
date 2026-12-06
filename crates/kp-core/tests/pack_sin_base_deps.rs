//! Un modpack trae su propia Fabric API (con la versión que sus demás mods necesitan). Crear su instancia con las
//! dependencias base dejaba dos jars con el mismo id de mod (`fabric-api-0.141.6` + `fabric-api-0.141.3`) y el juego
//! no arrancaba. Importar un modpack nunca debe instalar Fabric API / QSL aparte, diga lo que diga el ajuste global.
//!
//! Crear la instancia necesita descargar el loader, así que no se puede ejercitar sin red: este test fija en el
//! código que los dos importadores pasan por `create_pack_instance` y que este desactiva las dependencias base.

const LIB: &str = include_str!("../src/lib.rs");

/// Texto del método `name`: hasta su llave de cierre (la primera línea con exactamente 4 espacios y `}`).
fn body_of(name: &str) -> &'static str {
    let start = LIB.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("no se encontró fn {name}"));
    let rest = &LIB[start..];
    let end = rest.find("\n    }").unwrap_or_else(|| panic!("no se encontró el final de fn {name}"));
    &rest[..end]
}

#[test]
fn importar_mrpack_no_instala_dependencias_base() {
    let body = body_of("import_mrpack");
    assert!(body.contains("create_pack_instance("), "import_mrpack debe crear la instancia con create_pack_instance");
    assert!(!body.contains("self.create_instance("), "import_mrpack no puede usar create_instance (instala Fabric API aparte)");
}

#[test]
fn importar_modpack_de_curseforge_no_instala_dependencias_base() {
    let body = body_of("cf_import_modpack");
    assert!(body.contains("create_pack_instance("), "cf_import_modpack debe crear la instancia con create_pack_instance");
    assert!(!body.contains("self.create_instance("), "cf_import_modpack no puede usar create_instance (instala Fabric API aparte)");
}

#[test]
fn crear_instancia_de_modpack_desactiva_las_dependencias_base() {
    let body = body_of("create_pack_instance");
    assert!(body.contains("Some(false)"), "create_pack_instance debe pasar Some(false) a las dependencias base");
}
