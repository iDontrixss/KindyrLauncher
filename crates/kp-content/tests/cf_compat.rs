//! Compatibilidad de archivos de CurseForge con la instancia (kp-content::curseforge) con datos
//! inventados. Dos grupos: rangos de Minecraft del `mods.toml` (sin red) y el planificador contra
//! un servidor HTTP local que imita la API de CurseForge. Sin red ni clave real.

use std::io::Cursor;
use std::io::Write;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use kp_content::curseforge::{
    apply_plan, jar_minecraft_range_rejects, list_installed, mc_range_accepts, minecraft_range_in_mods_toml,
    plan_install, CfInstallPlan,
};
use kp_curseforge::CurseForgeClient;
use kp_download::Downloader;
use kp_types::{CancelToken, NullSink};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MC: &str = "1.21.1";

/// `mods.toml` de un JAR que solo admite Minecraft 1.21 (no 1.21.1), como el caso real de JEI.
const MODS_TOML_NARROW: &str = r#"modLoader = "javafml"
loaderVersion = "[52,)"
[[mods]]
modId = "range"
[[dependencies.range]]
    modId = "neoforge"
    mandatory = true
    versionRange = "[52,)"
[[dependencies.range]]
    modId = "minecraft"
    mandatory = true
    versionRange = "[1.21,1.21.1)"
    ordering = "NONE"
    side = "BOTH"
"#;

// ------------------------------------------------------------------ rangos sin red

#[test]
fn rango_maven_excluye_la_version_exacta() {
    assert!(!mc_range_accepts("[1.21,1.21.1)", "1.21.1"));
    assert!(mc_range_accepts("[1.21,1.21.1)", "1.21"));
    assert!(mc_range_accepts("[1.21,1.21.2)", "1.21.1"));
    assert!(!mc_range_accepts("[1.20,1.21)", "1.21.1"));
}

#[test]
fn rango_con_extremos_y_abiertos() {
    assert!(mc_range_accepts("[1.21.1]", "1.21.1"));
    assert!(!mc_range_accepts("[1.21.1]", "1.21.2"));
    assert!(mc_range_accepts("[1.21,)", "1.21.1"));
    assert!(mc_range_accepts("[1.21.1,1.22)", "1.21.1"));
    assert!(!mc_range_accepts("(1.21.1,1.22)", "1.21.1"));
    assert!(mc_range_accepts("[1.20,1.20.1],[1.21,)", "1.21.1"));
    assert!(!mc_range_accepts("[1.20,1.20.1],[1.21.2,)", "1.21.1"));
}

#[test]
fn version_suelta_y_datos_raros_no_rechazan() {
    assert!(mc_range_accepts("1.21", "1.21.1"));
    assert!(mc_range_accepts("", "1.21.1"));
    assert!(mc_range_accepts("[1.21,1.21.1)", "24w14a"));
    assert!(mc_range_accepts("[1.21,abc)", "1.21.1"));
}

/// Mismo formato que los JAR reales de JEI: comillas sin espacios y comentario `#` tras el valor.
#[test]
fn mods_toml_con_comentarios_tras_el_valor() {
    let toml = "[[dependencies.jei]]\n    modId=\"minecraft\" #mandatory\n    versionRange=\"[1.21, 1.21.1)\" #mandatory\n";
    assert_eq!(minecraft_range_in_mods_toml(toml).as_deref(), Some("[1.21, 1.21.1)"));
    assert!(!mc_range_accepts("[1.21, 1.21.1)", "1.21.1"));
}

#[test]
fn mods_toml_da_el_rango_de_minecraft() {
    assert_eq!(minecraft_range_in_mods_toml(MODS_TOML_NARROW).as_deref(), Some("[1.21,1.21.1)"));
    let sin_minecraft = "[[mods]]\nmodId = \"x\"\n[[dependencies.x]]\nmodId = \"neoforge\"\nversionRange = \"[52,)\"\n";
    assert_eq!(minecraft_range_in_mods_toml(sin_minecraft), None);
}

fn jar_with_toml(toml: &str) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zw.start_file("META-INF/mods.toml", zip::write::SimpleFileOptions::default()).unwrap();
    zw.write_all(toml.as_bytes()).unwrap();
    zw.finish().unwrap().into_inner()
}

