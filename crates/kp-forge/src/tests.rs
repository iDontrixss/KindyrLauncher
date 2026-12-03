use super::*;
use kp_types::{MemorySink, NullSink};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const FORGE_XML: &str = include_str!("../tests/fixtures/forge-maven-metadata.xml");
const NEO_XML: &str = include_str!("../tests/fixtures/neoforge-maven-metadata.xml");

fn forge_all() -> Vec<String> {
    parse_maven_versions(FORGE_XML).unwrap()
}
fn neo_all() -> Vec<String> {
    parse_maven_versions(NEO_XML).unwrap()
}
fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

// ------------------------------------------------------------ análisis y filtrado

#[test]
fn parses_maven_metadata_fixtures() {
    assert!(forge_all().len() > 50);
    assert!(forge_all().contains(&"1.21.1-52.1.21".to_string()));
    assert!(neo_all().contains(&"21.1.266".to_string()));
    assert_eq!(parse_maven_versions("<metadata></metadata>").unwrap_err().code, ErrorCode::InvalidMetadata);
    assert_eq!(
        parse_maven_versions("<versions></versions>").unwrap_err().code,
        ErrorCode::InvalidMetadata
    );
}

#[test]
fn forge_filter_distinguishes_121_from_1211() {
    let v121 = filter_loader_versions(ForgeKind::Forge, "1.21", &forge_all());
    assert_eq!(v121.first().unwrap(), "1.21-51.0.33");
    assert!(v121.iter().all(|v| v.starts_with("1.21-")));
    assert_eq!(v121.len(), 6);

    let v1211 = filter_loader_versions(ForgeKind::Forge, "1.21.1", &forge_all());
    assert_eq!(v1211.first().unwrap(), "1.21.1-52.1.21");
    assert!(v1211.iter().all(|v| v.starts_with("1.21.1-")));
    // 1.2 no debe coincidir con 1.21.
    assert!(filter_loader_versions(ForgeKind::Forge, "1.2", &s(&["1.21-51.0.33", "1.2-7.8.0.684"])).len() == 1);
}

#[test]
fn forge_orders_numerically_newest_first() {
    let v = filter_loader_versions(ForgeKind::Forge, "1.21.1", &forge_all());
    // 52.1.9 < 52.1.10 numéricamente aunque el metadato los liste fuera de orden.
    let p9 = v.iter().position(|x| x == "1.21.1-52.1.9").unwrap();
    let p10 = v.iter().position(|x| x == "1.21.1-52.1.10").unwrap();
    assert!(p10 < p9);
    assert_eq!(v.last().unwrap(), "1.21.1-52.1.0");
    let v189 = filter_loader_versions(ForgeKind::Forge, "1.8.9", &forge_all());
    assert_eq!(v189.first().unwrap(), "1.8.9-11.15.1.2318-1.8.9");
    assert_eq!(v189[1], "1.8.9-11.15.1.1902-1.8.9");
    assert_eq!(v189.len(), 2);
    // Mezcla de sufijo doble y simple: manda el número, no el formato.
    let mixed = s(&["1.8.9-11.15.1.1875", "1.8.9-11.15.1.2318-1.8.9", "1.8.9-11.15.1.1902-1.8.9"]);
    assert_eq!(
        filter_loader_versions(ForgeKind::Forge, "1.8.9", &mixed),
        s(&["1.8.9-11.15.1.2318-1.8.9", "1.8.9-11.15.1.1902-1.8.9", "1.8.9-11.15.1.1875"])
    );
    assert_eq!(
        filter_loader_versions(ForgeKind::Forge, "1.11", &forge_all()).first().unwrap(),
        "1.11-13.19.0.2129-1.11.x"
    );
    assert_eq!(filter_loader_versions(ForgeKind::Forge, "26.3", &forge_all()).first().unwrap(), "26.3-66.1.8");
    assert!(filter_loader_versions(ForgeKind::Forge, "1.99", &forge_all()).is_empty());
}

