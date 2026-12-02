//! Arreglos del paquete F-CORE (auditoría 2026-11-30): ajustes (K-06, S6-10/11), RAM por defecto (K-23),
//! temporales huérfanos (S6-15), iconos y detalles de instancia (S6-13), argumentos (S6-08).
//! Sin red: carpetas temporales. Ejecutar: cargo test -p kp-core --test audit_fix_core

use std::time::{Duration, SystemTime};

use kp_core::ext_instances::IconChoice;
use kp_core::kp_instance::Loader;
use kp_core::Core;
use serde_json::json;

fn core_in(root: &std::path::Path) -> Core {
    Core::new(root, None, 2).expect("core de prueba")
}

// ---------------------------------------------------------------- K-06: recuperación de ajustes

#[test]
fn si_falta_settings_json_se_restaura_desde_la_copia() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    core.settings_set(json!({ "theme": "azure" })).unwrap();
    core.settings_set(json!({ "theme": "forest" })).unwrap(); // la copia es la última escritura válida
    std::fs::remove_file(dir.path().join("settings.json")).unwrap();

    let s = core.settings_get().unwrap();
    assert_eq!(s["theme"], json!("forest"), "los ajustes vuelven de la copia");
    assert_eq!(s["settingsRecovered"], json!(true), "y la interfaz recibe el aviso");
    assert!(s.get("settingsReset").is_none(), "se restauró: no es un reinicio");
    assert!(dir.path().join("settings.json").is_file(), "el principal queda restaurado en disco");
    // El aviso es de solo lectura: guardar otro ajuste no lo persiste.
    core.settings_set(json!({ "language": "en", "settingsRecovered": true })).unwrap();
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join("settings.json")).unwrap()).unwrap();
    assert!(raw.get("settingsRecovered").is_none());
}

#[test]
fn sin_settings_ni_copia_no_hay_aviso_falso() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    let s = core.settings_get().unwrap();
    assert!(s.get("settingsRecovered").is_none());
}

#[test]
fn corrupto_sin_copia_valida_avisa_del_reinicio() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    std::fs::write(dir.path().join("settings.json"), b"\0\0 basura").unwrap();
    let s = core.settings_get().unwrap();
    assert_eq!(s["settingsRecovered"], json!(true));
    assert_eq!(s["settingsReset"], json!(true), "no había copia: se parte de los valores por defecto");
    assert_eq!(s["onGameLaunch"], json!("keep"), "siguen los valores por defecto");
    // El archivo dañado queda en cuarentena y el aviso se mantiene en lecturas posteriores.
    let quarantined = std::fs::read_dir(dir.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("settings.json.corrupt-")).count();
    assert_eq!(quarantined, 1);
    assert_eq!(core.settings_get().unwrap()["settingsRecovered"], json!(true));
}

#[test]
fn corrupto_con_copia_valida_restaura_y_avisa_sin_reinicio() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    core.settings_set(json!({ "theme": "azure" })).unwrap();
    core.settings_set(json!({ "theme": "forest" })).unwrap();
    std::fs::write(dir.path().join("settings.json"), b"{\"theme\": ").unwrap();
    let s = core.settings_get().unwrap();
    assert_eq!(s["theme"], json!("forest"));
    assert_eq!(s["settingsRecovered"], json!(true));
    assert!(s.get("settingsReset").is_none());
}

// ---------------------------------------------------------------- S6-11: coherencia solo de lo que se toca

#[test]
fn un_valor_guardado_incoherente_no_bloquea_guardar_otro_ajuste() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    // Edición manual: RAM mínima > máxima y solo una medida de pantalla.
    std::fs::write(
        dir.path().join("settings.json"),
        serde_json::to_vec(&json!({ "version": 1, "minRamMb": 8192, "maxRamMb": 1024, "gameWidth": 0, "gameHeight": 720 })).unwrap(),
    )
    .unwrap();
    core.settings_set(json!({ "theme": "azure" })).expect("guardar el tema no debe fallar por la RAM guardada");
    assert_eq!(core.settings_get().unwrap()["theme"], json!("azure"));
    // Pero tocar esos campos sí exige coherencia.
    assert!(core.settings_set(json!({ "minRamMb": 4096 })).is_err(), "min 4096 > max 1024");
    assert!(core.settings_set(json!({ "gameWidth": 0 })).is_err(), "la pareja de pantalla sigue incompleta (0 y 720)");
    core.settings_set(json!({ "maxRamMb": 16384 })).expect("subir el máximo arregla la pareja (8192 <= 16384)");
}