#[test]
fn jar_con_rango_estrecho_se_rechaza_y_jar_plano_no() {
    let dir = tempfile::tempdir().unwrap();
    let narrow = dir.path().join("narrow.jar");
    std::fs::write(&narrow, jar_with_toml(MODS_TOML_NARROW)).unwrap();
    assert_eq!(jar_minecraft_range_rejects(&narrow, "1.21.1").as_deref(), Some("[1.21,1.21.1)"));
    assert_eq!(jar_minecraft_range_rejects(&narrow, "1.21"), None);

    let plain = dir.path().join("plain.jar");
    std::fs::write(&plain, b"no es un zip").unwrap();
    assert_eq!(jar_minecraft_range_rejects(&plain, "1.21.1"), None);
}

// ------------------------------------------------------------------ API falsa de CurseForge

const BASE_KEY: &str = "CLAVE-DE-PRUEBA-NO-REAL";

enum Jar {
    Plain,
    WithToml(&'static str),
}

struct FileFx {
    id: u64,
    mod_id: u64,
    name: &'static str,
    versions: &'static [&'static str],
    /// `modLoaderType` de CurseForge: 1 Forge, 4 Fabric.
    loader: u32,
    /// (mod_id, relationType): 3 obligatoria, 2 opcional, 1 incrustada.
    deps: &'static [(u64, u32)],
    jar: Jar,
    web_only: bool,
}

/// (id, nombre, classId, allowModDistribution)
const MODS: &[(u64, &str, u32, bool)] = &[
    (1001, "Root Mod", 6, true),
    (1002, "Lib Mod", 6, true),
    (1003, "Fabric Only Lib", 6, true),
    (1004, "Some Modpack", 4471, true),
    (1010, "Range Mod", 6, true),
    (1020, "Missing Mod", 6, true),
    (1030, "Web Only Mod", 6, false),
];

const FILES: &[FileFx] = &[
    FileFx {
        id: 9001,
        mod_id: 1001,
        name: "rootmod-1.21.1-forge.jar",
        versions: &["1.21.1", "Forge"],
        loader: 1,
        deps: &[(1002, 3), (1003, 3), (1004, 3), (1005, 2), (1006, 1)],
        jar: Jar::Plain,
        web_only: false,
    },
    FileFx {
        id: 9002,
        mod_id: 1002,
        name: "libmod-1.21.1-forge.jar",
        versions: &["1.21.1", "Forge"],
        loader: 1,
        deps: &[],
        jar: Jar::Plain,
        web_only: false,
    },
    FileFx {
        id: 9003,
        mod_id: 1003,
        name: "fabriconly-1.21.1-fabric.jar",
        versions: &["1.21.1", "Fabric"],
        loader: 4,
        deps: &[],
        jar: Jar::Plain,
        web_only: false,
    },
    FileFx {
        id: 9004,
        mod_id: 1004,
        name: "pack-1.21.1-forge.jar",
        versions: &["1.21.1", "Forge"],
        loader: 1,
        deps: &[],
        jar: Jar::Plain,
        web_only: false,
    },
    FileFx {
        id: 9010,
        mod_id: 1010,
        name: "range-1.21.1-forge.jar",
        versions: &["1.21", "1.21.1", "Forge"],
        loader: 1,
        deps: &[],
        jar: Jar::WithToml(MODS_TOML_NARROW),
        web_only: false,
    },
    FileFx {
        id: 9030,
        mod_id: 1030,
        name: "webonly-1.21.1-forge.jar",
        versions: &["1.21.1", "Forge"],
        loader: 1,
        deps: &[],
        jar: Jar::Plain,
        web_only: true,
    },
];

fn jar_bytes(f: &FileFx) -> Vec<u8> {
    match f.jar {
        Jar::Plain => format!("contenido ficticio de {}", f.name).into_bytes(),
        Jar::WithToml(toml) => jar_with_toml(toml),
    }
}

fn file_json(base: &str, f: &FileFx) -> Value {
    let bytes = jar_bytes(f);
    json!({
        "id": f.id,
        "modId": f.mod_id,
        "fileName": f.name,
        "displayName": f.name,
        "fileLength": bytes.len(),
        "downloadUrl": if f.web_only { Value::Null } else { json!(format!("{base}/dl/{}", f.name)) },
        "hashes": [{ "value": hex::encode(Sha1::digest(&bytes)), "algo": 1 }],
        "gameVersions": f.versions,
        "fileDate": "2026-11-20T00:00:00Z",
        "dependencies": f.deps.iter().map(|(m, r)| json!({ "modId": m, "relationType": r })).collect::<Vec<_>>(),
    })
}

