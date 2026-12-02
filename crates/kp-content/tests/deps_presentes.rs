//! Dependencias ya presentes: no se descargan otra vez aunque vengan de otra fuente o de otro
//! camino (instalada al crear la instancia, cruce Modrinth <-> CurseForge, jar puesto a mano,
//! mod desactivado) y avisos de rango de versión. Datos inventados y un servidor HTTP local que
//! imita las APIs de Modrinth (/v2) y CurseForge (/v1). Sin red real.

use std::io::{Cursor, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

use kp_content::{apply_plan, curseforge, presence, InstalledMod};
use kp_curseforge::CurseForgeClient;
use kp_download::Downloader;
use kp_modrinth::ModrinthClient;
use kp_types::{CancelToken, NullSink};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MC: &str = "1.21.1";
const CF_KEY: &str = "CLAVE-DE-PRUEBA-NO-REAL";

// ------------------------------------------------------------------ datos inventados

/// Jar falso con `fabric.mod.json` (id, versión y dependencias con rango).
fn fabric_jar(id: &str, version: &str, depends: &[(&str, &str)]) -> Vec<u8> {
    let deps: serde_json::Map<String, Value> = depends.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    let meta = json!({ "schemaVersion": 1, "id": id, "version": version, "depends": deps }).to_string();
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zw.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
    zw.write_all(meta.as_bytes()).unwrap();
    zw.finish().unwrap().into_inner()
}

fn sha1_hex(bytes: &[u8]) -> String {
    hex::encode(Sha1::digest(bytes))
}

/// Archivo de Modrinth: nombre, bytes que se sirven.
struct MrVer {
    id: &'static str,
    project: &'static str,
    number: &'static str,
    filename: &'static str,
    deps: &'static [(&'static str, &'static str)],
}

fn mr_bytes(v: &MrVer) -> Vec<u8> {
    match v.id {
        "fapi-v1" => b"FAPI-MODRINTH-0.100.0".to_vec(),
        "sodium-v1" => b"SODIUM-MODRINTH-0.6.0".to_vec(),
        "extra-v1" => b"EXTRA-MODRINTH-1.0".to_vec(),
        "range-v1" => fabric_jar("rangemod", "1.0", &[("fabric-api", ">=0.90.0")]),
        _ => b"?".to_vec(),
    }
}

const MR_VERSIONS: &[MrVer] = &[
    MrVer { id: "fapi-v1", project: "P7dR8mSH", number: "0.100.0", filename: "fabric-api-0.100.0.jar", deps: &[] },
    MrVer { id: "sodium-v1", project: "AANobbMI", number: "0.6.0", filename: "sodium-0.6.0.jar", deps: &[("required", "P7dR8mSH")] },
    MrVer { id: "extra-v1", project: "EXTRAMR1", number: "1.0", filename: "sodium-extra-1.0.jar", deps: &[("required", "P7dR8mSH")] },
    MrVer { id: "range-v1", project: "RANGEMR1", number: "1.0", filename: "rangemod-1.0.jar", deps: &[("required", "P7dR8mSH")] },
];

const MR_PROJECTS: &[(&str, &str)] = &[
    ("P7dR8mSH", "Fabric API"),
    ("AANobbMI", "Sodium"),
    ("EXTRAMR1", "Sodium Extra"),
    ("RANGEMR1", "Rango"),
];

/// Archivo de CurseForge: id de archivo, mod, nombre, bytes y dependencias obligatorias (relationType 3).
struct CfFile {
    id: u64,
    mod_id: u64,
    name: &'static str,
    bytes: &'static [u8],
    deps: &'static [u64],
}

const CF_FILES: &[CfFile] = &[
    CfFile { id: 8001, mod_id: 306612, name: "fabric-api-cf-0.100.0.jar", bytes: b"FAPI-CURSEFORGE-0.100.0", deps: &[] },
    CfFile { id: 8100, mod_id: 394468, name: "sodium-cf-0.6.0.jar", bytes: b"SODIUM-CURSEFORGE-0.6.0", deps: &[306612] },
    CfFile { id: 8200, mod_id: 500001, name: "cfextra-1.0.jar", bytes: b"CFEXTRA-1.0", deps: &[306612] },
];

const CF_MODS: &[(u64, &str)] = &[(306612, "Fabric API"), (394468, "Sodium"), (500001, "CF Extra")];

// ------------------------------------------------------------------ servidor falso

type Hits = Arc<Mutex<Vec<String>>>;

fn respond(base: &str, target: &str) -> (u16, Vec<u8>) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    // Descargas.
    if let Some(name) = path.strip_prefix("/files/") {
        return match MR_VERSIONS.iter().find(|v| v.filename == name) {
            Some(v) => (200, mr_bytes(v)),
            None => (404, Vec::new()),
        };
    }
    if let Some(name) = path.strip_prefix("/dl/") {
        return match CF_FILES.iter().find(|f| f.name == name) {
            Some(f) => (200, f.bytes.to_vec()),
            None => (404, Vec::new()),
        };
    }
    // Modrinth.
    if let Some(rest) = path.strip_prefix("/v2/project/") {
        if let Some(id) = rest.strip_suffix("/version") {
            let _ = query;
            let list: Vec<Value> = MR_VERSIONS.iter().filter(|v| v.project == id).map(|v| mr_version_json(base, v)).collect();
            return (200, serde_json::to_vec(&list).unwrap());
        }
        return match MR_PROJECTS.iter().find(|(pid, _)| *pid == rest) {
            Some((pid, title)) => (200, serde_json::to_vec(&json!({ "id": pid, "slug": pid, "title": title, "project_type": "mod" })).unwrap()),
            None => (404, b"{}".to_vec()),
        };
    }
    if let Some(vid) = path.strip_prefix("/v2/version/") {
        return match MR_VERSIONS.iter().find(|v| v.id == vid) {
            Some(v) => (200, serde_json::to_vec(&mr_version_json(base, v)).unwrap()),
            None => (404, b"{}".to_vec()),
        };
    }
    // CurseForge.
    let Some(rest) = path.strip_prefix("/v1/mods/") else {
        return (404, b"{}".to_vec());
    };
    if let Some(id) = rest.strip_suffix("/files") {
        let Ok(mod_id) = id.parse::<u64>() else { return (404, b"{}".to_vec()) };
        let data: Vec<Value> = CF_FILES.iter().filter(|f| f.mod_id == mod_id).map(|f| cf_file_json(base, f)).collect();
        return (200, json!({ "data": data, "pagination": { "index": 0, "pageSize": 20, "resultCount": data.len(), "totalCount": data.len() } }).to_string().into_bytes());
    }
    let Ok(mod_id) = rest.parse::<u64>() else { return (404, b"{}".to_vec()) };
    match CF_MODS.iter().find(|m| m.0 == mod_id) {
        Some((id, name)) => (
            200,
            json!({ "data": { "id": id, "slug": format!("mod-{id}"), "name": name, "classId": 6, "allowModDistribution": true, "downloadCount": 1 } })
                .to_string()
                .into_bytes(),
        ),
        None => (404, b"{}".to_vec()),
    }
}

