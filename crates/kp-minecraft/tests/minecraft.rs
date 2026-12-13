//! Tests de kp-minecraft: fixtures reales (Mojang 1.21.1 y perfil de Fabric) y un servidor HTTP local.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kp_download::Downloader;
use kp_minecraft::*;
use kp_types::{CancelToken, ErrorCode, Event, EventSink, MemorySink, NullSink};
use serde_json::json;
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

// ------------------------------------------------------------------ utilidades

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("kpmc-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sha1_hex(data: &[u8]) -> String {
    hex::encode(Sha1::digest(data))
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join(name)
}

fn put_version(paths: &GamePaths, id: &str, body: &[u8]) {
    let p = paths.version_json(id);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}

fn real_paths() -> (TempDir, GamePaths) {
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    put_version(&paths, "1.21.1", &std::fs::read(fixture("1.21.1.json")).unwrap());
    put_version(
        &paths,
        "fabric-loader-0.20.1-1.21.1",
        &std::fs::read(fixture("fabric-profile.json")).unwrap(),
    );
    (t, paths)
}

fn opts(dir: &Path) -> LaunchOptions {
    LaunchOptions {
        java: PathBuf::from("java"),
        game_dir: dir.join("game"),
        username: "Steve_01".into(),
        min_memory_mb: 512,
        max_memory_mb: 2048,
        width: None,
        height: None,
    }
}

fn has(cp: &[PathBuf], needle: &str) -> bool {
    cp.iter().any(|p| p.to_string_lossy().replace('\\', "/").contains(needle))
}

// ------------------------------------------------------------------ resolve

#[test]
fn resolve_real_1_21_1() {
    let (_t, paths) = real_paths();
    let r = resolve_version(&paths, "1.21.1").unwrap();
    assert_eq!(r.main_class, "net.minecraft.client.main.Main");
    assert_eq!(r.java_major, Some(21));
    assert_eq!(r.asset_index, "17");
    assert_eq!(r.jar_id, "1.21.1");
    assert_eq!(r.version_type, "release");
    assert!(r.log_config.is_some());
    assert_eq!(r.classpath.last().unwrap(), &paths.version_jar("1.21.1"));
    assert!(!has(&r.classpath, "java-objc-bridge"));
    if cfg!(windows) {
        assert!(has(&r.classpath, "lwjgl-glfw-3.3.3-natives-windows.jar"));
        assert!(!has(&r.classpath, "natives-linux"));
        assert!(!has(&r.classpath, "natives-macos"));
    } else if cfg!(target_os = "linux") {
        assert!(has(&r.classpath, "natives-linux"));
        assert!(!has(&r.classpath, "natives-windows"));
    }
    // Features desactivadas: nada de --demo ni quickPlay.
    assert!(!r.game_args.iter().any(|a| a == "--demo" || a.starts_with("--quickPlay")));
    assert!(r.jvm_args.iter().any(|a| a == "-cp"));
}

#[test]
fn resolve_fabric_inherits_vanilla() {
    let (_t, paths) = real_paths();
    let r = resolve_version(&paths, "fabric-loader-0.20.1-1.21.1").unwrap();
    assert_eq!(r.main_class, "net.fabricmc.loader.impl.launch.knot.KnotClient");
    assert_eq!(r.jar_id, "1.21.1");
    assert_eq!(r.java_major, Some(21));
    assert_eq!(r.asset_index, "17");
    assert_eq!(r.id, "fabric-loader-0.20.1-1.21.1");
    assert!(has(&r.classpath, "net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar"));
    assert!(has(&r.classpath, "net/fabricmc/intermediary/1.21.1/intermediary-1.21.1.jar"));
    assert!(has(&r.classpath, "org/ow2/asm/asm/9.10.1/asm-9.10.1.jar"));
    // Las librerías del hijo van primero.
    assert!(r.classpath[0].to_string_lossy().replace('\\', "/").contains("org/ow2/asm/asm/"));
    assert!(has(&r.classpath, "lwjgl-glfw"));
    let mut sorted = r.classpath.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), r.classpath.len(), "classpath sin duplicados");
    // Argumentos: los del padre y los del hijo.
    assert!(r.jvm_args.iter().any(|a| a.starts_with("-DFabricMcEmu=")));
    assert!(r.jvm_args.iter().any(|a| a.starts_with("-Djava.library.path=")));
    assert!(r.game_args.iter().any(|a| a == "--username"));
}

