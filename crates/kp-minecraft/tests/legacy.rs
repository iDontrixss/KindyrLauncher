//! Versiones antiguas (< 1.19): natives con clasificadores, JVM por defecto y assets virtual / map_to_resources.
//! Sin red real: fixtures de Mojang reducidos, jars fabricados con `zip` y un servidor HTTP local.

use std::collections::HashMap;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use kp_download::Downloader;
use kp_minecraft::*;
use kp_types::{CancelToken, ErrorCode, NullSink};
use serde_json::json;
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("kpmc-legacy-{}-{n}", std::process::id()));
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

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn cp_has(r: &ResolvedVersion, needle: &str) -> bool {
    r.classpath.iter().any(|p| norm(p).contains(needle))
}

fn os_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

/// Jar de natives fabricado: (nombre de entrada, contenido).
fn make_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    for (name, data) in entries {
        w.start_file(*name, o).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn spec(jar: &Path, exclude: &[&str]) -> NativeSpec {
    NativeSpec { jar: jar.to_path_buf(), exclude: exclude.iter().map(|s| s.to_string()).collect() }
}

// ------------------------------------------------------------------ fixtures reales

fn real_old(ids: &[&str]) -> (TempDir, GamePaths) {
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    for id in ids {
        put_version(&paths, id, &std::fs::read(fixture(&format!("{id}.json"))).unwrap());
    }
    (t, paths)
}

#[test]
fn real_1_12_2_has_natives_outside_the_classpath_and_default_jvm_args() {
    let (_t, paths) = real_old(&["1.12.2"]);
    let r = resolve_version(&paths, "1.12.2").unwrap();
    assert_eq!(r.java_major, Some(8));
    assert_eq!(r.asset_index, "1.12");
    // La librería normal (artifact) va al classpath; el jar de natives, no.
    assert!(cp_has(&r, "lwjgl-platform-2.9.4-nightly-20150209.jar"));
    assert!(!r.classpath.iter().any(|p| norm(p).contains("natives-")));
    if cfg!(windows) {
        let names: Vec<String> = r.natives.iter().map(|n| norm(&n.jar)).collect();
        assert!(names.iter().any(|n| n.ends_with("lwjgl-platform-2.9.4-nightly-20150209-natives-windows.jar")), "{names:?}");
        assert!(names.iter().any(|n| n.ends_with("jinput-platform-2.0.5-natives-windows.jar")), "{names:?}");
        assert!(names.iter().all(|n| !n.contains("natives-osx") && !n.contains("natives-linux")));
        assert!(r.natives.iter().all(|n| n.exclude == vec!["META-INF/".to_string()]));
        // Las librerías solo para macOS no aparecen.
        assert!(!cp_has(&r, "2.9.2-nightly-20140822"));
    }
    // JVM por defecto del formato antiguo.
    assert!(r.jvm_args.iter().any(|a| a == "-Djava.library.path=${natives_directory}"));
    let i = r.jvm_args.iter().position(|a| a == "-cp").unwrap();
    assert_eq!(r.jvm_args[i + 1], "${classpath}");
    assert_eq!(r.game_args[0], "--username");
    assert!(r.game_args.iter().any(|a| a == "${assets_root}"));
}

#[test]
fn real_1_16_5_natives_and_modern_arguments() {
    let (_t, paths) = real_old(&["1.16.5"]);
    let r = resolve_version(&paths, "1.16.5").unwrap();
    assert_eq!(r.java_major, Some(8));
    assert_eq!(r.asset_index, "1.16");
    if cfg!(windows) {
        assert!(cp_has(&r, "lwjgl-glfw-3.2.2.jar"));
        assert!(!cp_has(&r, "3.2.1")); // las reglas solo-macOS quedan fuera
        let names: Vec<String> = r.natives.iter().map(|n| norm(&n.jar)).collect();
        assert!(names.iter().any(|n| n.ends_with("lwjgl-glfw-3.2.2-natives-windows.jar")), "{names:?}");
        assert!(names.iter().any(|n| n.ends_with("text2speech-1.11.3-natives-windows.jar")), "{names:?}");
        // lwjgl + 5 módulos con natives + text2speech.
        assert_eq!(r.natives.len(), 8, "{names:?}");
    }
    assert!(r.jvm_args.iter().any(|a| a.starts_with("-Djava.library.path=")));
    assert!(!r.game_args.iter().any(|a| a == "--demo"));
}

#[test]
fn real_1_8_9_arch_placeholder_and_user_properties() {
    let (_t, paths) = real_old(&["1.8.9"]);
    let r = resolve_version(&paths, "1.8.9").unwrap();
    assert_eq!(r.asset_index, "1.8");
    if cfg!(all(windows, target_pointer_width = "64")) {
        let names: Vec<String> = r.natives.iter().map(|n| norm(&n.jar)).collect();
        assert!(names.iter().any(|n| n.ends_with("twitch-platform-6.5-natives-windows-64.jar")), "{names:?}");
        assert!(names.iter().any(|n| n.ends_with("twitch-external-platform-4.5-natives-windows-64.jar")), "{names:?}");
    }
    let t2 = TempDir::new();
    let c = build_command(&paths, &r, &opts(&t2.0)).unwrap();
    assert!(c.args.iter().all(|a| !a.contains("${")), "{:?}", c.args);
    let u = c.args.iter().position(|a| a == "--userProperties").unwrap();
    assert_eq!(c.args[u + 1], "{}");
}

#[test]
fn version_without_java_version_keeps_java_major_none() {
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    put_version(
        &paths,
        "ancient",
        json!({"id":"ancient","mainClass":"net.minecraft.client.Minecraft","assets":"legacy","type":"release",
               "minecraftArguments":"${auth_player_name} ${auth_session} --gameDir ${game_directory} --assetsDir ${game_assets}"})
        .to_string()
        .as_bytes(),
    );
    let r = resolve_version(&paths, "ancient").unwrap();
    assert_eq!(r.java_major, None);
    assert!(r.natives.is_empty());
    assert!(r.jvm_args.iter().any(|a| a == "-cp"));
    assert!(r.jvm_args.iter().any(|a| a.starts_with("-Djava.library.path=")));
}

#[test]
fn classifier_missing_from_declared_map_is_an_error_and_without_map_it_is_derived() {
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    let lib = |downloads: serde_json::Value| {
        let mut l = json!({"name":"org.example:nat:1.0","natives":{os_name(): "natives-x"}});
        if !downloads.is_null() {
            l["downloads"] = downloads;
        }
        json!({"id":"v","mainClass":"m","assets":"1","libraries":[l]}).to_string()
    };
    put_version(&paths, "bad", lib(json!({"classifiers":{"otro":{"path":"a/b.jar","url":"http://x/y"}}})).as_bytes());
    assert_eq!(resolve_version(&paths, "bad").unwrap_err().code, ErrorCode::InvalidMetadata);
    // Sin `downloads` (perfiles tipo Fabric/Forge): ruta maven con clasificador y repositorio por defecto.
    put_version(&paths, "derived", lib(serde_json::Value::Null).as_bytes());
    let r = resolve_version(&paths, "derived").unwrap();
    assert_eq!(r.natives.len(), 1);
    assert!(norm(&r.natives[0].jar).ends_with("org/example/nat/1.0/nat-1.0-natives-x.jar"));
    assert!(r.classpath.len() == 1); // solo el client.jar
    // Ruta maliciosa en el clasificador.
    put_version(
        &paths,
        "evil",
        lib(json!({"classifiers":{"natives-x":{"path":"../../fuera.jar","url":"http://x/y"}}})).as_bytes(),
    );
    assert_eq!(resolve_version(&paths, "evil").unwrap_err().code, ErrorCode::InvalidMetadata);
}

// ------------------------------------------------------------------ extracción

#[test]
fn extraction_respects_exclude_and_is_idempotent() {
    let t = TempDir::new();
    let jar = t.0.join("n.jar");
    std::fs::write(
        &jar,
        make_jar(&[("lwjgl.dll", b"dll-bytes"), ("META-INF/MANIFEST.MF", b"m"), ("sub/dir/x.so", b"so")]),
    )
    .unwrap();
    let paths = GamePaths::new(t.0.join("root"));
    let dir = paths.natives_dir("x");
    let specs = vec![spec(&jar, &["META-INF/"])];
    assert!(ensure_natives_for_test(&paths, &specs));
    assert_eq!(std::fs::read(dir.join("lwjgl.dll")).unwrap(), b"dll-bytes");
    assert_eq!(std::fs::read(dir.join("sub/dir/x.so")).unwrap(), b"so");
    assert!(!dir.join("META-INF").exists());
    // Segunda vez: no hace nada (un archivo borrado a mano NO se recrea => no se re-extrajo).
    std::fs::remove_file(dir.join("lwjgl.dll")).unwrap();
    assert!(!ensure_natives_for_test(&paths, &specs));
    assert!(!dir.join("lwjgl.dll").exists());
    // Si cambia el jar, se vuelve a extraer y se limpian restos.
    std::fs::write(dir.join("resto.tmp"), b"x").unwrap();
    std::fs::write(&jar, make_jar(&[("lwjgl.dll", b"dll-bytes-v2"), ("otro.dll", b"o")])).unwrap();
    assert!(ensure_natives_for_test(&paths, &specs));
    assert_eq!(std::fs::read(dir.join("lwjgl.dll")).unwrap(), b"dll-bytes-v2");
    assert!(dir.join("otro.dll").is_file());
    assert!(!dir.join("resto.tmp").exists());
}

/// Aplica la extracción por la API pública (`ensure_natives`) usando un `ResolvedVersion` mínimo.
fn ensure_natives_for_test(paths: &GamePaths, specs: &[NativeSpec]) -> bool {
    ensure_natives(paths, &tiny_resolved("x", specs)).unwrap()
}

fn tiny_resolved(id: &str, specs: &[NativeSpec]) -> ResolvedVersion {
    ResolvedVersion {
        id: id.into(),
        jar_id: id.into(),
        main_class: "m".into(),
        java_major: None,
        asset_index: "1".into(),
        classpath: vec![],
        natives: specs.to_vec(),
        jvm_args: vec![],
        game_args: vec![],
        log_config: None,
        version_type: "release".into(),
    }
}

#[test]
fn extraction_rejects_malicious_paths_and_too_many_entries() {
    for evil in ["../evil.dll", "a/../../evil.dll", "/abs.dll", "C:/x.dll", "a\\..\\b.dll"] {
        let t = TempDir::new();
        let paths = GamePaths::new(&t.0);
        let jar = t.0.join("evil.jar");
        std::fs::write(&jar, make_jar(&[("ok.dll", b"1"), (evil, b"2")])).unwrap();
        let r = tiny_resolved("v", &[spec(&jar, &[])]);
        let e = ensure_natives(&paths, &r).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidMetadata, "{evil}: {e}");
        assert!(!t.0.join("evil.dll").exists() && !paths.root.join("evil.dll").exists());
        assert!(!paths.natives_dir("v").join(".kp-natives").exists(), "sin marcador si falló");
    }
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    let jar = t.0.join("many.jar");
    let names: Vec<String> = (0..4200).map(|i| format!("f{i}.dll")).collect();
    let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    std::fs::write(&jar, make_jar(&entries)).unwrap();
    let e = ensure_natives(&paths, &tiny_resolved("v", &[spec(&jar, &[])])).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
}