fn mr_version_json(base: &str, v: &MrVer) -> Value {
    let bytes = mr_bytes(v);
    let deps: Vec<Value> = v.deps.iter().map(|(t, p)| json!({ "project_id": p, "version_id": null, "dependency_type": t })).collect();
    json!({
        "id": v.id,
        "project_id": v.project,
        "name": v.number,
        "version_number": v.number,
        "version_type": "release",
        "game_versions": [MC],
        "loaders": ["fabric"],
        "date_published": "2026-01-01T00:00:00Z",
        "files": [{ "url": format!("{base}/files/{}", v.filename), "filename": v.filename, "primary": true, "size": bytes.len(), "hashes": { "sha1": sha1_hex(&bytes) } }],
        "dependencies": deps
    })
}

fn cf_file_json(base: &str, f: &CfFile) -> Value {
    json!({
        "id": f.id,
        "modId": f.mod_id,
        "fileName": f.name,
        "displayName": f.name,
        "fileLength": f.bytes.len(),
        "downloadUrl": format!("{base}/dl/{}", f.name),
        "hashes": [{ "value": sha1_hex(f.bytes), "algo": 1 }],
        "gameVersions": [MC, "Fabric"],
        "fileDate": "2026-01-01T00:00:00Z",
        "dependencies": f.deps.iter().map(|m| json!({ "modId": m, "relationType": 3 })).collect::<Vec<_>>(),
    })
}