// ---------------------------------------------------------------- S6-10: claves internas, lista blanca y tamaño

#[test]
fn settings_set_rechaza_claves_internas_desconocidas_y_parches_enormes() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    for patch in [
        json!({ "curseforgeKeyProtected": "00ff" }),
        json!({ "approvedJavaBinaries": ["C:\\x\\java.exe"] }),
        json!({ "javaInstalls": { "21": "C:\\x" } }),
        json!({ "clave_inventada": 1 }),
        json!({ "javaArgs": "x".repeat(70_000) }),
        json!({ "theme": "a".repeat(5_000) }),
    ] {
        assert!(core.settings_set(patch.clone()).is_err(), "debería rechazarse: {}", patch.to_string().chars().take(60).collect::<String>());
    }
    // Un rechazo no guarda nada del parche.
    let r = core.settings_set(json!({ "theme": "azure", "curseforgeKeyProtected": "00ff" }));
    assert!(r.is_err());
    assert_ne!(core.settings_get().unwrap()["theme"], json!("azure"));
    // Un parche sensato sigue funcionando, y el campo "version" no se puede falsear.
    core.settings_set(json!({ "theme": "azure", "version": 99 })).unwrap();
    assert_eq!(core.settings_get().unwrap()["version"], json!(1));
}

/// Parche típico de la interfaz (common.js `uiSettingsSnapshot` + Ajustes + parches sueltos): todas sus claves
/// están en la lista blanca, y `discordEnabled` llega con la clave que lee el backend.
#[test]
fn un_parche_tipico_de_la_interfaz_se_acepta_entero() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    let snapshot = json!({
        "minRam": "1G", "maxRam": "4G", "minRamMb": 1024, "maxRamMb": 4096,
        "language": "es", "theme": "dark", "javaArgs": "-XX:+UseG1GC",
        "eagerPrepareOnCreate": true, "discordEnabled": false,
        "accountType": "offline", "username": "Steve", "activeUuid": "",
        "offlineAccounts": ["Steve", "Alex"], "prefsMigrated": true,
        "maxConcurrentDownloads": 8, "gameWidth": 1280, "gameHeight": 720
    });
    let saved = core.settings_set(snapshot).expect("el parche de la interfaz debe aceptarse");
    assert_eq!(saved["discordEnabled"], json!(false));
    assert_eq!(core.settings_get().unwrap()["discordEnabled"], json!(false));
    // Parches sueltos de Ajustes y de la aceptación de términos.
    for patch in [
        json!({ "onGameLaunch": "keep" }),
        json!({ "gameFullscreen": true }),
        json!({ "autoInstallBaseDeps": false }),
        json!({ "allowMultipleGames": true }),
        json!({ "gameWidth": 0, "gameHeight": 0, "gameFullscreen": false, "onGameLaunch": "keep", "autoInstallBaseDeps": true, "allowMultipleGames": true }),
        json!({ "termsAcceptedVersion": "0.2", "termsAcceptedAt": "2026-11-30T12:00:00.000Z" }),
        json!({ "discordEnabled": true }),
        json!({ "maxConcurrentDownloads": 6 }),
    ] {
        core.settings_set(patch.clone()).unwrap_or_else(|e| panic!("rechazado {patch}: {e:?}"));
    }
    assert_eq!(core.settings_get().unwrap()["discordEnabled"], json!(true));
}