#[test]
fn child_library_overrides_parent_duplicate() {
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    let lib = |v: &str| {
        json!({"name": format!("org.example:dup:{v}"), "downloads": {"artifact": {
            "path": format!("org/example/dup/{v}/dup-{v}.jar"), "url": "http://x/y", "sha1": "00", "size": 1}}})
    };
    put_version(
        &paths,
        "base",
        json!({"id":"base","mainClass":"p.Main","assetIndex":{"id":"1"},"downloads":{"client":{"url":"http://x/c","sha1":"00","size":1}},
               "libraries":[lib("1.0")]})
        .to_string()
        .as_bytes(),
    );
    put_version(
        &paths,
        "child",
        json!({"id":"child","inheritsFrom":"base","libraries":[lib("2.0")]}).to_string().as_bytes(),
    );
    let r = resolve_version(&paths, "child").unwrap();
    assert_eq!(r.main_class, "p.Main");
    assert!(has(&r.classpath, "dup-2.0.jar"));
    assert!(!has(&r.classpath, "dup-1.0.jar"));
}

#[test]
fn inherits_from_cycle_is_an_error() {
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    put_version(&paths, "a", json!({"id":"a","inheritsFrom":"b","mainClass":"m"}).to_string().as_bytes());
    put_version(&paths, "b", json!({"id":"b","inheritsFrom":"a","mainClass":"m"}).to_string().as_bytes());
    put_version(&paths, "s", json!({"id":"s","inheritsFrom":"s","mainClass":"m"}).to_string().as_bytes());
    for id in ["a", "s"] {
        let e = resolve_version(&paths, id).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidMetadata);
        assert!(e.message.contains("Ciclo"), "{e}");
    }
}

#[test]
fn invalid_json_and_missing_fields() {
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    put_version(&paths, "bad", b"{ esto no es json");
    assert_eq!(resolve_version(&paths, "bad").unwrap_err().code, ErrorCode::InvalidMetadata);

    put_version(&paths, "nomain", json!({"id":"nomain","assetIndex":{"id":"1"}}).to_string().as_bytes());
    let e = resolve_version(&paths, "nomain").unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(e.message.contains("mainClass"), "{e}");

    put_version(&paths, "noassets", json!({"id":"noassets","mainClass":"m"}).to_string().as_bytes());
    let e = resolve_version(&paths, "noassets").unwrap_err();
    assert!(e.message.contains("assetIndex"), "{e}");

    put_version(
        &paths,
        "nolibname",
        json!({"id":"x","mainClass":"m","assetIndex":{"id":"1"},"libraries":[{"downloads":{}}]}).to_string().as_bytes(),
    );
    let e = resolve_version(&paths, "nolibname").unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(format!("{e}").contains("name"), "{e}");

    assert_eq!(resolve_version(&paths, "no-existe").unwrap_err().code, ErrorCode::InvalidMetadata);
    assert_eq!(resolve_version(&paths, "../escape").unwrap_err().code, ErrorCode::InvalidMetadata);
}

#[test]
fn legacy_natives_are_rejected_and_legacy_arguments_parse() {
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    put_version(
        &paths,
        "oldnatives",
        json!({"id":"o","mainClass":"m","assets":"legacy","libraries":[{"name":"org.lwjgl.lwjgl:lwjgl-platform:2.9.4",
            "natives":{"windows":"natives-windows","linux":"natives-linux","osx":"natives-osx"},
            "downloads":{"classifiers":{}}}]})
        .to_string()
        .as_bytes(),
    );
    let e = resolve_version(&paths, "oldnatives").unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(e.message.contains("no soportado en el prototipo"), "{e}");

    put_version(
        &paths,
        "oldargs",
        json!({"id":"oldargs","mainClass":"net.minecraft.client.main.Main","assets":"12","type":"release",
               "minecraftArguments":"--username ${auth_player_name} --version ${version_name} --assetIndex ${assets_index_name}"})
        .to_string()
        .as_bytes(),
    );
    let r = resolve_version(&paths, "oldargs").unwrap();
    assert_eq!(r.asset_index, "12");
    assert_eq!(r.game_args[0], "--username");
    assert_eq!(r.game_args.len(), 6);
    let c = build_command(&paths, &r, &opts(&t.0)).unwrap();
    assert!(c.args.iter().any(|a| a == "Steve_01"));
    assert!(c.args.iter().all(|a| !a.contains("${")));
}