struct Server {
    base: String,
    hits: Hits,
}

impl Server {
    async fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let hits: Hits = Arc::default();
        let (b, h) = (base.clone(), hits.clone());
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let (b, h) = (b.clone(), h.clone());
                tokio::spawn(async move {
                    let _ = serve(sock, &b, &h).await;
                });
            }
        });
        Server { base, hits }
    }

    fn mr(&self) -> ModrinthClient {
        ModrinthClient::with_base_url(format!("{}/v2", self.base))
    }

    fn cf(&self) -> CurseForgeClient {
        CurseForgeClient::with_base_url(CF_KEY, format!("{}/v1", self.base)).unwrap()
    }

    /// Descargas de archivo (no metadatos) que ha recibido el servidor cuyo nombre contiene `needle`.
    fn downloads_of(&self, needle: &str) -> usize {
        self.hits.lock().unwrap().iter().filter(|t| t.starts_with("/files/") || t.starts_with("/dl/")).filter(|t| t.contains(needle)).count()
    }
}

async fn serve(mut sock: TcpStream, base: &str, hits: &Hits) -> std::io::Result<()> {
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
    hits.lock().unwrap().push(target.clone());
    let (status, body) = respond(base, &target);
    let reason = if status == 200 { "OK" } else { "Not Found" };
    let head = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(&body).await?;
    sock.shutdown().await
}

// ------------------------------------------------------------------ utilidades

fn dl() -> Downloader {
    Downloader::new(4).unwrap()
}

async fn install_mr(server: &Server, game: &Path, project: &str) -> Vec<InstalledMod> {
    let plan = kp_content::plan_install(&server.mr(), &dl(), game, MC, "fabric", project).await.unwrap();
    assert!(plan.unresolved.is_empty(), "sin resolver: {:?}", plan.unresolved);
    apply_plan(&dl(), game, &plan, &NullSink, &CancelToken::new()).await.unwrap()
}

async fn install_cf(server: &Server, game: &Path, mod_id: u64) -> curseforge::CfInstallPlan {
    let plan = curseforge::plan_install(&server.cf(), game, MC, "fabric", mod_id).await.unwrap();
    curseforge::apply_plan(&dl(), game, &plan, &NullSink, &CancelToken::new()).await.unwrap();
    plan
}

fn write_jar(game: &Path, name: &str, bytes: &[u8]) {
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods").join(name), bytes).unwrap();
}

