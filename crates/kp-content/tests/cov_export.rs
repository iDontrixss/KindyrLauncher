//! Cobertura de `kp_content::export` (exportación a .mrpack), `kp_content::identify` y `sha512_file`.
//! Todo en carpetas temporales con datos sintéticos. Sin red.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use kp_content::export::{sha512_file, write_mrpack, write_mrpack_report};
use kp_content::identify::{adopt_mod, classify_content, pack_kind, PackKind};
use kp_content::{list_installed, InstalledMod};
use tempfile::TempDir;

fn escribir(p: impl AsRef<Path>, datos: impl AsRef<[u8]>) {
    let p = p.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, datos).unwrap();
}

fn carpeta(p: impl AsRef<Path>) -> PathBuf {
    let p = p.as_ref();
    fs::create_dir_all(p).unwrap();
    p.to_path_buf()
}

/// Nombres de las entradas de un zip.
fn entradas(path: &Path) -> Vec<String> {
    let mut z = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().into_owned()).collect()
}

/// Contenido de una entrada de un zip, si existe.
fn leer_entrada(path: &Path, name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut entry = z.by_name(name).ok()?;
    let mut out = Vec::new();
    entry.read_to_end(&mut out).unwrap();
    Some(out)
}

/// Zip sintético con las entradas dadas (para clasificar jars y paquetes).
fn zip_sintetico(path: &Path, entradas: &[(&str, &[u8])]) {
    let mut z = zip::ZipWriter::new(File::create(path).unwrap());
    let opt = zip::write::SimpleFileOptions::default();
    for (name, data) in entradas {
        z.start_file(*name, opt).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
}

// ---------------------------------------------------------------- sha512

#[test]
fn sha512_file_coincide_con_el_vector_conocido() {
    let tmp = TempDir::new().unwrap();
    let f = tmp.path().join("abc.txt");
    fs::write(&f, b"abc").unwrap();
    // SHA-512("abc") (vector de la especificación FIPS 180-4).
    assert_eq!(
        sha512_file(&f).unwrap(),
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    );
    assert!(sha512_file(&tmp.path().join("no-existe")).is_err());
}

// ---------------------------------------------------------------- export: contenido y exclusiones

#[test]
fn write_mrpack_report_incluye_lo_debido_y_omite_lo_sensible_informando() {
    let tmp = TempDir::new().unwrap();
    let game = carpeta(tmp.path().join("juego"));
    escribir(game.join("mods/a.jar"), b"AAA");
    escribir(game.join("mods/verificado.jar"), b"BBB");
    escribir(game.join("config/ok.toml"), b"x=1");
    escribir(game.join("config/api_token.txt"), b"no-es-un-token-real");
    escribir(game.join("config/Server.PEM"), b"clave");
    escribir(game.join("config/my-secret-stuff.cfg"), b"s");
    escribir(game.join("resourcepacks/rp.zip"), b"RP");
    escribir(game.join("saves/Mundo/level.dat"), b"mundo");
    escribir(game.join("logs/latest.log"), b"log");
    // El destino está dentro de una carpeta exportada: no debe incluirse en el propio pack.
    let dest = game.join("mods/salida.mrpack");

    let verified: HashSet<String> = ["mods/verificado.jar".to_string()].into_iter().collect();
    let index = br#"{"formatVersion":1}"#;
    let report = write_mrpack_report(&dest, index, &game, &verified).unwrap();

    let nombres = entradas(&dest);
    assert!(nombres.contains(&"modrinth.index.json".to_string()));
    assert!(nombres.contains(&"overrides/mods/a.jar".to_string()));
    assert!(nombres.contains(&"overrides/config/ok.toml".to_string()));
    assert!(nombres.contains(&"overrides/resourcepacks/rp.zip".to_string()));
    assert_eq!(leer_entrada(&dest, "overrides/mods/a.jar").unwrap(), b"AAA");
    assert_eq!(leer_entrada(&dest, "modrinth.index.json").unwrap(), index);

    // Lo que no debe entrar.
    assert!(!nombres.iter().any(|n| n == "overrides/mods/verificado.jar"), "lo verificado se referencia, no se copia");
    assert!(!nombres.iter().any(|n| n == "overrides/mods/salida.mrpack"), "el destino no se incluye a sí mismo");
    assert!(!nombres.iter().any(|n| n.starts_with("overrides/mods/salida.mrpack")), "ni su temporal");
    assert!(!nombres.iter().any(|n| n.starts_with("overrides/saves/")), "los mundos no se exportan");
    assert!(!nombres.iter().any(|n| n.starts_with("overrides/logs/")));
    for sensible in ["overrides/config/api_token.txt", "overrides/config/Server.PEM", "overrides/config/my-secret-stuff.cfg"] {
        assert!(!nombres.iter().any(|n| n == sensible), "no debe exportarse {sensible}");
    }

    // Lo omitido se informa (nada en silencio). La verificación no cuenta como omisión.
    assert_eq!(report.written, 3);
    let omitidos: Vec<&str> = report.skipped.iter().map(|s| s.path.as_str()).collect();
    for p in ["config/api_token.txt", "config/Server.PEM", "config/my-secret-stuff.cfg"] {
        assert!(omitidos.contains(&p), "debe informarse {p}: {omitidos:?}");
    }
    assert!(!omitidos.contains(&"mods/verificado.jar"));
    for s in report.skipped.iter().filter(|s| s.path.starts_with("config/")) {
        assert!(s.reason.contains("credenciales"), "motivo claro para {}: {}", s.path, s.reason);
    }

    assert!(!dest.with_file_name("salida.mrpack.part").exists(), "sin temporal tras el éxito");
}

#[test]
fn write_mrpack_sin_carpetas_de_overrides_solo_lleva_el_indice() {
    let tmp = TempDir::new().unwrap();
    let game = carpeta(tmp.path().join("vacio"));
    let dest = tmp.path().join("pack.mrpack");
    let n = write_mrpack(&dest, b"{}", &game, &HashSet::new()).unwrap();
    assert_eq!(n, 0);
    assert_eq!(entradas(&dest), vec!["modrinth.index.json".to_string()]);
}

#[cfg(windows)]
fn enlace_dir(real: &Path, enlace: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    if std::os::windows::fs::symlink_dir(real, enlace).is_ok() {
        return true;
    }
    // Unión (junction): no requiere privilegio. `raw_arg` porque cmd no entiende el escapado de Rust.
    std::process::Command::new("cmd")
        .raw_arg(format!("/C mklink /J \"{}\" \"{}\"", enlace.display(), real.display()))
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(unix)]
fn enlace_dir(real: &Path, enlace: &Path) -> bool {
    std::os::unix::fs::symlink(real, enlace).is_ok()
}

#[test]
fn write_mrpack_no_sigue_enlaces_de_carpeta_hacia_fuera() {
    let tmp = TempDir::new().unwrap();
    let game = carpeta(tmp.path().join("juego"));
    escribir(game.join("mods/a.jar"), b"AAA");
    let fuera = carpeta(tmp.path().join("fuera"));
    escribir(fuera.join("secreto.jar"), b"NO-EXPORTAR");
    if !enlace_dir(&fuera, &game.join("mods/enlace")) {
        eprintln!("AVISO: no se pudo crear el enlace de carpeta; esta prueba no se ha ejecutado");
        return;
    }
    let dest = tmp.path().join("pack.mrpack");
    let report = write_mrpack_report(&dest, b"{}", &game, &HashSet::new()).unwrap();
    let nombres = entradas(&dest);
    assert!(
        !nombres.iter().any(|n| n.contains("secreto.jar")),
        "un enlace de carpeta no puede sacar ficheros de la instancia: {nombres:?}"
    );
    assert_eq!(report.written, 1);
}

// ---------------------------------------------------------------- export: fallos sin dañar lo anterior

#[test]
fn write_mrpack_si_falla_deja_intacto_el_pack_anterior() {
    let tmp = TempDir::new().unwrap();
    let game = carpeta(tmp.path().join("juego"));
    escribir(game.join("mods/a.jar"), b"AAA");
    let dest = tmp.path().join("pack.mrpack");
    fs::write(&dest, b"ANTERIOR").unwrap();
    // Bloqueamos el temporal: crearlo falla y el destino no debe tocarse.
    fs::create_dir(tmp.path().join("pack.mrpack.part")).unwrap();

    assert!(write_mrpack(&dest, b"{}", &game, &HashSet::new()).is_err());
    assert_eq!(fs::read(&dest).unwrap(), b"ANTERIOR", "el .mrpack anterior queda intacto");
}

#[test]
fn write_mrpack_con_destino_en_carpeta_inexistente_falla_sin_temporales() {
    let tmp = TempDir::new().unwrap();
    let game = carpeta(tmp.path().join("juego"));
    let dest = tmp.path().join("no-existe").join("pack.mrpack");
    assert!(write_mrpack_report(&dest, b"{}", &game, &HashSet::new()).is_err());
    assert!(!dest.exists());
}

// ---------------------------------------------------------------- identify: clasificación por contenido

#[test]
fn classify_content_reconoce_jars_por_su_descriptor_y_con_prioridad() {
    let tmp = TempDir::new().unwrap();
    let fabric = tmp.path().join("fabric.jar");
    zip_sintetico(&fabric, &[("fabric.mod.json", b"{}")]);
    assert_eq!(classify_content(&fabric, true).unwrap().kind, "mod");
    assert_eq!(classify_content(&fabric, true).unwrap().loader, Some("fabric"));

    let forge = tmp.path().join("forge.jar");
    zip_sintetico(&forge, &[("META-INF/MODS.TOML", b"")]);
    assert_eq!(classify_content(&forge, true).unwrap().loader, Some("forge"), "la comparación no distingue mayúsculas");

    // Un jar multi-loader trae varios descriptores: gana NeoForge (prioridad del listado).
    let multi = tmp.path().join("multi.jar");
    zip_sintetico(&multi, &[("META-INF/mods.toml", b""), ("META-INF/neoforge.mods.toml", b"")]);
    assert_eq!(classify_content(&multi, true).unwrap().loader, Some("neoforge"));

    let legacy = tmp.path().join("legacy.jar");
    zip_sintetico(&legacy, &[("mcmod.info", b"[]")]);
    assert_eq!(classify_content(&legacy, true).unwrap().loader, Some("forge-legacy"));

    let sin_descriptor = tmp.path().join("lib.jar");
    zip_sintetico(&sin_descriptor, &[("com/ejemplo/Clase.class", b"x")]);
    let s = classify_content(&sin_descriptor, true).unwrap();
    assert_eq!((s.kind, s.loader), ("unknown", None));

    // Un .zip con descriptor de mod no es un mod: solo los .jar se miran así.
    let zip_fabric = tmp.path().join("no-jar.zip");
    zip_sintetico(&zip_fabric, &[("fabric.mod.json", b"{}")]);
    assert_eq!(classify_content(&zip_fabric, false).unwrap().kind, "unknown");
}

#[test]
fn classify_content_distingue_packs_shaders_modpacks_y_datapacks() {
    let tmp = TempDir::new().unwrap();
    let rp = tmp.path().join("rp.zip");
    zip_sintetico(&rp, &[("pack.mcmeta", br#"{"pack":{"pack_format":34,"description":"x"}}"#), ("assets/minecraft/x.json", b"{}")]);
    assert_eq!(classify_content(&rp, false).unwrap().kind, "resourcepack");

    let dp = tmp.path().join("dp.zip");
    zip_sintetico(&dp, &[("pack.mcmeta", br#"{"pack":{"pack_format":48,"description":"x"}}"#), ("data/ejemplo/f.json", b"{}")]);
    assert_eq!(classify_content(&dp, false).unwrap().kind, "datapack", "sin assets/ y con data/ es datapack");

    let mal = tmp.path().join("mal.zip");
    zip_sintetico(&mal, &[("pack.mcmeta", b"{no json"), ("assets/x", b"")]);
    assert_eq!(classify_content(&mal, false).unwrap().kind, "unknown", "pack.mcmeta ilegible");

    let sin_format = tmp.path().join("sin-format.zip");
    zip_sintetico(&sin_format, &[("pack.mcmeta", br#"{"pack":{"description":"x"}}"#), ("assets/x", b"")]);
    assert_eq!(classify_content(&sin_format, false).unwrap().kind, "unknown", "sin pack_format no es un pack");

    let shader = tmp.path().join("sh.zip");
    zip_sintetico(&shader, &[("shaders/final.fsh", b"void main(){}")]);
    assert_eq!(classify_content(&shader, false).unwrap().kind, "shader");

    let vacio_shaders = tmp.path().join("sh-vacio.zip");
    zip_sintetico(&vacio_shaders, &[("shaders/", b"")]);
    assert_eq!(classify_content(&vacio_shaders, false).unwrap().kind, "unknown", "una carpeta vacía no es shader");

    let modpack = tmp.path().join("mp.zip");
    zip_sintetico(&modpack, &[("modrinth.index.json", b"{}"), ("pack.mcmeta", br#"{"pack":{"pack_format":1}}"#)]);
    assert_eq!(classify_content(&modpack, false).unwrap().kind, "modpack", "un modpack completo nunca es contenido individual");

    let no_zip = tmp.path().join("texto.zip");
    fs::write(&no_zip, b"no soy un zip").unwrap();
    let err = classify_content(&no_zip, false).unwrap_err();
    assert_eq!(err.code, kp_types::ErrorCode::InvalidMetadata);
}

#[test]
fn pack_kind_distingue_mrpack_curseforge_y_desconocido() {
    let tmp = TempDir::new().unwrap();
    let mr = tmp.path().join("a.mrpack");
    zip_sintetico(&mr, &[("modrinth.index.json", b"{}")]);
    assert_eq!(pack_kind(&mr).unwrap(), PackKind::Modrinth);

    let cf = tmp.path().join("b.zip");
    zip_sintetico(&cf, &[("manifest.json", b"{}")]);
    assert_eq!(pack_kind(&cf).unwrap(), PackKind::CurseForge);

    let otro = tmp.path().join("c.zip");
    zip_sintetico(&otro, &[("nada.txt", b"x")]);
    assert_eq!(pack_kind(&otro).unwrap(), PackKind::Unknown);

    let roto = tmp.path().join("d.zip");
    fs::write(&roto, b"x").unwrap();
    assert_eq!(pack_kind(&roto).unwrap_err().code, kp_types::ErrorCode::InvalidMetadata);
}

// ---------------------------------------------------------------- identify: adopción en el manifiesto

fn entrada(filename: &str, kind: Option<&str>) -> InstalledMod {
    InstalledMod {
        project_id: "proyecto".into(),
        title: "Proyecto".into(),
        version_id: "v1".into(),
        version_number: "1.0.0".into(),
        filename: filename.into(),
        sha1: "00".into(),
        required_by: None,
        source: Some("modrinth".into()),
        kind: kind.map(str::to_string),
    }
}

#[test]
fn adopt_mod_registra_una_vez_y_separa_por_tipo() {
    let tmp = TempDir::new().unwrap();
    let game = carpeta(tmp.path().join("juego"));
    adopt_mod(&game, entrada("a.jar", None)).unwrap();
    adopt_mod(&game, entrada("a.jar", None)).unwrap();
    assert_eq!(list_installed(&game).unwrap().len(), 1, "mismo archivo y tipo: no se duplica");

    // El mismo nombre como resource pack es otra entrada.
    adopt_mod(&game, entrada("a.jar", Some("resourcepack"))).unwrap();
    assert_eq!(list_installed(&game).unwrap().len(), 2);
}