// ------------------------------------------------------------------ build_command

#[test]
fn build_command_real_versions() {
    let (t, paths) = real_paths();
    for id in ["1.21.1", "fabric-loader-0.20.1-1.21.1"] {
        let r = resolve_version(&paths, id).unwrap();
        let o = opts(&t.0);
        let c = build_command(&paths, &r, &o).unwrap();
        assert!(c.args.iter().all(|a| !a.contains("${")), "placeholder sin resolver en {id}");
        assert_eq!(c.args[0], "-Xms512M");
        assert_eq!(c.args[1], "-Xmx2048M");
        assert_eq!(c.program, o.java);
        assert_eq!(c.cwd, o.game_dir);
        let sep = if cfg!(windows) { ';' } else { ':' };
        let i = c.args.iter().position(|a| a == "-cp").unwrap();
        let cp = &c.args[i + 1];
        assert_eq!(cp.matches(sep).count(), r.classpath.len() - 1);
        assert!(cp.ends_with(&format!("{id}.jar")) || id != "1.21.1");
        let main = c.args.iter().position(|a| a == &r.main_class).unwrap();
        assert!(main > i);
        let u = c.args.iter().position(|a| a == "--username").unwrap();
        assert!(u > main);
        assert_eq!(c.args[u + 1], "Steve_01");
        let uu = c.args.iter().position(|a| a == "--uuid").unwrap();
        assert_eq!(c.args[uu + 1], offline_uuid("Steve_01"));
        assert!(c.args.iter().any(|a| a.starts_with("-Dlog4j.configurationFile=") && a.contains("client-1.12.xml")));
        assert!(c.args.iter().any(|a| a.starts_with("-Djava.library.path=") && a.contains("natives")));
    }
}

#[test]
fn build_command_validation_and_resolution() {
    let (t, paths) = real_paths();
    let r = resolve_version(&paths, "1.21.1").unwrap();
    for bad in ["ab", "this_name_is_way_too_long", "bad name", "ñandú_1", "x;y", ""] {
        let mut o = opts(&t.0);
        o.username = bad.into();
        assert!(build_command(&paths, &r, &o).is_err(), "debería rechazar '{bad}'");
    }
    let mut o = opts(&t.0);
    o.min_memory_mb = 4096;
    assert!(build_command(&paths, &r, &o).is_err());

    let mut o = opts(&t.0);
    o.width = Some(1280);
    o.height = Some(720);
    let c = build_command(&paths, &r, &o).unwrap();
    let w = c.args.iter().position(|a| a == "--width").unwrap();
    assert_eq!(c.args[w + 1], "1280");
    assert_eq!(c.args[w + 2], "--height");
    assert_eq!(c.args[w + 3], "720");

    // Un placeholder desconocido ya no aborta (S4-13): el texto queda literal.
    let mut r2 = r.clone();
    r2.game_args.push("${cosa_rara}".into());
    let c = build_command(&paths, &r2, &opts(&t.0)).unwrap();
    assert!(c.args.contains(&"${cosa_rara}".to_string()));
}

#[test]
fn offline_uuid_format() {
    let u = offline_uuid("Steve_01");
    let parts: Vec<&str> = u.split('-').collect();
    assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), vec![8, 4, 4, 4, 12]);
    assert!(u.chars().all(|c| c == '-' || c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    assert_eq!(parts[2].chars().next().unwrap(), '3');
    assert!("89ab".contains(parts[3].chars().next().unwrap()));
    assert_eq!(u, offline_uuid("Steve_01"));
    assert_ne!(u, offline_uuid("Steve_02"));
    // Valor de referencia (MD5 de "OfflinePlayer:Notch" con versión y variante aplicadas).
    assert_eq!(offline_uuid("Notch"), "b50ad385-829d-3141-a216-7e7d7539ba7f");
}

// ------------------------------------------------------------------ servidor HTTP local

struct Server {
    addr: SocketAddr,
    routes: Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>,
    hits: Arc<Mutex<Vec<String>>>,
    handle: tokio::task::JoinHandle<()>,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let routes: Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>> = Default::default();
        let hits: Arc<Mutex<Vec<String>>> = Default::default();
        let (r, h) = (routes.clone(), hits.clone());
        let handle = tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let (r, h) = (r.clone(), h.clone());
                tokio::spawn(async move {
                    let _ = serve(sock, r, h).await;
                });
            }
        });
        Server { addr, routes, hits, handle }
    }
    fn add(&self, path: &str, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(path.to_string(), body);
    }
    fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }
    fn hit_count(&self) -> usize {
        self.hits.lock().unwrap().len()
    }
    fn hits_to(&self, path: &str) -> usize {
        self.hits.lock().unwrap().iter().filter(|p| p.as_str() == path).count()
    }
    async fn stop(self) {
        self.handle.abort();
        let _ = self.handle.await;
    }
}