fn respond(base: &str, target: &str) -> (u16, Vec<u8>) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let params: Vec<(String, String)> = query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let param = |k: &str| params.iter().find(|(pk, _)| pk == k).map(|(_, v)| v.clone());

    if let Some(name) = path.strip_prefix("/dl/") {
        return match FILES.iter().find(|f| f.name == name) {
            Some(f) => (200, jar_bytes(f)),
            None => (404, Vec::new()),
        };
    }
    let Some(rest) = path.strip_prefix("/v1/mods/") else {
        return (404, b"{}".to_vec());
    };
    if let Some(id) = rest.strip_suffix("/files") {
        let Ok(mod_id) = id.parse::<u64>() else {
            return (404, b"{}".to_vec());
        };
        let gv = param("gameVersion");
        let loader = param("modLoaderType").and_then(|v| v.parse::<u32>().ok());
        let data: Vec<Value> = FILES
            .iter()
            .filter(|f| f.mod_id == mod_id)
            .filter(|f| gv.as_deref().is_none_or(|g| f.versions.contains(&g)))
            .filter(|f| loader.is_none_or(|l| f.loader == l))
            .map(|f| file_json(base, f))
            .collect();
        let body = json!({ "data": data, "pagination": { "index": 0, "pageSize": 20, "resultCount": data.len(), "totalCount": data.len() } });
        return (200, body.to_string().into_bytes());
    }
    let Ok(mod_id) = rest.parse::<u64>() else {
        return (404, b"{}".to_vec());
    };
    match MODS.iter().find(|m| m.0 == mod_id) {
        Some((id, name, class, dist)) => (
            200,
            json!({ "data": { "id": id, "slug": format!("mod-{id}"), "name": name, "classId": class, "allowModDistribution": dist, "downloadCount": 1 } })
                .to_string()
                .into_bytes(),
        ),
        None => (404, b"{}".to_vec()),
    }
}

struct Server {
    base: String,
}

impl Server {
    async fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let b = base.clone();
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let b = Arc::new(b.clone());
                tokio::spawn(async move {
                    let _ = serve(sock, &b).await;
                });
            }
        });
        Server { base }
    }

    fn client(&self) -> CurseForgeClient {
        CurseForgeClient::with_base_url(BASE_KEY, format!("{}/v1", self.base)).unwrap()
    }
}

async fn serve(mut sock: TcpStream, base: &str) -> std::io::Result<()> {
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
    let target = text.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/").to_string();
    let (status, body) = respond(base, &target);
    let reason = if status == 200 { "OK" } else { "Not Found" };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(&body).await?;
    sock.shutdown().await
}

async fn plan(server: &Server, game: &Path, loader: &str, mod_id: u64) -> CfInstallPlan {
    plan_install(&server.client(), game, MC, loader, mod_id).await.unwrap()
}

fn planned_ids(plan: &CfInstallPlan) -> Vec<String> {
    plan.items.iter().map(|i| i.project_id.clone()).collect()
}

// ------------------------------------------------------------------ planificador

/// El mod pedido con dependencias: la obligatoria de Forge se instala; la que solo tiene archivo
/// Fabric, y el modpack que llega como dependencia, se omiten con aviso; las opcionales e
/// incrustadas no se planifican.
#[tokio::test(flavor = "multi_thread")]
async fn dependencia_sin_archivo_compatible_se_omite_y_el_mod_se_instala() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let plan = plan(&server, game.path(), "forge", 1001).await;

    assert!(plan.unresolved.is_empty(), "el mod pedido no debe bloquearse: {:?}", plan.unresolved);
    assert_eq!(planned_ids(&plan), ["1001", "1002"]);
    let root = plan.items.iter().find(|i| i.project_id == "1001").unwrap();
    assert_eq!(root.required, ["1002"], "el manifiesto solo registra dependencias instaladas");

    let skipped: Vec<(&str, &str)> = plan.skipped.iter().map(|s| (s.project_id.as_str(), s.reason.as_str())).collect();
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    assert!(skipped.iter().any(|(id, r)| *id == "1003" && r.contains("Minecraft 1.21.1 (forge)")), "{skipped:?}");
    assert!(skipped.iter().any(|(id, r)| *id == "1004" && r.contains("no es un mod")), "{skipped:?}");
    assert_eq!(plan.mc_version.as_deref(), Some(MC));

    let installed = apply_plan(&Downloader::new(4).unwrap(), game.path(), &plan, &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert_eq!(installed.len(), 2);
    assert!(game.path().join("mods").join("rootmod-1.21.1-forge.jar").exists());
    assert!(game.path().join("mods").join("libmod-1.21.1-forge.jar").exists());
    assert!(!game.path().join("mods").join("fabriconly-1.21.1-fabric.jar").exists());
}