fn mod_files(game: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(game.join("mods")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn mr_ids(plan: &kp_content::InstallPlan) -> Vec<String> {
    plan.items.iter().map(|i| i.project_id.clone()).collect()
}

fn fapi_copies(game: &Path) -> usize {
    mod_files(game).iter().filter(|f| f.contains("fabric-api")).count()
}

// ------------------------------------------------------------------ casos

/// (b) Fabric API instalada al crear la instancia: un mod que la pide no la vuelve a bajar.
#[tokio::test(flavor = "multi_thread")]
async fn fabric_api_de_la_instancia_no_se_duplica() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    install_mr(&server, game.path(), "P7dR8mSH").await;
    assert_eq!(fapi_copies(game.path()), 1);

    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "EXTRAMR1").await.unwrap();
    assert_eq!(mr_ids(&plan), ["EXTRAMR1"], "solo se instala el mod pedido");
    assert!(plan.already_installed.contains(&"P7dR8mSH".to_string()));
    apply_plan(&dl(), game.path(), &plan, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(server.downloads_of("fabric-api"), 1, "Fabric API se descargó una sola vez (al crear)");
    assert_eq!(fapi_copies(game.path()), 1);
}

/// (a) Modrinth -> CurseForge: CurseForge pide 306612 (Fabric API) y ya está como P7dR8mSH.
#[tokio::test(flavor = "multi_thread")]
async fn cf_no_descarga_fabric_api_instalada_desde_modrinth() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    install_mr(&server, game.path(), "P7dR8mSH").await;

    let plan = install_cf(&server, game.path(), 394468).await;
    assert_eq!(plan.items.iter().map(|i| i.project_id.as_str()).collect::<Vec<_>>(), ["394468"]);
    assert!(plan.already_installed.contains(&"306612".to_string()), "{:?}", plan.already_installed);
    assert_eq!(server.downloads_of("fabric-api-cf"), 0, "no se baja la copia de CurseForge");
    assert_eq!(fapi_copies(game.path()), 1);
}

/// (a) CurseForge -> Modrinth: Sodium de Modrinth pide Fabric API (P7dR8mSH) y ya está como 306612.
#[tokio::test(flavor = "multi_thread")]
async fn modrinth_no_descarga_fabric_api_instalada_desde_curseforge() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    install_cf(&server, game.path(), 306612).await;
    assert_eq!(fapi_copies(game.path()), 1);

    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "AANobbMI").await.unwrap();
    assert_eq!(mr_ids(&plan), ["AANobbMI"]);
    assert!(plan.already_installed.contains(&"P7dR8mSH".to_string()), "{:?}", plan.already_installed);
    assert_eq!(server.downloads_of("fabric-api"), 1, "solo la descarga de CurseForge");
}

/// (c) Un jar puesto a mano con el mismo archivo (hash): no se descarga otra vez.
#[tokio::test(flavor = "multi_thread")]
async fn jar_a_mano_con_mismo_hash_no_se_duplica() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    write_jar(game.path(), "mi-fabric-api.jar", b"FAPI-MODRINTH-0.100.0");
    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "EXTRAMR1").await.unwrap();
    assert_eq!(mr_ids(&plan), ["EXTRAMR1"]);
    assert!(plan.already_installed.contains(&"P7dR8mSH".to_string()));
    assert!(plan.reactivate.is_empty());
}

/// (c) Un jar a mano con otro archivo pero el mismo `modId` (fabric-api) cuenta como presente.
#[tokio::test(flavor = "multi_thread")]
async fn jar_a_mano_con_mismo_modid_no_se_duplica() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    write_jar(game.path(), "fabric-api-otra-build.jar", &fabric_jar("fabric-api", "0.100.0+custom", &[]));
    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "AANobbMI").await.unwrap();
    assert_eq!(mr_ids(&plan), ["AANobbMI"], "sodium sí se instala");
    assert!(plan.already_installed.contains(&"P7dR8mSH".to_string()));
    apply_plan(&dl(), game.path(), &plan, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(server.downloads_of("fabric-api"), 0);
    assert_eq!(fapi_copies(game.path()), 1);
}

/// (c) Un jar a mano que dependa de otro: el mod nuevo que pide esa dependencia no la duplica.
#[tokio::test(flavor = "multi_thread")]
async fn mod_a_mano_como_dependencia_no_se_duplica() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    write_jar(game.path(), "fabric-api-manual.jar", &fabric_jar("fabric-api", "0.100.0", &[]));
    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "RANGEMR1").await.unwrap();
    assert_eq!(mr_ids(&plan), ["RANGEMR1"]);
    apply_plan(&dl(), game.path(), &plan, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(fapi_copies(game.path()), 1);
}