async fn serve(
    mut sock: TcpStream,
    routes: Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>,
    hits: Arc<Mutex<Vec<String>>>,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let text = String::from_utf8_lossy(&buf).to_string();
    let path = text.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/").to_string();
    hits.lock().unwrap().push(path.clone());
    let body = routes.lock().unwrap().get(&path).cloned();
    match body {
        Some(b) => {
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
            sock.write_all(head.as_bytes()).await?;
            sock.write_all(&b).await?;
        }
        None => {
            sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
        }
    }
    let _ = sock.shutdown().await;
    Ok(())
}

const VID: &str = "1.0test";
const OBJECTS: [(&str, &[u8]); 3] = [
    ("icons/icon_16x16.png", b"asset-one-bytes"),
    ("minecraft/lang/es_es.json", b"asset-two-bytes-longer"),
    ("sounds/click.ogg", b"asset-three"),
];
const CLIENT_JAR: &[u8] = b"fake client jar";
const LIB_A: &[u8] = b"fake lib a";
const LIB_B: &[u8] = b"fake lib b bigger";
const LOG_XML: &[u8] = b"<Configuration/>";

/// Monta en el servidor un mini manifiesto, un JSON de versión, 2 librerías, un índice de 3 objetos,
/// un client.jar y una configuración de logging, todos con sha1 reales.
async fn mini_server() -> Server {
    let s = Server::start().await;
    let mut objects = serde_json::Map::new();
    for (name, data) in OBJECTS {
        let h = sha1_hex(data);
        objects.insert(name.to_string(), json!({"hash": h, "size": data.len()}));
        s.add(&format!("/res/{}/{}", &h[..2], h), data.to_vec());
    }
    let index = json!({"objects": objects}).to_string().into_bytes();
    s.add("/idx/7.json", index.clone());
    s.add("/c/client.jar", CLIENT_JAR.to_vec());
    s.add("/l/a.jar", LIB_A.to_vec());
    s.add("/l/b.jar", LIB_B.to_vec());
    s.add("/log/client-test.xml", LOG_XML.to_vec());
    let version = json!({
        "id": VID, "type": "release", "mainClass": "net.minecraft.client.main.Main",
        "javaVersion": {"component": "java-runtime-gamma", "majorVersion": 17},
        "assetIndex": {"id": "7", "sha1": sha1_hex(&index), "size": index.len(), "url": s.url("/idx/7.json")},
        "downloads": {"client": {"sha1": sha1_hex(CLIENT_JAR), "size": CLIENT_JAR.len(), "url": s.url("/c/client.jar")}},
        "libraries": [
            {"name": "org.example:liba:1.0", "downloads": {"artifact": {"path": "org/example/liba/1.0/liba-1.0.jar",
                "sha1": sha1_hex(LIB_A), "size": LIB_A.len(), "url": s.url("/l/a.jar")}}},
            {"name": "org.example:libb:2.0", "downloads": {"artifact": {"path": "org/example/libb/2.0/libb-2.0.jar",
                "sha1": sha1_hex(LIB_B), "size": LIB_B.len(), "url": s.url("/l/b.jar")}}},
            {"name": "org.example:macos-only:1.0", "rules": [{"action": "allow", "os": {"name": "osx"}}],
             "downloads": {"artifact": {"path": "org/example/macos-only/1.0/macos-only-1.0.jar",
                "sha1": "00", "size": 1, "url": s.url("/l/never.jar")}}}
        ],
        "logging": {"client": {"argument": "-Dlog4j.configurationFile=${path}", "file": {
            "id": "client-test.xml", "sha1": sha1_hex(LOG_XML), "size": LOG_XML.len(), "url": s.url("/log/client-test.xml")}}},
        "arguments": {"jvm": ["-Djava.library.path=${natives_directory}", "-cp", "${classpath}"],
                      "game": ["--username", "${auth_player_name}", "--version", "${version_name}"]}
    })
    .to_string()
    .into_bytes();
    s.add("/v/1.0test.json", version.clone());
    let manifest = json!({"latest": {"release": VID, "snapshot": VID}, "versions": [
        {"id": VID, "type": "release", "url": s.url("/v/1.0test.json"), "sha1": sha1_hex(&version),
         "time": "2020-01-01T00:00:00+00:00", "releaseTime": "2020-01-01T00:00:00+00:00", "complianceLevel": 1}]});
    s.add("/manifest.json", manifest.to_string().into_bytes());
    s
}