#[test]
fn terminos_aceptados_se_guardan_y_se_devuelven() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    core.settings_set(json!({ "termsAcceptedVersion": "1.0", "termsAcceptedAt": "2026-11-30T12:34:56.789Z" })).unwrap();
    let s = core.settings_get().unwrap();
    assert_eq!(s["termsAcceptedVersion"], json!("1.0"));
    assert_eq!(s["termsAcceptedAt"], json!("2026-11-30T12:34:56.789Z"));
    // Sobreviven a reabrir el núcleo.
    let again = core_in(dir.path()).settings_get().unwrap();
    assert_eq!(again["termsAcceptedVersion"], json!("1.0"));
    // Límites: versión ≤ 16, fecha ≤ 40, solo texto y sin caracteres raros.
    assert!(core.settings_set(json!({ "termsAcceptedVersion": "1".repeat(17) })).is_err());
    assert!(core.settings_set(json!({ "termsAcceptedVersion": 3 })).is_err());
    assert!(core.settings_set(json!({ "termsAcceptedVersion": "1 0<" })).is_err());
    assert!(core.settings_set(json!({ "termsAcceptedAt": "2".repeat(41) })).is_err());
    assert!(core.settings_set(json!({ "termsAcceptedAt": "ayer 1" })).is_err());
    core.settings_set(json!({ "termsAcceptedVersion": "1".repeat(16), "termsAcceptedAt": "2".repeat(40) })).unwrap();
    assert_eq!(core.settings_get().unwrap()["termsAcceptedVersion"], json!("1".repeat(16)));
}

// ---------------------------------------------------------------- K-21: lectura sin candado

#[test]
fn leer_los_ajustes_mientras_se_escriben_nunca_ve_un_archivo_a_medias() {
    let dir = tempfile::tempdir().unwrap();
    let core = std::sync::Arc::new(core_in(dir.path()));
    core.settings_set(json!({ "theme": "azure" })).unwrap();
    let writer = {
        let core = core.clone();
        std::thread::spawn(move || {
            for i in 0..60 {
                let theme = if i % 2 == 0 { "forest" } else { "azure" };
                core.settings_set(json!({ "theme": theme, "javaArgs": format!("-Dfile.encoding=UTF-8 {i}").replace(' ', "") })).ok();
            }
        })
    };
    for _ in 0..300 {
        let s = core.settings_get().expect("la lectura nunca falla");
        assert!(matches!(s["theme"].as_str(), Some("forest" | "azure")));
        assert!(s.get("settingsRecovered").is_none(), "una lectura concurrente no debe tomar el archivo por corrupto");
    }
    writer.join().unwrap();
}

// ---------------------------------------------------------------- K-23: RAM por defecto

#[test]
fn los_ajustes_ofrecen_la_ram_recomendada_del_equipo() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    let s = core.settings_get().unwrap();
    let mb = s["recommendedMemoryMb"].as_u64().expect("recommendedMemoryMb");
    assert!([2048, 3072, 4096].contains(&mb), "{mb}");
    assert_eq!(mb as u32, kp_core::ext_instances::default_memory_mb());
    // Es de solo lectura: no se guarda ni da error al devolverlo en un parche.
    core.settings_set(json!({ "recommendedMemoryMb": 99999, "theme": "azure" })).unwrap();
    assert_eq!(core.settings_get().unwrap()["recommendedMemoryMb"].as_u64().unwrap(), mb);
}

// ---------------------------------------------------------------- S6-15: temporales huérfanos

#[test]
fn al_iniciar_se_barren_los_temporales_huerfanos_antiguos() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("settings.json.4242-7.tmp");
    let recent = dir.path().join("accounts.dat.4242-8.tmp");
    let real = dir.path().join("settings.json");
    for p in [&old, &recent, &real] {
        std::fs::write(p, b"x").unwrap();
    }
    std::fs::File::options().write(true).open(&old).unwrap().set_modified(SystemTime::now() - Duration::from_secs(2 * 3600)).unwrap();
    let _core = core_in(dir.path());
    assert!(!old.exists(), "el temporal huérfano antiguo se borra");
    assert!(recent.exists(), "uno reciente puede ser una escritura en curso");
    assert!(real.exists());
}

// ---------------------------------------------------------------- S6-13: iconos y detalles