/// (d) Dependencia desactivada: se reactiva (renombrar) sin volver a descargarla.
#[tokio::test(flavor = "multi_thread")]
async fn dependencia_desactivada_se_reactiva_sin_descargar() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    install_mr(&server, game.path(), "P7dR8mSH").await;
    let fapi = game.path().join("mods").join("fabric-api-0.100.0.jar");
    std::fs::rename(&fapi, game.path().join("mods").join("fabric-api-0.100.0.jar.disabled")).unwrap();

    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "EXTRAMR1").await.unwrap();
    assert_eq!(plan.reactivate, ["fabric-api-0.100.0.jar.disabled"]);
    assert!(plan.items.is_empty() || !mr_ids(&plan).contains(&"P7dR8mSH".to_string()));
    let before = server.downloads_of("fabric-api");
    apply_plan(&dl(), game.path(), &plan, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(server.downloads_of("fabric-api"), before, "no se descarga");
    assert!(fapi.exists(), "la dependencia vuelve a estar activa");
    assert_eq!(fapi_copies(game.path()), 1);
}

/// (d) Mod pedido por el usuario y desactivado: no se reactiva, se avisa.
#[tokio::test(flavor = "multi_thread")]
async fn mod_pedido_desactivado_avisa_y_no_se_toca() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    install_mr(&server, game.path(), "P7dR8mSH").await;
    std::fs::rename(game.path().join("mods/fabric-api-0.100.0.jar"), game.path().join("mods/fabric-api-0.100.0.jar.disabled")).unwrap();

    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "P7dR8mSH").await.unwrap();
    assert!(plan.reactivate.is_empty());
    assert_eq!(plan.notes.len(), 1, "{:?}", plan.notes);
    assert!(mod_files(game.path()).contains(&"fabric-api-0.100.0.jar.disabled".to_string()));
}

/// (2) La dependencia instalada no cumple el rango que pide el mod nuevo: se avisa, sin segunda copia.
#[tokio::test(flavor = "multi_thread")]
async fn rango_incompatible_avisa_sin_segunda_copia() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    write_jar(game.path(), "fabric-api-vieja.jar", &fabric_jar("fabric-api", "0.50.0", &[]));
    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "RANGEMR1").await.unwrap();
    let installed = apply_plan(&dl(), game.path(), &plan, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(fapi_copies(game.path()), 1, "no se instala otra Fabric API");
    let names: Vec<String> = installed.iter().map(|m| m.filename.clone()).collect();
    let warnings = presence::range_warnings(game.path(), &names).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("0.50.0") && warnings[0].contains(">=0.90.0"), "{warnings:?}");
}

/// (2) Rango compatible: sin avisos.
#[tokio::test(flavor = "multi_thread")]
async fn rango_compatible_no_avisa() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    write_jar(game.path(), "fabric-api-nueva.jar", &fabric_jar("fabric-api", "0.100.0", &[]));
    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "RANGEMR1").await.unwrap();
    let installed = apply_plan(&dl(), game.path(), &plan, &NullSink, &CancelToken::new()).await.unwrap();
    let names: Vec<String> = installed.iter().map(|m| m.filename.clone()).collect();
    assert!(presence::range_warnings(game.path(), &names).unwrap().is_empty());
}

/// La detección no depende del manifiesto: un mod sin entrada ni jar no cuenta como presente.
#[tokio::test(flavor = "multi_thread")]
async fn sin_nada_instalado_se_descarga() {
    let server = Server::start().await;
    let game = tempfile::tempdir().unwrap();
    let plan = kp_content::plan_install(&server.mr(), &dl(), game.path(), MC, "fabric", "EXTRAMR1").await.unwrap();
    assert_eq!(mr_ids(&plan), ["EXTRAMR1", "P7dR8mSH"]);
}