fn dl() -> Downloader {
    Downloader::new(4).unwrap().with_retries(0)
}

async fn install(s: &Server, paths: &GamePaths, sink: &dyn EventSink, cancel: &CancelToken) -> kp_types::KpResult<()> {
    install_version_from(&dl(), paths, VID, sink, cancel, &s.url("/manifest.json"), &s.url("/res")).await
}

fn asset_path(paths: &GamePaths, data: &[u8]) -> PathBuf {
    let h = sha1_hex(data);
    paths.assets_dir().join("objects").join(&h[..2]).join(&h)
}

// Total de peticiones de una instalación completa: manifiesto, JSON, client, 2 librerías,
// índice, 3 objetos y la configuración de logging.
const FULL_INSTALL_REQUESTS: usize = 10;

#[tokio::test(flavor = "multi_thread")]
async fn list_versions_parses_and_caches() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    let v = list_versions_from(&dl(), &paths, &s.url("/manifest.json")).await.unwrap();
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].id, VID);
    assert_eq!(v[0].kind, "release");
    assert_eq!(v[0].release_time, "2020-01-01T00:00:00+00:00");
    assert!(paths.meta_dir().join("version_manifest_v2.json").is_file());
    s.stop().await;
    // Sin red pero con caché.
    let v = list_versions_from(&dl(), &paths, "http://127.0.0.1:1/manifest.json").await.unwrap();
    assert_eq!(v.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn install_downloads_everything_then_is_idempotent_and_repairs() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    let sink = MemorySink::default();
    install(&s, &paths, &sink, &CancelToken::new()).await.unwrap();
    assert_eq!(s.hit_count(), FULL_INSTALL_REQUESTS, "{:?}", s.hits.lock().unwrap());

    let stages: Vec<String> = sink
        .events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| if let Event::StageStarted { stage } = e { Some(stage.clone()) } else { None })
        .collect();
    for st in ["version-json", "client", "libraries", "assets", "log-config"] {
        assert!(stages.iter().any(|x| x == st), "falta la etapa {st}: {stages:?}");
    }

    assert!(paths.version_json(VID).is_file());
    assert!(paths.version_jar(VID).is_file());
    assert!(paths.assets_dir().join("indexes").join("7.json").is_file());
    assert!(paths.assets_dir().join("log_configs").join("client-test.xml").is_file());
    assert!(paths.natives_dir(VID).is_dir());
    for (_, data) in OBJECTS {
        assert!(asset_path(&paths, data).is_file());
    }
    let r = resolve_version(&paths, VID).unwrap();
    assert_eq!(r.classpath.len(), 3, "2 librerías + client.jar (la de macOS se excluye)");
    assert_eq!(r.java_major, Some(17));
    assert!(missing_files(&paths, &r).is_empty(), "{:?}", missing_files(&paths, &r));
    assert_eq!(s.hits_to("/l/never.jar"), 0);

    // Segunda llamada: no descarga nada.
    let before = s.hit_count();
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(s.hit_count(), before, "la segunda instalación no debe hacer peticiones");

    // Borrar un asset: solo se baja ese.
    let victim = asset_path(&paths, OBJECTS[1].1);
    std::fs::remove_file(&victim).unwrap();
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(s.hit_count(), before + 1);
    let h = sha1_hex(OBJECTS[1].1);
    assert_eq!(s.hits_to(&format!("/res/{}/{}", &h[..2], h)), 2);
    assert!(victim.is_file());

    // Un archivo corrupto también se repara.
    let lib = paths.libraries_dir().join("org/example/liba/1.0/liba-1.0.jar");
    std::fs::write(&lib, b"corrupto").unwrap();
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(s.hit_count(), before + 2);
    assert_eq!(std::fs::read(&lib).unwrap(), LIB_A);
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn install_offline_ok_when_already_installed_and_error_when_empty() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    let dead_manifest = s.url("/manifest.json");
    let dead_res = s.url("/res");
    s.stop().await;

    install_version_from(&dl(), &paths, VID, &NullSink, &CancelToken::new(), &dead_manifest, &dead_res)
        .await
        .expect("instalado y sin red debe ser Ok");

    let t2 = TempDir::new();
    let empty = GamePaths::new(&t2.0);
    let e = install_version_from(&dl(), &empty, VID, &NullSink, &CancelToken::new(), &dead_manifest, &dead_res)
        .await
        .unwrap_err();
    assert!(matches!(e.code, ErrorCode::Offline | ErrorCode::Network), "{e}");
}