// ------------------------------------------------------------------ servidor local

struct Server {
    addr: SocketAddr,
    routes: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    handle: tokio::task::JoinHandle<()>,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let routes: Arc<Mutex<HashMap<String, Vec<u8>>>> = Default::default();
        let r = routes.clone();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let r = r.clone();
                tokio::spawn(async move {
                    let _ = serve(sock, r).await;
                });
            }
        });
        Server { addr, routes, handle }
    }
    fn add(&self, path: &str, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(path.to_string(), body);
    }
    fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }
    async fn stop(self) {
        self.handle.abort();
        let _ = self.handle.await;
    }
}

async fn serve(mut sock: TcpStream, routes: Arc<Mutex<HashMap<String, Vec<u8>>>>) -> std::io::Result<()> {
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

const VID: &str = "old-test";
const ASSETS: [(&str, &[u8]); 2] = [("icons/icon_16x16.png", b"icon-bytes"), ("minecraft/sounds/click.ogg", b"ogg-bytes-long")];

/// Servidor con una versión antigua: client.jar, 1 librería normal + 1 con natives (artifact + clasificador,
/// `extract.exclude`) y un índice de assets con las banderas indicadas.
async fn legacy_server(virtual_idx: bool, map_to_resources: bool) -> Server {
    let s = Server::start().await;
    let client = b"fake client".to_vec();
    s.add("/c/client.jar", client.clone());
    let lib = b"fake normal lib".to_vec();
    s.add("/l/lib.jar", lib.clone());
    let art = b"fake artifact of native lib".to_vec();
    s.add("/l/nat.jar", art.clone());
    let nat = make_jar(&[("lwjgl.dll", b"dll-bytes"), ("liblwjgl.so", b"so-bytes"), ("lwjgl.dylib", b"dy"), ("META-INF/MANIFEST.MF", b"mf")]);
    s.add("/l/nat-natives.jar", nat.clone());
    let mut objects = serde_json::Map::new();
    for (name, data) in ASSETS {
        let h = sha1_hex(data);
        objects.insert(name.to_string(), json!({"hash": h, "size": data.len()}));
        s.add(&format!("/res/{}/{}", &h[..2], h), data.to_vec());
    }
    let index = json!({"objects": objects, "virtual": virtual_idx, "map_to_resources": map_to_resources}).to_string().into_bytes();
    s.add("/idx/legacy.json", index.clone());
    let cls = format!("natives-{}", os_name());
    let version = json!({
        "id": VID, "type": "release", "mainClass": "net.minecraft.client.main.Main",
        "assetIndex": {"id": "legacy", "sha1": sha1_hex(&index), "size": index.len(), "url": s.url("/idx/legacy.json")},
        "assets": "legacy",
        "downloads": {"client": {"sha1": sha1_hex(&client), "size": client.len(), "url": s.url("/c/client.jar")}},
        "libraries": [
            {"name": "org.example:lib:1.0", "downloads": {"artifact": {"path": "org/example/lib/1.0/lib-1.0.jar",
                "sha1": sha1_hex(&lib), "size": lib.len(), "url": s.url("/l/lib.jar")}}},
            {"name": "org.example:nat:1.0", "natives": {"windows": "natives-windows", "linux": "natives-linux", "osx": "natives-osx"},
             "extract": {"exclude": ["META-INF/"]},
             "downloads": {
                "artifact": {"path": "org/example/nat/1.0/nat-1.0.jar", "sha1": sha1_hex(&art), "size": art.len(), "url": s.url("/l/nat.jar")},
                "classifiers": {cls: {"path": format!("org/example/nat/1.0/nat-1.0-natives-{}.jar", os_name()),
                    "sha1": sha1_hex(&nat), "size": nat.len(), "url": s.url("/l/nat-natives.jar")}}}}
        ],
        "minecraftArguments": "--username ${auth_player_name} --version ${version_name} --gameDir ${game_directory} --assetsDir ${game_assets} --assetIndex ${assets_index_name}"
    })
    .to_string()
    .into_bytes();
    s.add("/v/old-test.json", version.clone());
    let manifest = json!({"latest": {"release": VID, "snapshot": VID}, "versions": [
        {"id": VID, "type": "release", "url": s.url("/v/old-test.json"), "sha1": sha1_hex(&version),
         "time": "2015-01-01T00:00:00+00:00", "releaseTime": "2015-01-01T00:00:00+00:00", "complianceLevel": 0}]});
    s.add("/manifest.json", manifest.to_string().into_bytes());
    s
}

async fn install(s: &Server, paths: &GamePaths) -> kp_types::KpResult<()> {
    let dl = Downloader::new(4).unwrap().with_retries(0);
    install_version_from(&dl, paths, VID, &NullSink, &CancelToken::new(), &s.url("/manifest.json"), &s.url("/res")).await
}

// ------------------------------------------------------------------ instalación completa

#[tokio::test(flavor = "multi_thread")]
async fn install_downloads_and_extracts_natives_once_and_missing_files_tracks_them() {
    let s = legacy_server(false, false).await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    install(&s, &paths).await.unwrap();
    let r = resolve_version(&paths, VID).unwrap();
    // Classpath: lib, artifact de la librería con natives y client.jar; sin el jar de natives.
    assert_eq!(r.classpath.len(), 3);
    assert!(!r.classpath.iter().any(|p| norm(p).contains("natives-")));
    assert_eq!(r.natives.len(), 1);
    let nd = paths.natives_dir(VID);
    match os_name() {
        "windows" => assert_eq!(std::fs::read(nd.join("lwjgl.dll")).unwrap(), b"dll-bytes"),
        _ => assert_eq!(std::fs::read(nd.join("liblwjgl.so")).unwrap(), b"so-bytes"),
    }
    assert!(!nd.join("META-INF").exists());
    assert!(missing_files(&paths, &r).is_empty(), "{:?}", missing_files(&paths, &r));

    // Reinstalar no re-extrae: un archivo extraído que se borra no reaparece.
    let probe = nd.join(if os_name() == "windows" { "lwjgl.dll" } else { "liblwjgl.so" });
    std::fs::remove_file(&probe).unwrap();
    install(&s, &paths).await.unwrap();
    assert!(!probe.exists());
    // ...pero se reparan los natives si falta el marcador (o el jar).
    let marker = nd.join(".kp-natives");
    std::fs::remove_file(&marker).unwrap();
    assert_eq!(missing_files(&paths, &r), vec![marker.clone()]);
    install(&s, &paths).await.unwrap();
    assert!(probe.is_file() && marker.is_file());
    let jar = &r.natives[0].jar;
    std::fs::remove_file(jar).unwrap();
    assert!(missing_files(&paths, &r).contains(jar));
    install(&s, &paths).await.unwrap();
    assert!(missing_files(&paths, &r).is_empty());
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn build_command_extracts_natives_even_if_install_skipped_it() {
    let s = legacy_server(false, false).await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    install(&s, &paths).await.unwrap();
    std::fs::remove_dir_all(paths.natives_dir(VID)).unwrap();
    let r = resolve_version(&paths, VID).unwrap();
    let c = build_command(&paths, &r, &opts(&t.0)).unwrap();
    assert!(paths.natives_dir(VID).join(".kp-natives").is_file());
    assert!(c.args.iter().any(|a| a.starts_with("-Djava.library.path=") && a.contains("natives")));
    assert!(c.args.iter().all(|a| !a.contains("${")));
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn virtual_assets_are_materialized_and_used_as_game_assets() {
    let s = legacy_server(true, false).await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    install(&s, &paths).await.unwrap();
    let vdir = paths.assets_dir().join("virtual").join("legacy");
    for (name, data) in ASSETS {
        assert_eq!(std::fs::read(vdir.join(name)).unwrap(), data, "{name}");
    }
    let r = resolve_version(&paths, VID).unwrap();
    let o = opts(&t.0);
    let c = build_command(&paths, &r, &o).unwrap();
    let i = c.args.iter().position(|a| a == "--assetsDir").unwrap();
    assert_eq!(norm(Path::new(&c.args[i + 1])), norm(&vdir));
    assert!(!o.game_dir.join("resources").exists(), "sin map_to_resources no se crea resources/");
    // Idempotente: repetir no falla y no toca lo ya materializado.
    install(&s, &paths).await.unwrap();
    build_command(&paths, &r, &o).unwrap();
    // Se repara si falta algún archivo virtual.
    std::fs::remove_file(vdir.join("icons/icon_16x16.png")).unwrap();
    build_command(&paths, &r, &o).unwrap();
    assert!(vdir.join("icons/icon_16x16.png").is_file());
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn map_to_resources_copies_into_game_dir_and_non_virtual_keeps_assets_root() {
    let s = legacy_server(false, true).await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    install(&s, &paths).await.unwrap();
    assert!(!paths.assets_dir().join("virtual").exists());
    let r = resolve_version(&paths, VID).unwrap();
    let o = opts(&t.0);
    let c = build_command(&paths, &r, &o).unwrap();
    for (name, data) in ASSETS {
        assert_eq!(std::fs::read(o.game_dir.join("resources").join(name)).unwrap(), data, "{name}");
    }
    // Índice no virtual: game_assets es la raíz de assets.
    let i = c.args.iter().position(|a| a == "--assetsDir").unwrap();
    assert_eq!(norm(Path::new(&c.args[i + 1])), norm(&paths.assets_dir()));
    // Idempotente.
    build_command(&paths, &r, &o).unwrap();
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unsafe_asset_name_in_virtual_index_is_rejected() {
    let s = Server::start().await;
    let t = TempDir::new();
    let paths = GamePaths::new(&t.0);
    let h = sha1_hex(b"x");
    let obj = paths.assets_dir().join("objects").join(&h[..2]).join(&h);
    std::fs::create_dir_all(obj.parent().unwrap()).unwrap();
    std::fs::write(&obj, b"x").unwrap();
    let idx = paths.assets_dir().join("indexes").join("legacy.json");
    std::fs::create_dir_all(idx.parent().unwrap()).unwrap();
    std::fs::write(&idx, json!({"virtual": true, "objects": {"../../fuera.txt": {"hash": h, "size": 1}}}).to_string()).unwrap();
    put_version(
        &paths,
        "v",
        json!({"id":"v","mainClass":"m","assets":"legacy","minecraftArguments":"--assetsDir ${game_assets}"}).to_string().as_bytes(),
    );
    let r = resolve_version(&paths, "v").unwrap();
    let e = build_command(&paths, &r, &opts(&t.0)).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(!t.0.join("fuera.txt").exists());
    s.stop().await;
}
