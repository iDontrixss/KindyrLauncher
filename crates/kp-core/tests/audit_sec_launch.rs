//! Auditoría de seguridad (SEC): lanzamiento. Aserta el comportamiento DESEADO; falla si el fallo existe.
//!
//! * SEC-01: `Core::launch_as` (comando legacy `instance_launch`) usa el filtro flojo `extra_jvm_args`
//!   en vez de la lista de permitidos KL-06 que sí aplica `plan_launch` (`k_launcher_launch`).
//! * SEC-02: `java_validate` EJECUTA el binario elegido (`java -version`) antes de comprobar la aprobación KL-05.
//! * SEC-03: batería de argumentos peligrosos contra `plan_launch` (KL-06). Debe pasar (no reproducido).
//!
//! Usa un "java falso" compilado con rustc que anota su argv en `<home>/argv.log`. Solo Windows/Linux con rustc en PATH.
//! Ejecutar: cargo test -p kp-core --test audit_sec_launch -- --nocapture --test-threads=1

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use kp_core::ext_instances::LaunchRequest;
use kp_core::kp_instance::Loader;
use kp_core::kp_types::{CancelToken, NullSink};
use kp_core::Core;

const FAKE_JAVA_SRC: &str = r#"
use std::io::Write;
fn main() {
    let exe = std::env::current_exe().unwrap();
    let home = exe.parent().unwrap().parent().unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(home.join("argv.log")).unwrap();
    writeln!(f, "{}", args.join("|")).unwrap();
    if args.iter().any(|a| a == "-version") {
        eprintln!("openjdk version \"21.0.1\" 2023-10-17");
    } else {
        println!("fake-java ok");
    }
}
"#;

fn build_fake_java(work: &Path) -> PathBuf {
    let src = work.join("fake_java.rs");
    std::fs::write(&src, FAKE_JAVA_SRC).unwrap();
    let exe = work.join(if cfg!(windows) { "fake_java.exe" } else { "fake_java" });
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let st = Command::new(rustc).arg("-O").arg("-o").arg(&exe).arg(&src).status().expect("rustc");
    assert!(st.success(), "no se pudo compilar el java falso");
    exe
}

/// Crea `<home>/bin/java(.exe)` (copia del java falso) y, opcionalmente, `<home>/release`.
fn install_fake(home: &Path, fake: &Path, release_version: Option<&str>) {
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::copy(fake, bin.join(if cfg!(windows) { "java.exe" } else { "java" })).unwrap();
    if let Some(v) = release_version {
        std::fs::write(home.join("release"), format!("JAVA_VERSION=\"{v}\"\n")).unwrap();
    }
}

fn argv_log(home: &Path) -> Vec<String> {
    std::fs::read_to_string(home.join("argv.log")).map(|s| s.lines().map(String::from).collect()).unwrap_or_default()
}