#[test]
fn cambiar_de_icono_deja_solo_el_ultimo_y_ningun_temporal() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(&dir.path().join("data"));
    let inst = core.instances.create("t", "1.0", Loader::Vanilla, None, "1.0", 1024).unwrap();
    let folder = core.instances.instance_path(&inst.id).unwrap();
    let png = dir.path().join("a.png");
    let jpg = dir.path().join("b.jpg");
    std::fs::write(&png, b"png").unwrap();
    std::fs::write(&jpg, b"jpg").unwrap();

    let after = core.instance_set_icon(&inst.id, IconChoice::File(png.clone())).unwrap();
    assert!(after.icon.as_deref().is_some_and(|i| i.ends_with("icon.png")));
    assert_eq!(std::fs::read(folder.join("icon.png")).unwrap(), b"png");

    // Un origen que desaparece antes de la copia no borra el icono actual.
    let gone = dir.path().join("gone.png");
    std::fs::write(&gone, b"x").unwrap();
    std::fs::remove_file(&gone).unwrap();
    assert!(core.instance_set_icon(&inst.id, IconChoice::File(gone)).is_err());
    assert!(folder.join("icon.png").is_file(), "el icono anterior sigue ahí");
    assert!(core.instances.get(&inst.id).unwrap().icon.as_deref().is_some_and(|i| i.ends_with("icon.png")));

    core.instance_set_icon(&inst.id, IconChoice::File(jpg)).unwrap();
    assert!(folder.join("icon.jpg").is_file());
    assert!(!folder.join("icon.png").exists(), "el icono de otro formato se quita");
    let leftovers: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
    assert!(leftovers.is_empty(), "sobran temporales: {leftovers:?}");

    core.instance_set_icon(&inst.id, IconChoice::None).unwrap();
    assert!(!folder.join("icon.jpg").exists());
}

#[test]
fn instance_details_no_crea_carpetas_en_un_juego_externo() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(&dir.path().join("data"));
    let external = dir.path().join("minecraft-externo");
    std::fs::create_dir_all(&external).unwrap();
    let inst = core.instances.create("ext", "1.0", Loader::Vanilla, None, "1.0", 1024).unwrap();
    let ext = external.clone();
    core.instances
        .update(&inst.id, move |i| {
            i.external_game_dir = Some(ext.clone());
            Ok(())
        })
        .unwrap();
    assert_eq!(core.instances.game_dir(&inst.id).unwrap(), external);
    let details = core.instance_details(&inst.id).unwrap();
    assert_eq!(details["counts"]["mods"], json!(0));
    let created: Vec<_> = std::fs::read_dir(&external).unwrap().flatten().collect();
    assert!(created.is_empty(), "no debe crear carpetas en un juego externo: {created:?}");

    // En una instancia propia, en cambio, se preparan las carpetas habituales.
    let own = core.instances.create("propia", "1.0", Loader::Vanilla, None, "1.0", 1024).unwrap();
    core.instance_details(&own.id).unwrap();
    assert!(core.instances.game_dir(&own.id).unwrap().join("mods").is_dir());
}

// ---------------------------------------------------------------- S6-08: argumentos guardados

#[test]
fn los_argumentos_jvm_guardados_se_truncan_por_argumento_completo() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(&dir.path().join("data"));
    let inst = core.instances.create("t", "1.0", Loader::Vanilla, None, "1.0", 1024).unwrap();
    let many: Vec<String> = (10..40).map(|n| format!("-XX:G1HeapWastePercent={n}")).collect();
    let saved = core.instance_set_launch_opts(&inst.id, None, None, "", &many.join(" ")).unwrap();
    let stored = saved.java_args.expect("java_args");
    assert!(stored.len() <= 500, "{}", stored.len());
    assert!(stored.len() > 400, "debería aprovechar casi todo el tope: {}", stored.len());
    for token in stored.split(' ') {
        assert!(many.iter().any(|m| m == token), "argumento cortado a mitad: {token}");
    }
    // Una forma que la JVM rechaza no se guarda.
    let saved = core.instance_set_launch_opts(&inst.id, None, None, "", "-XX:UseG1GC -XX:MaxGCPauseMillis= -XX:+UseZGC").unwrap();
    assert_eq!(saved.java_args.as_deref(), Some("-XX:+UseZGC"));
}