#[tokio::test(flavor = "multi_thread")]
async fn install_unknown_version_and_bad_hash() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    let e = install_version_from(&dl(), &paths, "9.9.9", &NullSink, &CancelToken::new(), &s.url("/manifest.json"), &s.url("/res"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);

    // Un JSON de versión alterado en el servidor no coincide con el sha1 del manifiesto.
    s.add("/v/1.0test.json", b"{\"tampered\":true}".to_vec());
    let e = install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::HashMismatch);
    assert!(!paths.version_json(VID).exists());
    s.stop().await;
}

struct CancelOn {
    cancel: CancelToken,
    stage: &'static str,
}
impl EventSink for CancelOn {
    fn emit(&self, event: Event) {
        if let Event::StageStarted { stage } = event {
            if stage == self.stage {
                self.cancel.cancel();
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn install_can_be_cancelled() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    let cancel = CancelToken::new();
    let sink = CancelOn { cancel: cancel.clone(), stage: "libraries" };
    let e = install(&s, &paths, &sink, &cancel).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Cancelled);

    // Ya cancelado de antemano.
    let c2 = CancelToken::new();
    c2.cancel();
    let t2 = TempDir::new();
    let e = install(&s, &GamePaths::new(&t2.0), &NullSink, &c2).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Cancelled);

    // Tras cancelar se puede reanudar y completar.
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    let r = resolve_version(&paths, VID).unwrap();
    assert!(missing_files(&paths, &r).is_empty());
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_files_detects_deleted_file() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    let r = resolve_version(&paths, VID).unwrap();
    assert!(missing_files(&paths, &r).is_empty());

    let lib = paths.libraries_dir().join("org/example/libb/2.0/libb-2.0.jar");
    std::fs::remove_file(&lib).unwrap();
    assert_eq!(missing_files(&paths, &r), vec![lib]);

    let idx = paths.assets_dir().join("indexes").join("7.json");
    std::fs::remove_file(&idx).unwrap();
    assert!(missing_files(&paths, &r).contains(&idx));
    s.stop().await;
}

// ------------------------------------------------------------------ launch

fn cmd(program: &str, args: &[&str]) -> LaunchCommand {
    LaunchCommand {
        program: PathBuf::from(program),
        args: args.iter().map(|s| s.to_string()).collect(),
        cwd: std::env::temp_dir(),
        env: Vec::new(),
    }
}

fn echo_cmd() -> LaunchCommand {
    if cfg!(windows) {
        cmd("cmd", &["/C", "echo hola"])
    } else {
        cmd("sh", &["-c", "echo hola"])
    }
}

fn long_cmd() -> LaunchCommand {
    if cfg!(windows) {
        cmd("ping", &["-n", "30", "127.0.0.1"])
    } else {
        cmd("sleep", &["30"])
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_forwards_output_and_exit_code() {
    let sink = MemorySink::default();
    let r = launch(&echo_cmd(), &sink, &CancelToken::new(), None, Duration::from_millis(100)).await.unwrap();
    assert_eq!(r.code, Some(0));
    assert!(!r.killed);
    assert!(r.lines >= 1);
    let ev = sink.events.lock().unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::GameOutput { line } if line.trim() == "hola")));
    assert!(matches!(ev.last().unwrap(), Event::GameExited { code: Some(0) }));
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_reports_nonzero_exit_and_stderr() {
    let c = if cfg!(windows) {
        cmd("cmd", &["/C", "echo error 1>&2 & exit 3"])
    } else {
        cmd("sh", &["-c", "echo error 1>&2; exit 3"])
    };
    let sink = MemorySink::default();
    let r = launch(&c, &sink, &CancelToken::new(), None, Duration::ZERO).await.unwrap();
    assert_eq!(r.code, Some(3));
    let ev = sink.events.lock().unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::GameOutput { line } if line.trim() == "error")));
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_missing_program_is_java_missing() {
    let e = launch(
        &cmd("kp-programa-que-no-existe-xyz", &[]),
        &NullSink,
        &CancelToken::new(),
        None,
        Duration::ZERO,
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::JavaMissing);
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_stop_when_kills_long_process() {
    let needle = if cfg!(windows) { "127.0.0.1" } else { "never-appears" };
    let started = Instant::now();
    let r = if cfg!(windows) {
        launch(&long_cmd(), &NullSink, &CancelToken::new(), Some(needle), Duration::from_millis(300)).await.unwrap()
    } else {
        // `sleep` no imprime nada: se usa la cancelación en su lugar.
        let c = CancelToken::new();
        let c2 = c.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            c2.cancel();
        });
        launch(&long_cmd(), &NullSink, &c, None, Duration::ZERO).await.unwrap()
    };
    assert!(r.killed);
    assert!(started.elapsed() < Duration::from_secs(10), "tardó {:?}", started.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_cancel_kills_process() {
    let cancel = CancelToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        c2.cancel();
    });
    let started = Instant::now();
    let r = launch(&long_cmd(), &NullSink, &cancel, None, Duration::ZERO).await.unwrap();
    assert!(r.killed);
    assert!(started.elapsed() < Duration::from_secs(10));
}

