//! Pruebas de los arreglos del importador de launchers: K-32 (S5-07 y S5-09: exclusiones solo en la raíz de
//! la carpeta de juego, omisiones informadas, total sin tope), S5-10 (medición compartida), S5-21 (nombres
//! truncados antes de comprobar) y S5-06 (corte multibyte en `lastVersionId`). Datos sintéticos en carpetas
//! temporales; sin red ni launchers reales.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use kp_instance::external::{import_copy, list_instances, ExternalEntry, ExternalProgress, ImportSelection, ImportSpec, ImportedInstance};
use kp_instance::{InstanceStore, Loader};
use kp_types::CancelToken;
use serde_json::json;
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

fn por_id<'a>(entradas: &'a [ExternalEntry], id: &str) -> &'a ExternalEntry {
    entradas.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("falta la entrada {id}"))
}

/// Enlace a carpeta. En Windows, si no hay privilegio para enlaces simbólicos, prueba una unión (`mklink /J`).
/// `false` si no se pudo crear ninguno (la parte que lo necesita se omite con aviso).
#[cfg(windows)]
fn enlace_dir(real: &Path, enlace: &Path) -> bool {
    if std::os::windows::fs::symlink_dir(real, enlace).is_ok() {
        return true;
    }
    use std::os::windows::process::CommandExt;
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

fn spec(nombre: &str) -> ImportSpec {
    ImportSpec {
        name: nombre.into(),
        mc_version: "1.20.1".into(),
        loader: Loader::Fabric,
        loader_version: Some("0.15.0".into()),
        version_id: "fabric-loader-0.15.0-1.20.1".into(),
        source: Some("external:prism".into()),
        memory_mb: 4096,
    }
}

fn importar(store: &InstanceStore, nombre: &str, juego: &Path) -> ImportedInstance {
    import_copy(store, &spec(nombre), juego, &ImportSelection::default(), &|_| {}, &CancelToken::new())
        .unwrap_or_else(|e| panic!("la importación debe funcionar: {e:?}"))
}

// ---------------------------------------------------------------- K-32: exclusiones solo en la raíz

#[test]
fn exclusiones_solo_en_la_raiz_no_dentro_de_mundos_ni_de_config() {
    let tmp = TempDir::new().unwrap();
    let juego = carpeta(tmp.path().join("origen/minecraft"));
    escribir(juego.join("saves/Temp/level.dat"), b"mundo"); // 5
    escribir(juego.join("saves/cache/region.mca"), b"cache!"); // 6
    escribir(juego.join("config/cache/x.cfg"), b"c=1"); // 3
    escribir(juego.join("config/logs/y.cfg"), b"l=2"); // 3
    escribir(juego.join("mods/tmp/z.jar"), b"zz"); // 2
    escribir(juego.join("mods/a.jar"), b"AAAA"); // 4
    escribir(juego.join("logs/latest.log"), b"log"); // raíz, no seleccionada
    let store = InstanceStore::new(tmp.path().join("store"));

    let r = importar(&store, "Mundos", &juego);
    let out = store.game_dir(&r.instance.id).unwrap();
    for rel in ["saves/Temp/level.dat", "saves/cache/region.mca", "config/cache/x.cfg", "config/logs/y.cfg", "mods/tmp/z.jar", "mods/a.jar"] {
        assert!(out.join(rel).is_file(), "debe copiarse: {rel}");
    }
    assert!(!out.join("logs").exists(), "logs de la raíz no está seleccionado");
    assert_eq!(r.copied_bytes, 5 + 6 + 3 + 3 + 2 + 4);
    assert!(r.skipped.is_empty(), "nada se omite aquí: {:?}", r.skipped);
}

// ---------------------------------------------------------------- K-32: lo omitido se informa

#[test]
fn enlaces_y_uniones_omitidos_se_informan_y_no_se_siguen() {
    let tmp = TempDir::new().unwrap();
    let juego = carpeta(tmp.path().join("origen/minecraft"));
    escribir(juego.join("mods/a.jar"), b"AAAA");
    escribir(juego.join("options.txt"), b"fov:70");
    escribir(juego.join("saves/Mundo/level.dat"), b"nivel");
    let fuera = carpeta(tmp.path().join("fuera"));
    escribir(fuera.join("secreto.txt"), b"no debe copiarse");
    let config_enlazada = enlace_dir(&fuera, &juego.join("config"));
    let mundo_enlazado = enlace_dir(&fuera, &juego.join("saves/enlace"));
    if !config_enlazada {
        eprintln!("AVISO: no se pudo crear el enlace de config/; esa parte no se ha probado");
    }
    if !mundo_enlazado {
        eprintln!("AVISO: no se pudo crear el enlace saves/enlace; esa parte no se ha probado");
    }
    let store = InstanceStore::new(tmp.path().join("store"));

    let r = importar(&store, "Enlaces", &juego);
    let out = store.game_dir(&r.instance.id).unwrap();
    assert_eq!(fs::read(out.join("mods/a.jar")).unwrap(), b"AAAA");
    assert_eq!(fs::read(out.join("saves/Mundo/level.dat")).unwrap(), b"nivel");
    assert!(!out.join("saves/enlace/secreto.txt").exists(), "no se cuela nada del destino del enlace");
    if config_enlazada {
        assert!(!out.join("config").exists(), "config/ enlazada no se copia");
        assert!(
            r.skipped.iter().any(|s| s.starts_with("config ") && s.contains("enlace")),
            "config/ omitida debe figurar en skipped: {:?}",
            r.skipped
        );
    }
    if mundo_enlazado {
        assert!(!out.join("saves/enlace").exists());
        assert!(
            r.skipped.iter().any(|s| s.starts_with("saves/enlace ")),
            "el enlace dentro de saves debe figurar en skipped: {:?}",
            r.skipped
        );
    }
}

// ---------------------------------------------------------------- K-32 / S5-09: total planificado = copiado

#[test]
fn total_planificado_coincide_con_lo_copiado_aunque_haya_mas_de_20000_entradas() {
    let tmp = TempDir::new().unwrap();
    let juego = carpeta(tmp.path().join("origen/minecraft"));
    // Más entradas que el tope del recorrido de tamaño del listado (20 000).
    let grande = carpeta(juego.join("saves/Grande"));
    for i in 0..20_050u32 {
        fs::write(grande.join(format!("f{i:05}.bin")), b"x").unwrap();
    }
    escribir(juego.join("mods/a.jar"), b"AAAA");
    let store = InstanceStore::new(tmp.path().join("store"));

    let eventos: Mutex<Vec<ExternalProgress>> = Mutex::new(Vec::new());
    let progreso = |p: ExternalProgress| eventos.lock().unwrap().push(p);
    let r = import_copy(&store, &spec("Grande"), &juego, &ImportSelection::default(), &progreso, &CancelToken::new())
        .expect("la importación debe funcionar");

    assert_eq!(r.copied_bytes, 20_050 + 4);
    let eventos = eventos.into_inner().unwrap();
    assert!(!eventos.is_empty());
    for e in &eventos {
        assert!(e.done_bytes <= e.total_bytes, "el progreso nunca supera el total: {} > {}", e.done_bytes, e.total_bytes);
    }
    let ultimo = eventos.last().unwrap();
    assert_eq!(ultimo.stage, "done");
    assert_eq!(ultimo.total_bytes, r.copied_bytes, "el total planificado es exactamente lo copiado");
    assert_eq!(ultimo.done_bytes, r.copied_bytes);
}

// ---------------------------------------------------------------- K-32 / S5-10: listado

#[test]
fn listado_mide_la_raiz_sin_cachés_y_reutiliza_la_medicion_compartida() {
    let tmp = TempDir::new().unwrap();
    let mc = carpeta(tmp.path().join(".minecraft"));
    let perfiles = json!({"profiles": {
        "p1": {"name": "Uno", "lastVersionId": "1.20.1"},
        "p2": {"name": "Dos", "lastVersionId": "1.20.1"},
        "p3": {"name": "Tres", "lastVersionId": "1.20.1"}
    }})
    .to_string();
    escribir(mc.join("launcher_profiles.json"), &perfiles);
    escribir(mc.join("mods/a.jar"), b"0123456789"); // 10
    escribir(mc.join("saves/Temp/level.dat"), b"nivel"); // 5: un mundo llamado Temp sí cuenta
    escribir(mc.join("logs/big.log"), vec![0u8; 1000]); // raíz: no cuenta
    escribir(mc.join("temp/t.bin"), vec![0u8; 500]); // raíz: no cuenta
    escribir(mc.join("crash-reports/c.txt"), vec![0u8; 300]); // raíz: no cuenta

    let esperado = perfiles.len() as u64 + 10 + 5;
    let l = list_instances("official", &mc);
    assert!(l.error.is_none(), "{:?}", l.error);
    assert_eq!(l.instances.len(), 3);
    for e in &l.instances {
        assert!(e.shared, "sin gameDir comparten la raíz");
        assert_eq!(e.size_bytes, Some(esperado), "perfil {}", e.id);
        assert!(!e.size_truncated);
    }
}

// ---------------------------------------------------------------- S5-21: nombres

#[test]
fn nombres_se_truncan_antes_de_comprobar_y_no_distinguen_mayusculas() {
    let tmp = TempDir::new().unwrap();
    let juego = carpeta(tmp.path().join("origen/minecraft"));
    escribir(juego.join("mods/a.jar"), b"A");
    let store = InstanceStore::new(tmp.path().join("store"));

    // 66 caracteres: el límite es 64, así que los dos primeros nombres coinciden tras truncar.
    let largo = format!("{}AAAAAA", "x".repeat(60));
    let a = importar(&store, &largo, &juego);
    assert_eq!(a.instance.name, format!("{}AAAA", "x".repeat(60)));
    let b = importar(&store, &largo, &juego);
    assert_eq!(b.instance.name, format!("{} (2)", "x".repeat(60)), "el sufijo entra dentro del límite");
    assert_eq!(b.instance.name.chars().count(), 64);
    let c = importar(&store, &largo, &juego);
    assert_eq!(c.instance.name, format!("{} (3)", "x".repeat(60)));

    let m1 = importar(&store, "Mixta", &juego);
    let m2 = importar(&store, "MIXTA", &juego);
    assert_eq!(m1.instance.name, "Mixta");
    assert_eq!(m2.instance.name, "MIXTA (2)", "Windows no distingue mayúsculas en los nombres");
}

// ---------------------------------------------------------------- S5-06: multibyte

#[test]
fn lastversionid_con_caracteres_multibyte_no_hace_panic() {
    let tmp = TempDir::new().unwrap();
    let mc = carpeta(tmp.path().join(".minecraft"));
    escribir(
        mc.join("launcher_profiles.json"),
        json!({"profiles": {
            "raro": {"name": "Raro", "lastVersionId": "é1.20-forge-47.1.0"},
            "raro2": {"name": "Raro2", "lastVersionId": "ñé1.20.1-forge-47.2.0"},
            "ok": {"name": "Ok", "lastVersionId": "1.20.1-forge-47.2.0"}
        }})
        .to_string(),
    );
    let l = list_instances("official", &mc);
    assert!(l.error.is_none(), "{:?}", l.error);

    let raro = por_id(&l.instances, "raro");
    assert_eq!(raro.minecraft_version.as_deref(), Some("1.20"));
    assert_eq!(raro.loader.as_deref(), Some("forge"));
    assert_eq!(raro.loader_version.as_deref(), Some("47.1.0"));
    assert!(raro.supported, "{:?}", raro.reason);

    let raro2 = por_id(&l.instances, "raro2");
    assert_eq!(raro2.minecraft_version.as_deref(), Some("1.20.1"));
    assert_eq!(raro2.loader_version.as_deref(), Some("47.2.0"));

    let ok = por_id(&l.instances, "ok");
    assert_eq!(ok.minecraft_version.as_deref(), Some("1.20.1"));
}