#[test]
fn neoforge_mapping_rules() {
    assert_eq!(neoforge_minecraft_version("21.1.266").as_deref(), Some("1.21.1"));
    assert_eq!(neoforge_minecraft_version("21.0.2-beta").as_deref(), Some("1.21"));
    assert_eq!(neoforge_minecraft_version("20.2.3-beta").as_deref(), Some("1.20.2"));
    assert_eq!(neoforge_minecraft_version("20.4.237").as_deref(), Some("1.20.4"));
    assert_eq!(neoforge_minecraft_version("26.1.2.126").as_deref(), Some("26.1.2"));
    assert_eq!(neoforge_minecraft_version("26.3.0.103").as_deref(), Some("26.3"));
    assert_eq!(neoforge_minecraft_version("26.1.1.5-beta").as_deref(), Some("26.1.1"));
    assert_eq!(neoforge_minecraft_version("26.1.0.0-alpha.1+snapshot-1"), None);
    assert_eq!(neoforge_minecraft_version("0.25w14craftmine.3-beta"), None);
    assert_eq!(neoforge_minecraft_version("basura"), None);
}

#[test]
fn neoforge_filter_cases() {
    let all = neo_all();
    let v1211 = filter_loader_versions(ForgeKind::NeoForge, "1.21.1", &all);
    assert_eq!(&v1211[..4], &s(&["21.1.266", "21.1.265", "21.1.100", "21.1.99"])[..]);
    assert_eq!(v1211.last().unwrap(), "21.1.1");
    // 1.21 (solo betas 21.0.x) no se mezcla con 1.21.1.
    assert_eq!(
        filter_loader_versions(ForgeKind::NeoForge, "1.21", &all),
        s(&["21.0.2-beta", "21.0.1-beta", "21.0.0-beta"])
    );
    assert_eq!(
        filter_loader_versions(ForgeKind::NeoForge, "1.20.2", &all),
        s(&["20.2.12-beta", "20.2.4-beta", "20.2.3-beta"])
    );
    // Esquema nuevo.
    assert_eq!(filter_loader_versions(ForgeKind::NeoForge, "26.1.2", &all).first().unwrap(), "26.1.2.126");
    assert_eq!(filter_loader_versions(ForgeKind::NeoForge, "26.3", &all).first().unwrap(), "26.3.0.103");
    assert_eq!(filter_loader_versions(ForgeKind::NeoForge, "26.3.0", &all).first().unwrap(), "26.3.0.103");
    assert_eq!(filter_loader_versions(ForgeKind::NeoForge, "26.1.1", &all).first().unwrap(), "26.1.1.15-beta");
    // Solo había alphas/snapshots de 26.1.0: se descartan. Craftmine y desconocidas: vacío.
    assert!(filter_loader_versions(ForgeKind::NeoForge, "26.1", &all).is_empty());
    assert!(filter_loader_versions(ForgeKind::NeoForge, "1.99", &all).is_empty());
    assert!(filter_loader_versions(ForgeKind::NeoForge, "0.25w14craftmine", &all).is_empty());
}

#[test]
fn release_sorts_above_beta_with_same_numbers() {
    let all = s(&["21.0.0-beta", "21.0.0", "21.0.1-beta"]);
    assert_eq!(
        filter_loader_versions(ForgeKind::NeoForge, "1.21", &all),
        s(&["21.0.1-beta", "21.0.0", "21.0.0-beta"])
    );
}

// ------------------------------------------------------------ servidor HTTP local

type Files = HashMap<String, Vec<u8>>;

async fn serve(files: Files) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let files = std::sync::Arc::new(files);
    let h = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { break };
            let files = files.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let mut n = 0;
                loop {
                    let Ok(k) = sock.read(&mut buf[n..]).await else { return };
                    if k == 0 {
                        return;
                    }
                    n += k;
                    if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") || n == buf.len() {
                        break;
                    }
                }
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let resp = match files.get(&path) {
                    Some(body) => {
                        let mut r = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
                            .into_bytes();
                        r.extend_from_slice(body);
                        r
                    }
                    None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                };
                let _ = sock.write_all(&resp).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    (format!("http://127.0.0.1:{port}/m"), h)
}