// ------------------------------------------------------------------ endurecimiento (F-LAUNCH)

/// K-35: un JSON de versión que no parsea se vuelve a descargar (antes quedaba roto para siempre).
#[tokio::test(flavor = "multi_thread")]
async fn install_redownloads_a_corrupt_version_json() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    let good = std::fs::read(paths.version_json(VID)).unwrap();
    std::fs::write(paths.version_json(VID), b"basura que no es JSON").unwrap();

    let sink = MemorySink::default();
    install(&s, &paths, &sink, &CancelToken::new()).await.unwrap();
    assert_eq!(std::fs::read(paths.version_json(VID)).unwrap(), good);
    assert_eq!(s.hits_to("/v/1.0test.json"), 2);
    assert!(
        sink.events.lock().unwrap().iter().any(|e| matches!(e, Event::Log { level, .. } if level == "warn")),
        "debe avisar de la redescarga"
    );
    s.stop().await;
}

/// K-35: un JSON válido pero distinto del que declara el manifiesto (sha1) también se vuelve a descargar.
#[tokio::test(flavor = "multi_thread")]
async fn install_redownloads_a_version_json_that_differs_from_the_manifest() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    let good = std::fs::read(paths.version_json(VID)).unwrap();
    let mut edited = good.clone();
    edited.extend_from_slice(b"\n ");
    std::fs::write(paths.version_json(VID), &edited).unwrap();

    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(std::fs::read(paths.version_json(VID)).unwrap(), good);
    assert_eq!(s.hits_to("/v/1.0test.json"), 2);
    s.stop().await;
}

/// K-35: `missing_files` mira también los objetos de assets (existencia y tamaño), sin hashear.
#[tokio::test(flavor = "multi_thread")]
async fn missing_files_detects_missing_and_truncated_asset_objects() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    let r = resolve_version(&paths, VID).unwrap();
    assert!(missing_files(&paths, &r).is_empty());

    let gone = asset_path(&paths, OBJECTS[0].1);
    let cut = asset_path(&paths, OBJECTS[1].1);
    std::fs::remove_file(&gone).unwrap();
    std::fs::write(&cut, b"x").unwrap();
    let missing = missing_files(&paths, &r);
    assert!(missing.contains(&gone) && missing.contains(&cut), "{missing:?}");
    assert_eq!(missing.len(), 2);

    // La reparación los repone y vuelve a estar listo.
    install(&s, &paths, &NullSink, &CancelToken::new()).await.unwrap();
    assert!(missing_files(&paths, &r).is_empty());
    s.stop().await;
}