/// El filtro de loader se aplica al mod pedido: para Fabric no hay archivo del mod raíz.
#[tokio::test(flavor = "multi_thread")]
async fn loader_distinto_deja_el_mod_pedido_sin_resolver_con_su_nombre() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let plan = plan(&server, game.path(), "fabric", 1001).await;

    assert_eq!(plan.unresolved, ["1001"]);
    let reason = plan.unresolved_reason.clone().unwrap_or_default();
    assert!(reason.contains("Root Mod") && reason.contains("1.21.1") && reason.contains("fabric"), "{reason}");
    assert!(plan.items.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn mod_sin_ningun_archivo_queda_sin_resolver_con_nombre() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let plan = plan(&server, game.path(), "forge", 1020).await;

    assert_eq!(plan.unresolved, ["1020"]);
    let reason = plan.unresolved_reason.clone().unwrap_or_default();
    assert!(reason.contains("Missing Mod") && reason.contains("no tiene archivos"), "{reason}");
}

#[tokio::test(flavor = "multi_thread")]
async fn mod_solo_web_queda_sin_resolver_y_lo_dice() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let plan = plan(&server, game.path(), "forge", 1030).await;

    assert_eq!(plan.unresolved, ["1030"]);
    assert!(plan.unresolved_reason.unwrap_or_default().contains("no permite descargar"));
}

/// Un JAR cuyo `mods.toml` excluye 1.21.1 se instala (Forge 52.0.2 lo carga, p. ej. JEI) pero avisa por el sink.
#[tokio::test(flavor = "multi_thread")]
async fn jar_con_rango_de_minecraft_incompatible_se_instala_con_aviso() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let plan = plan(&server, game.path(), "forge", 1010).await;
    assert!(plan.unresolved.is_empty());
    assert_eq!(planned_ids(&plan), ["1010"]);

    let sink = kp_types::MemorySink::default();
    apply_plan(&Downloader::new(4).unwrap(), game.path(), &plan, &sink, &CancelToken::new()).await.unwrap();
    let events = sink.events.lock().unwrap();
    let warned = events.iter().any(|e| matches!(e, kp_types::Event::Log { level, message } if level == "warn" && message.contains("[1.21,1.21.1)") && message.contains("Range Mod")));
    assert!(warned, "{events:?}");
    assert!(game.path().join("mods").join("range-1.21.1-forge.jar").exists());
    assert_eq!(list_installed(game.path()).unwrap().len(), 1);
}

/// `META-INF/mods.toml` real de jei-1.21.1-forge-19.71.0.475.jar: dependencias de mezz_config, forge y minecraft.
const JEI_MODS_TOML: &str = include_str!("fixtures_jei_mods.toml");

#[test]
fn mods_toml_real_de_jei_toma_el_rango_de_minecraft_y_no_el_de_forge() {
    assert_eq!(minecraft_range_in_mods_toml(JEI_MODS_TOML).as_deref(), Some("[1.21, 1.21.1)"));
    assert!(!mc_range_accepts("[1.21, 1.21.1)", "1.21.1"));
    assert!(mc_range_accepts("[1.21, 1.21.1)", "1.21"));
    let jar = jar_with_toml(JEI_MODS_TOML);
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("jei.jar");
    std::fs::write(&p, jar).unwrap();
    assert_eq!(jar_minecraft_range_rejects(&p, "1.21.1").as_deref(), Some("[1.21, 1.21.1)"));
}