fn sha256_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in entries {
        w.start_file(*name, opts).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn modern_installer(id: &str) -> Vec<u8> {
    let vj = format!(r#"{{"id":"{id}","inheritsFrom":"1.21.1"}}"#);
    make_zip(&[("version.json", vj.as_bytes()), ("install_profile.json", b"{}")])
}

#[derive(Clone, Copy)]
enum Script {
    Ok,
    Fail,
    Hang,
    /// Sale con 0 sin crear el version json.
    NoOutput,
}

/// "java" falso: un .bat en Windows y un script sh en Unix que imita al instalador.
fn fake_java(dir: &Path, id: &str, script: Script) -> PathBuf {
    let win = cfg!(windows);
    let path = dir.join(if win { "fakejava.bat" } else { "fakejava.sh" });
    let json = format!(r#"{{"id":"{id}","inheritsFrom":"1.21.1"}}"#);
    let body = if win {
        match script {
            Script::Ok => format!(
                "@echo off\r\necho installing\r\necho args: %*\r\nmkdir \"%~4\\versions\\{id}\"\r\necho {json}> \"%~4\\versions\\{id}\\{id}.json\"\r\nexit /b 0\r\n"
            ),
            Script::Fail => {
                let mut b = String::from("@echo off\r\n");
                for i in 1..=20 {
                    b.push_str(&format!("echo line {i}\r\n"));
                }
                b.push_str("exit /b 1\r\n");
                b
            }
            Script::Hang => "@echo off\r\necho started\r\nping -n 60 127.0.0.1 >nul\r\nexit /b 0\r\n".into(),
            Script::NoOutput => "@echo off\r\necho nada\r\nexit /b 0\r\n".into(),
        }
    } else {
        match script {
            Script::Ok => format!(
                "#!/bin/sh\necho installing\necho \"args: $@\"\nmkdir -p \"$4/versions/{id}\"\necho '{json}' > \"$4/versions/{id}/{id}.json\"\nexit 0\n"
            ),
            Script::Fail => {
                let mut b = String::from("#!/bin/sh\n");
                for i in 1..=20 {
                    b.push_str(&format!("echo line {i}\n"));
                }
                b.push_str("exit 1\n");
                b
            }
            Script::Hang => "#!/bin/sh\necho started\nsleep 60\nexit 0\n".into(),
            Script::NoOutput => "#!/bin/sh\necho nada\nexit 0\n".into(),
        }
    };
    std::fs::write(&path, body).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

struct Env {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    java: PathBuf,
    base: String,
    _srv: tokio::task::JoinHandle<()>,
}

const ARTIFACT: &str = "1.21.1-52.1.21";
const FORGE_ID: &str = "1.21.1-forge-52.1.21";

async fn env_with(script: Script, jar: Vec<u8>, checksum: Option<String>, id: &str) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("mc");
    std::fs::create_dir_all(&root).unwrap();
    let java = fake_java(tmp.path(), id, script);
    let mut files: Files = HashMap::new();
    files.insert("/m/maven-metadata.xml".into(), FORGE_XML.as_bytes().to_vec());
    let name = format!("forge-{ARTIFACT}-installer.jar");
    if let Some(c) = checksum {
        files.insert(format!("/m/{ARTIFACT}/{name}.sha256"), format!("{c}\n").into_bytes());
    }
    files.insert(format!("/m/{ARTIFACT}/{name}"), jar);
    let (base, srv) = serve(files).await;
    Env { _tmp: tmp, root, java, base, _srv: srv }
}

async fn good_env(script: Script) -> Env {
    let jar = modern_installer(FORGE_ID);
    let sum = sha256_hex(&jar);
    env_with(script, jar, Some(sum), FORGE_ID).await
}

fn dl() -> Downloader {
    Downloader::new(2).unwrap().with_retries(0)
}

async fn run(env: &Env, version: Option<&str>, sink: &dyn EventSink, cancel: &CancelToken) -> KpResult<String> {
    install_at(&dl(), &env.root, &env.java, ForgeKind::Forge, "1.21.1", version, sink, cancel, &env.base).await
}

// ------------------------------------------------------------ metadatos y caché

#[tokio::test(flavor = "multi_thread")]
async fn loader_versions_uses_cache_when_offline() {
    let (base, srv) = serve(HashMap::from([("/m/maven-metadata.xml".to_string(), NEO_XML.as_bytes().to_vec())])).await;
    let tmp = tempfile::tempdir().unwrap();
    let v = loader_versions_at(&dl(), tmp.path(), ForgeKind::NeoForge, "1.21.1", &base).await.unwrap();
    assert_eq!(v.first().unwrap(), "21.1.266");
    assert!(tmp.path().join("meta/neoforge-maven-metadata.xml").is_file());
    srv.abort();
    let dead = "http://127.0.0.1:1/m";
    let again = loader_versions_at(&dl(), tmp.path(), ForgeKind::NeoForge, "1.21.1", dead).await.unwrap();
    assert_eq!(again, v);
    // Sin caché y sin red: Offline.
    let other = tempfile::tempdir().unwrap();
    let e = loader_versions_at(&dl(), other.path(), ForgeKind::NeoForge, "1.21.1", dead).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Offline);
    // Sin versiones para esa versión de Minecraft: lista vacía, no error.
    let empty = loader_versions_at(&dl(), tmp.path(), ForgeKind::NeoForge, "1.2.3", dead).await.unwrap();
    assert!(empty.is_empty());
}

// ------------------------------------------------------------ instalación

#[tokio::test(flavor = "multi_thread")]
async fn install_is_idempotent_when_id_exists() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let vdir = root.join("versions").join(FORGE_ID);
    std::fs::create_dir_all(&vdir).unwrap();
    std::fs::write(vdir.join(format!("{FORGE_ID}.json")), r#"{"id":"x","inheritsFrom":"1.21.1"}"#).unwrap();
    let sink = MemorySink::default();
    let id = install_at(
        &dl(),
        root,
        Path::new("no/existe/java"),
        ForgeKind::Forge,
        "1.21.1",
        Some("52.1.21"),
        &sink,
        &CancelToken::new(),
        "http://127.0.0.1:1/m",
    )
    .await
    .unwrap();
    assert_eq!(id, FORGE_ID);
    assert!(!root.join("launcher_profiles.json").exists());

    // JSON sin inheritsFrom => no cuenta como instalado (sigue y falla por Java inexistente).
    std::fs::write(vdir.join(format!("{FORGE_ID}.json")), r#"{"id":"x"}"#).unwrap();
    let e = install_at(
        &dl(),
        root,
        &root.join("no-existe-java"),
        ForgeKind::Forge,
        "1.21.1",
        Some("52.1.21"),
        &sink,
        &CancelToken::new(),
        "http://127.0.0.1:1/m",
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::JavaMissing);

    // NeoForge: id `neoforge-<ver>`.
    let nd = root.join("versions/neoforge-21.1.266");
    std::fs::create_dir_all(&nd).unwrap();
    std::fs::write(nd.join("neoforge-21.1.266.json"), r#"{"inheritsFrom":"1.21.1"}"#).unwrap();
    let id = install_at(
        &dl(),
        root,
        &root.join("x"),
        ForgeKind::NeoForge,
        "1.21.1",
        Some("21.1.266"),
        &sink,
        &CancelToken::new(),
        "http://127.0.0.1:1/m",
    )
    .await
    .unwrap();
    assert_eq!(id, "neoforge-21.1.266");
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_java_is_java_missing() {
    let env = good_env(Script::Ok).await;
    let bad = env.root.join("nope").join("java.exe");
    let e = install_at(&dl(), &env.root, &bad, ForgeKind::Forge, "1.21.1", None, &NullSink, &CancelToken::new(), &env.base)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::JavaMissing);
}

#[tokio::test(flavor = "multi_thread")]
async fn creates_launcher_profiles_and_installs_with_latest() {
    let env = good_env(Script::Ok).await;
    let sink = MemorySink::default();
    let id = run(&env, None, &sink, &CancelToken::new()).await.unwrap();
    assert_eq!(id, FORGE_ID);
    assert_eq!(
        std::fs::read_to_string(env.root.join("launcher_profiles.json")).unwrap(),
        r#"{"profiles":{},"settings":{}}"#
    );
    assert!(env.root.join("meta/installers").join(format!("forge-{ARTIFACT}-installer.jar")).is_file());
    let ev = sink.events.lock().unwrap();
    let started = ev.iter().filter(|e| matches!(e, Event::StageStarted { stage } if stage == STAGE)).count();
    let finished = ev.iter().filter(|e| matches!(e, Event::StageFinished { stage } if stage == STAGE)).count();
    assert_eq!((started, finished), (1, 1));
    let logs: Vec<&String> = ev.iter().filter_map(|e| if let Event::Log { message, .. } = e { Some(message) } else { None }).collect();
    assert!(logs.iter().any(|m| m.contains("installing")));
    // Argumento real que acepta el instalador.
    assert!(logs.iter().any(|m| m.contains("--installClient")));
    drop(ev);
    // Segunda llamada: idempotente (sin tocar la red).
    let again = install_at(
        &dl(),
        &env.root,
        &env.java,
        ForgeKind::Forge,
        "1.21.1",
        Some(ARTIFACT),
        &NullSink,
        &CancelToken::new(),
        "http://127.0.0.1:1/m",
    )
    .await
    .unwrap();
    assert_eq!(again, FORGE_ID);
}

#[tokio::test(flavor = "multi_thread")]
async fn existing_launcher_profiles_is_untouched() {
    let env = good_env(Script::Ok).await;
    let custom = r#"{"profiles":{"a":{}},"settings":{"x":1}}"#;
    std::fs::write(env.root.join("launcher_profiles.json"), custom).unwrap();
    run(&env, Some("52.1.21"), &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(std::fs::read_to_string(env.root.join("launcher_profiles.json")).unwrap(), custom);
}

#[tokio::test(flavor = "multi_thread")]
async fn installer_failure_reports_last_lines() {
    let env = good_env(Script::Fail).await;
    let e = run(&env, Some(ARTIFACT), &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Unknown);
    assert!(e.message.contains('1'), "{e}");
    let d = e.detail.unwrap();
    assert!(d.contains("line 20") && d.contains("line 6"), "{d}");
    assert!(!d.contains("line 5\n") && !d.ends_with("line 5") && !d.contains("line 1\n"), "{d}");
    assert_eq!(d.lines().count(), 15);
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_output_json_is_error() {
    let env = good_env(Script::NoOutput).await;
    let e = run(&env, Some(ARTIFACT), &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_kills_the_process() {
    let env = good_env(Script::Hang).await;
    let sink = std::sync::Arc::new(MemorySink::default());
    let cancel = CancelToken::new();
    let start = std::time::Instant::now();
    let task = {
        let (sink, cancel) = (sink.clone(), cancel.clone());
        let (root, java, base) = (env.root.clone(), env.java.clone(), env.base.clone());
        tokio::spawn(async move {
            install_at(&dl(), &root, &java, ForgeKind::Forge, "1.21.1", Some(ARTIFACT), &*sink, &cancel, &base).await
        })
    };
    // Esperar a que el "instalador" haya arrancado y escrito algo.
    for _ in 0..200 {
        let started = sink.events.lock().unwrap().iter().any(|e| matches!(e, Event::Log { message, .. } if message == "started"));
        if started {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    cancel.cancel();
    let r = tokio::time::timeout(std::time::Duration::from_secs(20), task).await.expect("no terminó").unwrap();
    assert_eq!(r.unwrap_err().code, ErrorCode::Cancelled);
    assert!(start.elapsed() < std::time::Duration::from_secs(30));
}

#[tokio::test(flavor = "multi_thread")]
async fn checksum_is_mandatory_and_verified() {
    // Sin .sha256 ni .sha1 publicados.
    let jar = modern_installer(FORGE_ID);
    let env = env_with(Script::Ok, jar.clone(), None, FORGE_ID).await;
    let e = run(&env, Some(ARTIFACT), &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(!env.root.join("launcher_profiles.json").exists());
    // Checksum que no coincide.
    let env = env_with(Script::Ok, jar, Some("0".repeat(64)), FORGE_ID).await;
    let e = run(&env, Some(ARTIFACT), &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::HashMismatch);
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_installer_zip_is_rejected() {
    let jar = make_zip(&[("hola.txt", b"x")]);
    let sum = sha256_hex(&jar);
    let env = env_with(Script::Ok, jar, Some(sum), FORGE_ID).await;
    let e = run(&env, Some(ARTIFACT), &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(!env.root.join("meta/installers").join(format!("forge-{ARTIFACT}-installer.jar")).exists());
}

#[test]
fn legacy_installer_is_installed_natively() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::create_dir_all(root.join("versions/1.8.9")).unwrap();
    std::fs::write(root.join("versions/1.8.9/1.8.9.json"), "{}").unwrap();
    let profile = r#"{"install":{"filePath":"forge-1.8.9-11.15.1.2318-1.8.9-universal.jar"},
        "versionInfo":{"id":"1.8.9-forge1.8.9-11.15.1.2318-1.8.9","inheritsFrom":"1.8.9",
        "libraries":[{"name":"net.minecraftforge:forge:1.8.9-11.15.1.2318-1.8.9"}]}}"#;
    let jar = make_zip(&[
        ("install_profile.json", profile.as_bytes()),
        ("forge-1.8.9-11.15.1.2318-1.8.9-universal.jar", b"UNIVERSAL"),
    ]);
    let jp = root.join("legacy-installer.jar");
    std::fs::write(&jp, jar).unwrap();
    assert_eq!(inspect_installer_sync(&jp), Some(InstallerKind::Legacy));
    let id = install_legacy_sync(root, &jp).unwrap();
    assert_eq!(id, "1.8.9-forge1.8.9-11.15.1.2318-1.8.9");
    let lib = root.join("libraries/net/minecraftforge/forge/1.8.9-11.15.1.2318-1.8.9/forge-1.8.9-11.15.1.2318-1.8.9.jar");
    assert_eq!(std::fs::read(lib).unwrap(), b"UNIVERSAL");
    assert!(root.join("versions").join(&id).join(format!("{id}.json")).is_file());
}

/// H2-03: los ids "." y ".." (y los que llevan separadores o `:`) no son carpetas de versión válidas.
#[test]
fn version_ids_with_dots_or_separators_are_rejected() {
    for bad in ["", ".", "..", "a/b", "a\\b", "C:x", "x\u{0}y"] {
        assert!(!valid_version_id(bad), "debe rechazar {bad:?}");
    }
    assert!(valid_version_id("1.8.9-forge1.8.9-11.15.1.2318-1.8.9"));
    assert!(valid_version_id("neoforge-21.1.172"));
}

#[test]
fn legacy_installer_with_dotdot_id_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let profile = r#"{"install":{"filePath":"forge-1.8.9-1-universal.jar"},
        "versionInfo":{"id":"..","libraries":[{"name":"net.minecraftforge:forge:1.8.9-1"}]}}"#;
    let jar = make_zip(&[("install_profile.json", profile.as_bytes()), ("forge-1.8.9-1-universal.jar", b"U")]);
    let jp = root.join("legacy-installer.jar");
    std::fs::write(&jp, jar).unwrap();
    assert!(install_legacy_sync(root, &jp).is_err());
    assert!(!root.join("libraries").exists(), "no debe tocar nada antes de validar el id");
}

/// H2-04: un universal.jar por encima del tope da error y no deja una librería truncada.
#[test]
fn legacy_universal_over_the_cap_is_an_error_not_a_truncation() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let profile = r#"{"install":{"filePath":"forge-1.8.9-1-universal.jar"},
        "versionInfo":{"id":"1.8.9-forge1.8.9-1","libraries":[{"name":"net.minecraftforge:forge:1.8.9-1"}]}}"#;
    let jar = make_zip(&[("install_profile.json", profile.as_bytes()), ("forge-1.8.9-1-universal.jar", b"0123456789")]);
    let jp = root.join("legacy-installer.jar");
    std::fs::write(&jp, jar).unwrap();
    let e = install_legacy_with_max(root, &jp, 4).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    let lib = root.join("libraries/net/minecraftforge/forge/1.8.9-1/forge-1.8.9-1.jar");
    assert!(!lib.exists(), "no debe quedar la librería truncada");
    assert!(!lib.with_extension("jar.tmp").exists());
    // Con un tope suficiente se instala completa.
    install_legacy_with_max(root, &jp, 10).unwrap();
    assert_eq!(std::fs::read(lib).unwrap(), b"0123456789");
}

// ------------------------------------------------------------ prueba real (manual)

/// Prueba real contra los Maven oficiales. Requiere variables de entorno:
/// `KP_FORGE_JAVA` (ruta a java) y `KP_FORGE_ROOT` (raíz con Minecraft 1.21.1 vanilla ya instalado).
/// Ejecutar con `cargo test -p kp-forge -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn real_install_forge_and_neoforge_1211() {
    let (Ok(java), Ok(root)) = (std::env::var("KP_FORGE_JAVA"), std::env::var("KP_FORGE_ROOT")) else {
        eprintln!("define KP_FORGE_JAVA y KP_FORGE_ROOT para ejecutar esta prueba");
        return;
    };
    let (java, root) = (PathBuf::from(java), PathBuf::from(root));
    let dl = Downloader::new(4).unwrap();
    for (kind, expect_prefix) in [(ForgeKind::Forge, "1.21.1-forge-"), (ForgeKind::NeoForge, "neoforge-21.1.")] {
        let list = loader_versions(&dl, &root, kind, "1.21.1").await.unwrap();
        assert!(!list.is_empty());
        println!("{kind:?}: más nueva {}", list[0]);
        let id = install(&dl, &root, &java, kind, "1.21.1", None, &NullSink, &CancelToken::new()).await.unwrap();
        assert!(id.starts_with(expect_prefix), "{id}");
        assert!(root.join("versions").join(&id).join(format!("{id}.json")).is_file());
    }
}


// ------------------------------------------------------- versión por defecto (F1)

#[test]
fn forge_default_is_recommended_not_newest_or_oldest() {
    let all = filter_loader_versions(ForgeKind::Forge, "1.21.1", &forge_all());
    let promos = r#"{"1.21.1-latest":"52.1.21","1.21.1-recommended":"52.1.20"}"#;
    let v = pick_default_version(ForgeKind::Forge, "1.21.1", &all, Some(promos)).unwrap();
    assert_eq!(v, "1.21.1-52.1.20");
    assert_ne!(v, all.last().unwrap().as_str(), "no debe elegir la más antigua (52.0.0)");
}

#[test]
fn forge_default_falls_back_to_latest_then_newest() {
    let all = filter_loader_versions(ForgeKind::Forge, "1.21.1", &forge_all());
    // Sin recommended -> latest.
    let only_latest = r#"{"1.21.1-latest":"52.1.21"}"#;
    assert_eq!(pick_default_version(ForgeKind::Forge, "1.21.1", &all, Some(only_latest)).unwrap(), "1.21.1-52.1.21");
    // Recommended apuntando a algo que no está en el Maven -> latest.
    let missing = r#"{"1.21.1-recommended":"99.0.0","1.21.1-latest":"52.1.21"}"#;
    assert_eq!(pick_default_version(ForgeKind::Forge, "1.21.1", &all, Some(missing)).unwrap(), "1.21.1-52.1.21");
    // Sin promociones (sin red) o JSON roto -> la más nueva de la lista.
    assert_eq!(pick_default_version(ForgeKind::Forge, "1.21.1", &all, None).unwrap(), all[0]);
    assert_eq!(pick_default_version(ForgeKind::Forge, "1.21.1", &all, Some("{no json")).unwrap(), all[0]);
    assert!(pick_default_version(ForgeKind::Forge, "1.21.1", &[], Some(missing)).is_none());
}

#[test]
fn forge_default_handles_legacy_maven_names() {
    // En los antiguos el artefacto lleva un sufijo "-<mc>": la promoción 10.13.4.1614 debe casar con él.
    let list = s(&["1.7.10-10.13.4.1614-1.7.10", "1.7.10-10.13.2.1291-1.7.10"]);
    let promos = r#"{"1.7.10-recommended":"10.13.4.1614"}"#;
    assert_eq!(pick_default_version(ForgeKind::Forge, "1.7.10", &list, Some(promos)).unwrap(), "1.7.10-10.13.4.1614-1.7.10");
}

#[test]
fn neoforge_default_is_newest_stable_not_beta() {
    // La 21.1.5-beta es numéricamente más nueva que la 21.1.4 estable: no debe elegirse.
    let list = s(&["21.1.5-beta", "21.1.4", "21.1.3"]);
    assert_eq!(pick_default_version(ForgeKind::NeoForge, "1.21.1", &list, None).unwrap(), "21.1.4");
    // Solo preversiones -> la más nueva.
    let betas = s(&["21.0.3-beta", "21.0.2-beta"]);
    assert_eq!(pick_default_version(ForgeKind::NeoForge, "1.21", &betas, None).unwrap(), "21.0.3-beta");
    // Con el Maven real de NeoForge para 1.21.1 no sale ninguna preversión.
    let real = filter_loader_versions(ForgeKind::NeoForge, "1.21.1", &neo_all());
    let v = pick_default_version(ForgeKind::NeoForge, "1.21.1", &real, None).unwrap();
    assert!(!v.contains('-'), "{v}");
}

/// `kill_tree` mata el grupo del instalador (hijo y nietos) y nada más. Con el comando `kill` de procps-ng
/// 3.3.17, `kill -KILL -<pgid>` señalaba el grupo de quien llamaba: mataba el proceso de tests (y en la CI,
/// al agente del runner).
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn kill_tree_mata_el_grupo_del_hijo_y_no_el_propio() {
    use std::os::unix::process::ExitStatusExt;
    let tmp = tempfile::tempdir().unwrap();
    let pid_file = tmp.path().join("nieto.pid");
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(format!("sleep 30 & echo $! > '{}'; wait", pid_file.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    let mut child = cmd.spawn().unwrap();
    let mut nieto: Option<i32> = None;
    for _ in 0..100 {
        if let Some(p) = std::fs::read_to_string(&pid_file).ok().and_then(|s| s.trim().parse().ok()) {
            nieto = Some(p);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let nieto = nieto.expect("el nieto no llegó a arrancar");

    kill_tree(&mut child).await;
    let st = tokio::time::timeout(Duration::from_secs(5), child.wait()).await.expect("el hijo no murió").unwrap();
    assert_eq!(st.signal(), Some(libc::SIGKILL));
    let mut nieto_vivo = true;
    for _ in 0..100 {
        // SAFETY: señal 0 solo comprueba si el pid existe.
        if unsafe { libc::kill(nieto, 0) } != 0 {
            nieto_vivo = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!nieto_vivo, "el nieto sigue vivo: kill_tree no señaló el grupo del hijo");
    // Si kill_tree hubiera señalado nuestro propio grupo, este proceso ya no existiría.
}