/// K-47: el alias del client.jar de la versión hija se rehace cuando la fuente se descargó de nuevo, aunque el
/// tamaño coincida, y se conserva cuando nada cambió.
#[tokio::test(flavor = "multi_thread")]
async fn client_jar_alias_is_refreshed_when_the_source_is_redownloaded() {
    let s = mini_server().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    // Versión hija (estilo NeoForge/Forge moderno): el jar debe llamarse como ella.
    let child = json!({
        "id": "child-1", "inheritsFrom": VID, "type": "release", "mainClass": "net.minecraft.client.main.Main",
        "arguments": {"jvm": ["-DignoreList=a.jar,${version_name}.jar"], "game": []}
    });
    put_version(&paths, "child-1", child.to_string().as_bytes());
    let (d, manifest, res, cancel) = (dl(), s.url("/manifest.json"), s.url("/res"), CancelToken::new());
    let go = || install_version_from(&d, &paths, "child-1", &NullSink, &cancel, &manifest, &res);
    go().await.unwrap();
    let source = paths.version_jar(VID);
    let alias = paths.version_jar("child-1");
    assert_eq!(std::fs::read(&alias).unwrap(), CLIENT_JAR);

    // Sin cambios no se rehace.
    let before = std::fs::metadata(&alias).unwrap().modified().unwrap();
    go().await.unwrap();
    assert_eq!(std::fs::metadata(&alias).unwrap().modified().unwrap(), before);

    // Fuente corrupta (otro archivo, mismo tamaño) y alias obsoleto de igual tamaño que la fuente buena.
    let stale: Vec<u8> = CLIENT_JAR.iter().map(|b| b.to_ascii_uppercase()).collect();
    assert_eq!(stale.len(), CLIENT_JAR.len());
    std::fs::remove_file(&alias).unwrap();
    std::fs::write(&alias, &stale).unwrap();
    std::fs::remove_file(&source).unwrap();
    std::fs::write(&source, vec![b'#'; CLIENT_JAR.len()]).unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    go().await.unwrap();
    assert_eq!(std::fs::read(&source).unwrap(), CLIENT_JAR, "la fuente se repara");
    assert_eq!(std::fs::read(&alias).unwrap(), CLIENT_JAR, "el alias debe rehacerse aunque el tamaño coincida");
    s.stop().await;
}

/// K-14: ni `Debug` ni `redacted_args` dejan ver el token de acceso.
#[test]
fn launch_command_debug_hides_the_access_token() {
    let c = LaunchCommand {
        program: PathBuf::from("java"),
        args: ["-Xmx1G", "--accessToken", "SECRETO-123", "--uuid", "u", "--accessToken=OTRO-456"].map(String::from).to_vec(),
        cwd: PathBuf::from("game"),
        env: Vec::new(),
    };
    let dbg = format!("{c:?}");
    assert!(!dbg.contains("SECRETO-123") && !dbg.contains("OTRO-456"), "{dbg}");
    assert!(dbg.contains("<oculto>") && dbg.contains("--uuid"));
    assert_eq!(c.redacted_args()[2], "<oculto>");
    // Los args reales no se tocan.
    assert_eq!(c.args[2], "SECRETO-123");
}

/// K-22: una línea gigante sin salto de línea no hace crecer la memoria sin límite: llega truncada.
#[tokio::test(flavor = "multi_thread")]
async fn launch_truncates_giant_output_lines() {
    let c = if cfg!(windows) {
        cmd(
            "powershell",
            &["-NoProfile", "-Command", "[Console]::Out.Write('x' * 300000); [Console]::Out.WriteLine(); 'fin'"],
        )
    } else {
        cmd("sh", &["-c", "printf '%0300000d' 0; echo; echo fin"])
    };
    let sink = MemorySink::default();
    let r = launch(&c, &sink, &CancelToken::new(), None, Duration::ZERO).await.unwrap();
    assert_eq!(r.code, Some(0));
    let ev = sink.events.lock().unwrap();
    let lines: Vec<&String> = ev.iter().filter_map(|e| if let Event::GameOutput { line } = e { Some(line) } else { None }).collect();
    assert!(lines.iter().all(|l| l.len() <= 64 * 1024 + 64), "alguna línea sin truncar");
    assert!(lines.iter().any(|l| l.contains("truncada")), "debe marcar la línea truncada");
    assert!(lines.iter().any(|l| l.trim() == "fin"), "la línea siguiente llega completa");
}

/// S4-13: un marcador desconocido en los argumentos no aborta la construcción de la línea de comandos.
#[test]
fn unknown_placeholder_is_left_literal_and_does_not_abort() {
    let (t, paths) = real_paths();
    let mut r = resolve_version(&paths, "1.21.1").unwrap();
    r.game_args.push("--nuevo".into());
    r.game_args.push("${marcador_que_no_existe}".into());
    let c = build_command(&paths, &r, &opts(&t.0)).expect("no debe abortar");
    assert!(c.args.contains(&"${marcador_que_no_existe}".to_string()));
}