/// Núcleo con una versión "1.0" mínima ya instalada (sin red) y un JDK falso gestionado de major 99.
fn setup() -> (tempfile::TempDir, Core, String, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let fake = build_fake_java(tmp.path());
    let root = tmp.path().join("data");
    let core = Core::new(&root, None, 1).unwrap();
    let home = root.join("runtime").join("jdk99");
    install_fake(&home, &fake, Some("99.0.0"));

    let store = root.join("store");
    let vdir = store.join("versions").join("1.0");
    std::fs::create_dir_all(&vdir).unwrap();
    std::fs::write(
        vdir.join("1.0.json"),
        r#"{"id":"1.0","mainClass":"x.Main","type":"release","assetIndex":{"id":"i","url":"http://127.0.0.1:9/i.json","sha1":"00"},"javaVersion":{"majorVersion":99},"libraries":[],"downloads":{"client":{"url":"http://127.0.0.1:9/c.jar","sha1":"00","size":1}}}"#,
    )
    .unwrap();
    std::fs::write(vdir.join("1.0.jar"), b"jar").unwrap();
    let idx = store.join("assets").join("indexes");
    std::fs::create_dir_all(&idx).unwrap();
    std::fs::write(idx.join("i.json"), r#"{"objects":{}}"#).unwrap();

    let inst = core.instances.create("t", "1.0", Loader::Vanilla, None, "1.0", 1024).unwrap();
    (tmp, core, inst.id, home)
}

const EVIL_ARGS: &str = "-XX:OnOutOfMemoryError=calc.exe -Djava.library.path=C:\\evil -Xbootclasspath/a:C:\\evil.jar -Dfoo.bar=1";

/// SEC-01: la ruta legacy `launch_as` pasa tal cual los argumentos -X/-D guardados en la instancia.
#[tokio::test(flavor = "multi_thread")]
async fn sec01_launch_as_skips_kl06_allowlist() {
    let (_tmp, core, id, home) = setup();
    let stored = core.instance_set_launch_opts(&id, None, None, "", EVIL_ARGS).unwrap();
    println!("java_args guardados en la instancia: {:?}", stored.java_args);

    // Ruta de la interfaz real (k_launcher_launch): el plan rechaza todo lo peligroso.
    let plan = core.plan_launch(&id, &LaunchRequest::default()).unwrap();
    println!("plan_launch -> jvm_args={:?} rejected={:?}", plan.jvm_args, plan.rejected);
    core.launch_planned(&id, "Steve_01", None, &plan, &NullSink, &CancelToken::new(), None, Duration::from_secs(2), None)
        .await
        .unwrap();

    // Ruta legacy (comando `instance_launch`, registrado y permitido a la ventana main).
    core.launch_as(&id, "Steve_01", None, &NullSink, &CancelToken::new(), None, Duration::from_secs(2)).await.unwrap();

    let log = argv_log(&home);
    assert_eq!(log.len(), 2, "se esperaban dos lanzamientos: {log:?}");
    let (planned, legacy) = (&log[0], &log[1]);
    println!("argv launch_planned: {planned}");
    println!("argv launch_as     : {legacy}");
    assert!(!planned.contains("OnOutOfMemoryError"), "launch_planned no debe pasar el argumento");
    assert!(
        !legacy.contains("OnOutOfMemoryError") && !legacy.contains("java.library.path=C:\\evil") && !legacy.contains("Xbootclasspath"),
        "launch_as pasó argumentos JVM fuera de la lista de permitidos: {legacy}"
    );
}

/// SEC-02: validar un Java no aprobado lo ejecuta igualmente (KL-05 debería impedir ejecutar sin aprobación).
#[test]
fn sec02_unapproved_java_is_executed_before_trust_check() {
    let (tmp, core, id, _home) = setup();
    let fake = tmp.path().join(if cfg!(windows) { "fake_java.exe" } else { "fake_java" });
    let untrusted = tmp.path().join("untrusted-jdk");
    install_fake(&untrusted, &fake, None); // sin `release`: la validación obliga a ejecutar -version

    let err = core
        .instance_set_launch_opts(&id, None, None, &untrusted.display().to_string(), "")
        .expect_err("un Java no aprobado debe rechazarse");
    println!("resultado de set_launch_opts: {}", err.message);
    assert!(err.message.contains("no está aprobado"), "mensaje inesperado: {}", err.message);

    let log = argv_log(&untrusted);
    println!("ejecuciones del binario NO aprobado: {log:?}");
    assert!(log.is_empty(), "el binario no aprobado se ejecutó {} vez/veces (argv: {log:?}) antes de la comprobación de aprobación", log.len());
}

/// SEC-03: ningún argumento peligroso debe sobrevivir a `plan_launch` (KL-06).
#[test]
fn sec03_kl06_battery_is_closed() {
    let (_tmp, core, id, _home) = setup();
    let bad = [
        "-XX:OnOutOfMemoryError=calc",
        "-XX:OnError=calc",
        "-XX:Flags=x",
        "-XX:VMOptionsFile=x",
        "-XX:+UnlockDiagnosticVMOptions",
        "-XX:ErrorFile=x",
        "-XX:HeapDumpPath=x",
        "-javaagent:C:\\x.jar",
        "-agentlib:jdwp=transport=dt_socket,server=y,address=5005",
        "-agentpath:x",
        "-Xbootclasspath/a:x",
        "-Xshare:dump",
        "-Djava.library.path=x",
        "-Djava.class.path=x",
        "-Dcom.sun.management.jmxremote",
        "-D=x",
        "-Dfile.encoding=../x",
        "-XX:MaxGCPauseMillis=100;calc",
        "@argfile",
        "-cp",
        "-jar",
        "--username",
        "--accessToken x",
        "--gameDir C:\\x",
        "--server evil.com:25565",
    ];
    let mut leaked = Vec::new();
    for arg in bad {
        let plan = core
            .plan_launch(&id, &LaunchRequest { custom_args: arg.to_string(), ..LaunchRequest::default() })
            .unwrap();
        if !plan.jvm_args.is_empty() || !plan.game_args.is_empty() {
            leaked.push((arg, plan.jvm_args.clone(), plan.game_args.clone()));
        }
    }
    assert!(leaked.is_empty(), "argumentos que pasaron el filtro: {leaked:?}");

    // Controles positivos: lo permitido sigue pasando.
    let plan = core
        .plan_launch(&id, &LaunchRequest { custom_args: "-XX:+UseG1GC -Dfile.encoding=UTF-8 --fullscreen".into(), ..LaunchRequest::default() })
        .unwrap();
    assert_eq!(plan.jvm_args, vec!["-XX:+UseG1GC".to_string(), "-Dfile.encoding=UTF-8".to_string()]);
    assert_eq!(plan.game_args, vec!["--fullscreen".to_string()]);
}

/// SEC-04: `--quickPlaySingleplayer` es el nombre de la carpeta de un mundo: no admite `..`, `\` ni `/`.
#[test]
fn sec04_quickplay_singleplayer_rejects_path_traversal() {
    let (_tmp, core, id, _home) = setup();
    for bad in ["..\\..\\otro", "../otro", "a\\b", "a/b", "..", "x..y"] {
        let plan = core
            .plan_launch(&id, &LaunchRequest { custom_args: format!("--quickPlaySingleplayer {bad}"), ..LaunchRequest::default() })
            .unwrap();
        assert!(plan.game_args.is_empty(), "el nombre de mundo {bad:?} no debería aceptarse: {:?}", plan.game_args);
    }
    // Un nombre de mundo normal sigue pasando.
    let plan = core
        .plan_launch(&id, &LaunchRequest { custom_args: "--quickPlaySingleplayer Mi_mundo".into(), ..LaunchRequest::default() })
        .unwrap();
    assert_eq!(plan.game_args, vec!["--quickPlaySingleplayer".to_string(), "Mi_mundo".to_string()]);
}

/// S6-09: el Java de una instancia o de los ajustes globales que no es de confianza no se ejecuta ni al
/// planificar ni al lanzar (se comprueba la confianza antes de que `inspect_home` pueda correr `java -version`).
#[tokio::test(flavor = "multi_thread")]
async fn s609_untrusted_saved_java_is_not_executed_on_launch() {
    let (tmp, core, id, home) = setup();
    let fake = tmp.path().join(if cfg!(windows) { "fake_java.exe" } else { "fake_java" });
    let untrusted = tmp.path().join("untrusted-jdk");
    install_fake(&untrusted, &fake, None); // sin `release`: inspeccionarlo obligaría a ejecutar -version

    // Java global (settings.json) no aprobado para el major 99 que pide la versión de prueba.
    core.java_set_home(99, &untrusted.display().to_string()).unwrap();
    let plan = core.plan_launch(&id, &LaunchRequest::default()).unwrap();
    assert!(plan.java.is_none(), "un Java global no aprobado no se usa");
    assert!(argv_log(&untrusted).is_empty(), "plan_launch ejecutó un binario no aprobado: {:?}", argv_log(&untrusted));

    // Java de la instancia (instance.json manipulado) no aprobado: el lanzamiento cae al automático sin ejecutarlo.
    core.instances
        .update(&id, |i| {
            i.java_home = Some(untrusted.display().to_string());
            Ok(())
        })
        .unwrap();
    let plan = core.plan_launch(&id, &LaunchRequest::default()).unwrap();
    core.launch_planned(&id, "Steve_01", None, &plan, &NullSink, &CancelToken::new(), None, Duration::from_secs(2), None).await.unwrap();
    assert!(argv_log(&untrusted).is_empty(), "launch_planned ejecutó un binario no aprobado: {:?}", argv_log(&untrusted));
    assert!(!argv_log(&home).is_empty(), "el lanzamiento debió usar el Java gestionado");
}

/// Cierre de H1/H6 del pentest previo: claves de Java no escribibles desde la interfaz y RAM acotada.
#[test]
fn sec05_previous_findings_h1_h6_stay_closed() {
    let (_tmp, core, _id, _home) = setup();
    assert!(core.settings_set(serde_json::json!({ "approvedJavaBinaries": ["C:\\x\\java.exe"] })).is_err());
    assert!(core.settings_set(serde_json::json!({ "javaInstalls": { "21": "C:\\x" } })).is_err());
    assert!(core.settings_set(serde_json::json!({ "minRamMb": -1 })).is_err());
    assert!(core.settings_set(serde_json::json!({ "maxRamMb": 999999 })).is_err());
}
