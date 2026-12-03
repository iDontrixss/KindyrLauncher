//! Tests de kp-content contra un servidor HTTP local (127.0.0.1, puerto 0) que sirve una API
//! de Modrinth inventada: proyectos, versiones y archivos ficticios. Sin red.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

use kp_content::{apply_plan, is_safe_filename, list_installed, plan_install, remove, InstalledMod};
use kp_download::Downloader;
use kp_modrinth::ModrinthClient;
use kp_types::{CancelToken, ErrorCode, NullSink};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MC: &str = "1.21.1";

// ------------------------------------------------------------------ universo ficticio

/// Versión inventada. `sha_src` es el contenido que dice el hash; `content` lo que se sirve.
struct Ver {
    id: &'static str,
    project: &'static str,
    number: &'static str,
    vtype: &'static str,
    loaders: &'static [&'static str],
    deps: &'static [(&'static str, Option<&'static str>, Option<&'static str>)],
    filename: &'static str,
    content: &'static [u8],
    sha_src: &'static [u8],
}

const PROJECTS: &[(&str, &str)] = &[
    ("chain1", "Cadena 1"),
    ("chain2", "Cadena 2"),
    ("chain3", "Cadena 3"),
    ("cyc1", "Ciclo 1"),
    ("cyc2", "Ciclo 2"),
    ("rootopt", "Raiz con opcional"),
    ("optdep", "Opcional"),
    ("fixroot", "Raiz con version fijada"),
    ("fixdep", "Fijada"),
    ("needsnover", "Necesita algo sin version"),
    ("nover", "Sin version compatible"),
    ("solo", "Independiente"),
    ("usesolo", "Usa solo"),
    ("badroot", "Raiz con hash malo"),
    ("badhash", "Hash malo"),
    ("evilmod", "Nombre malicioso"),
    ("qmod", "Solo Fabric"),
    ("incroot", "Incompatible con solo"),
];

/// Orden de la API: de la versión más nueva a la más antigua.
const VERSIONS: &[Ver] = &[
    Ver { id: "chain1-v1", project: "chain1", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("required", Some("chain2"), None)], filename: "chain1-1.0.0.jar", content: b"chain1", sha_src: b"chain1" },
    Ver { id: "chain2-v1", project: "chain2", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("required", Some("chain3"), None)], filename: "chain2-1.0.0.jar", content: b"chain2", sha_src: b"chain2" },
    Ver { id: "chain3-v1", project: "chain3", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[], filename: "chain3-1.0.0.jar", content: b"chain3", sha_src: b"chain3" },
    Ver { id: "cyc1-v1", project: "cyc1", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("required", Some("cyc2"), None)], filename: "cyc1.jar", content: b"cyc1", sha_src: b"cyc1" },
    Ver { id: "cyc2-v1", project: "cyc2", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("required", Some("cyc1"), None)], filename: "cyc2.jar", content: b"cyc2", sha_src: b"cyc2" },
    Ver { id: "rootopt-v1", project: "rootopt", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("optional", Some("optdep"), None)], filename: "rootopt.jar", content: b"rootopt", sha_src: b"rootopt" },
    Ver { id: "optdep-v1", project: "optdep", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[], filename: "optdep.jar", content: b"optdep", sha_src: b"optdep" },
    Ver { id: "fixroot-v1", project: "fixroot", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("required", Some("fixdep"), Some("fixdep-v1"))], filename: "fixroot.jar", content: b"fixroot", sha_src: b"fixroot" },
    Ver { id: "fixdep-v2", project: "fixdep", number: "2.0.0", vtype: "release", loaders: &["fabric"], deps: &[], filename: "fixdep-2.0.0.jar", content: b"fixdep2", sha_src: b"fixdep2" },
    Ver { id: "fixdep-v1", project: "fixdep", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[], filename: "fixdep-1.0.0.jar", content: b"fixdep1", sha_src: b"fixdep1" },
    Ver { id: "needsnover-v1", project: "needsnover", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("required", Some("nover"), None)], filename: "needsnover.jar", content: b"needsnover", sha_src: b"needsnover" },
    Ver { id: "solo-v1", project: "solo", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[], filename: "solo.jar", content: b"solo", sha_src: b"solo" },
    Ver { id: "usesolo-v1", project: "usesolo", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("required", Some("solo"), None)], filename: "usesolo.jar", content: b"usesolo", sha_src: b"usesolo" },
    Ver { id: "badroot-v1", project: "badroot", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("required", Some("badhash"), None)], filename: "badroot.jar", content: b"badroot", sha_src: b"badroot" },
    Ver { id: "badhash-v1", project: "badhash", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[], filename: "badhash.jar", content: b"other-bytes", sha_src: b"expected-bytes" },
    Ver { id: "evilmod-v1", project: "evilmod", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[], filename: "../evil.jar", content: b"evil", sha_src: b"evil" },
    Ver { id: "qmod-v1", project: "qmod", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[], filename: "qmod.jar", content: b"qmod", sha_src: b"qmod" },
    Ver { id: "incroot-v1", project: "incroot", number: "1.0.0", vtype: "release", loaders: &["fabric"], deps: &[("incompatible", Some("solo"), None)], filename: "incroot.jar", content: b"incroot", sha_src: b"incroot" },
];

fn version_json(base: &str, v: &Ver) -> Value {
    let deps: Vec<Value> = v
        .deps
        .iter()
        .map(|(t, p, vid)| json!({ "project_id": p, "version_id": vid, "dependency_type": t }))
        .collect();
    json!({
        "id": v.id,
        "project_id": v.project,
        "name": v.number,
        "version_number": v.number,
        "version_type": v.vtype,
        "game_versions": [MC],
        "loaders": v.loaders,
        "date_published": "2025-01-01T00:00:00Z",
        "files": [{
            "url": format!("{base}/files/{}.jar", v.id),
            "filename": v.filename,
            "primary": true,
            "size": v.content.len(),
            "hashes": { "sha1": hex::encode(Sha1::digest(v.sha_src)) }
        }],
        "dependencies": deps
    })
}

/// Enrutado de la API falsa. `query` puede pedir `loaders` como JSON en la URL codificada.
fn respond(base: &str, target: &str) -> (u16, Vec<u8>) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if let Some(rest) = path.strip_prefix("/v2/project/") {
        if let Some(id) = rest.strip_suffix("/version") {
            let want = if query.contains("quilt") {
                Some("quilt")
            } else if query.contains("fabric") {
                Some("fabric")
            } else {
                None
            };
            let list: Vec<Value> = VERSIONS
                .iter()
                .filter(|v| v.project == id)
                .filter(|v| want.is_none_or(|w| v.loaders.contains(&w)))
                .map(|v| version_json(base, v))
                .collect();
            return (200, serde_json::to_vec(&list).unwrap());
        }
        return match PROJECTS.iter().find(|(pid, _)| *pid == rest) {
            Some((pid, title)) => (
                200,
                serde_json::to_vec(&json!({ "id": pid, "slug": pid, "title": title, "project_type": "mod" })).unwrap(),
            ),
            None => (404, b"{}".to_vec()),
        };
    }
    if let Some(vid) = path.strip_prefix("/v2/version/") {
        return match VERSIONS.iter().find(|v| v.id == vid) {
            Some(v) => (200, serde_json::to_vec(&version_json(base, v)).unwrap()),
            None => (404, b"{}".to_vec()),
        };
    }
    if let Some(name) = path.strip_prefix("/files/") {
        return match VERSIONS.iter().find(|v| format!("{}.jar", v.id) == name) {
            Some(v) => (200, v.content.to_vec()),
            None => (404, Vec::new()),
        };
    }
    (404, b"{}".to_vec())
}

// ------------------------------------------------------------------ servidor

struct Server {
    base: String,
    hits: Arc<Mutex<Vec<String>>>,
}

impl Server {
    async fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let hits: Arc<Mutex<Vec<String>>> = Arc::default();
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

    fn client(&self) -> ModrinthClient {
        ModrinthClient::with_base_url(format!("{}/v2", self.base))
    }

    /// Peticiones de archivos (no de metadatos) recibidas hasta ahora.
    fn file_hits(&self) -> usize {
        self.hits.lock().unwrap().iter().filter(|t| t.starts_with("/files/")).count()
    }
}

async fn serve(mut sock: TcpStream, base: &str, hits: &Mutex<Vec<String>>) -> std::io::Result<()> {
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
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(&body).await?;
    sock.shutdown().await
}

// ------------------------------------------------------------------ utilidades

fn downloader() -> Downloader {
    Downloader::new(4).unwrap()
}

/// Planifica y aplica la instalación de un proyecto para Fabric 1.21.1.
async fn install(server: &Server, game: &Path, project: &str) -> Vec<InstalledMod> {
    let dl = downloader();
    let plan = plan_install(&server.client(), &dl, game, MC, "fabric", project).await.unwrap();
    assert!(plan.unresolved.is_empty(), "sin resolver: {:?}", plan.unresolved);
    apply_plan(&dl, game, &plan, &NullSink, &CancelToken::new()).await.unwrap()
}

fn mods_file(game: &Path, name: &str) -> std::path::PathBuf {
    game.join("mods").join(name)
}

fn ids(items: &[kp_content::PlanItem]) -> Vec<String> {
    items.iter().map(|i| i.project_id.clone()).collect()
}

// ------------------------------------------------------------------ tests

#[tokio::test(flavor = "multi_thread")]
async fn dependencia_transitiva_se_instala_en_anchura() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("minecraft");
    let dl = downloader();

    let plan = plan_install(&server.client(), &dl, &game, MC, "fabric", "chain1").await.unwrap();
    assert_eq!(ids(&plan.items), ["chain1", "chain2", "chain3"]);
    assert_eq!(plan.items[1].required_by.as_deref(), Some("chain1"));
    assert_eq!(plan.items[2].required_by.as_deref(), Some("chain2"));
    assert!(plan.items[0].required_by.is_none());

    let installed = apply_plan(&dl, &game, &plan, &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(installed.len(), 3);
    assert!(mods_file(&game, "chain3-1.0.0.jar").exists());
    assert_eq!(list_installed(&game).unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn ciclo_no_repite_ni_recurre() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let plan = plan_install(&server.client(), &downloader(), &tmp.path().join("g"), MC, "fabric", "cyc1")
        .await
        .unwrap();
    assert_eq!(ids(&plan.items), ["cyc1", "cyc2"]);
    assert!(plan.unresolved.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn dependencia_opcional_no_se_instala() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let plan = plan_install(&server.client(), &downloader(), &tmp.path().join("g"), MC, "fabric", "rootopt")
        .await
        .unwrap();
    assert_eq!(ids(&plan.items), ["rootopt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn version_fijada_por_la_dependencia_se_usa() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let plan = plan_install(&server.client(), &downloader(), &tmp.path().join("g"), MC, "fabric", "fixroot")
        .await
        .unwrap();
    let dep = plan.items.iter().find(|i| i.project_id == "fixdep").expect("fixdep en el plan");
    // La más nueva sería fixdep-v2; la dependencia fija fixdep-v1.
    assert_eq!(dep.version.id, "fixdep-v1");
}

#[tokio::test(flavor = "multi_thread")]
async fn sin_version_compatible_queda_sin_resolver_y_no_descarga() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("g");
    let dl = downloader();
    let plan = plan_install(&server.client(), &dl, &game, MC, "fabric", "needsnover").await.unwrap();
    assert!(plan.unresolved.contains(&"nover".to_string()));

    let err = apply_plan(&dl, &game, &plan, &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidMetadata);
    assert_eq!(server.file_hits(), 0, "no debe descargar nada");
    assert!(!mods_file(&game, "needsnover.jar").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn ya_instalado_no_se_repite() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("g");
    install(&server, &game, "solo").await;

    let plan = plan_install(&server.client(), &downloader(), &game, MC, "fabric", "usesolo").await.unwrap();
    assert_eq!(ids(&plan.items), ["usesolo"]);
    assert_eq!(plan.already_installed, ["solo"]);

    let plan = plan_install(&server.client(), &downloader(), &game, MC, "fabric", "solo").await.unwrap();
    assert!(plan.items.is_empty());
    assert_eq!(plan.already_installed, ["solo"]);
    let out = apply_plan(&downloader(), &game, &plan, &NullSink, &CancelToken::new()).await.unwrap();
    assert!(out.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn sha1_incorrecto_no_deja_archivos_ni_toca_el_manifiesto() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("g");
    install(&server, &game, "solo").await;
    let manifest_before = std::fs::read(game.join("kindyr-content.json")).unwrap();

    let dl = downloader();
    let plan = plan_install(&server.client(), &dl, &game, MC, "fabric", "badroot").await.unwrap();
    assert_eq!(ids(&plan.items), ["badroot", "badhash"]);
    let err = apply_plan(&dl, &game, &plan, &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::HashMismatch);

    assert!(!mods_file(&game, "badroot.jar").exists());
    assert!(!mods_file(&game, "badhash.jar").exists());
    assert!(!mods_file(&game, "badhash.jar.part").exists());
    assert_eq!(std::fs::read(game.join("kindyr-content.json")).unwrap(), manifest_before);
    assert_eq!(list_installed(&game).unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn quilt_usa_version_fabric_si_no_hay_de_quilt() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("g");
    let dl = downloader();
    let plan = plan_install(&server.client(), &dl, &game, MC, "quilt", "qmod").await.unwrap();
    assert_eq!(ids(&plan.items), ["qmod"]);
    assert!(plan.items[0].version.loaders.contains(&"fabric".to_string()));
    apply_plan(&dl, &game, &plan, &NullSink, &CancelToken::new()).await.unwrap();
    assert!(mods_file(&game, "qmod.jar").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn nombre_de_archivo_malicioso_se_rechaza() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("g");
    let dl = downloader();
    let plan = plan_install(&server.client(), &dl, &game, MC, "fabric", "evilmod").await.unwrap();
    assert!(plan.unresolved.contains(&"evilmod".to_string()));

    let err = apply_plan(&dl, &game, &plan, &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidMetadata);
    assert_eq!(server.file_hits(), 0);
    assert!(!game.join("evil.jar").exists());
    assert!(!game.join("mods").join("..").join("evil.jar").exists());

    for bad in ["../x.jar", "a/b.jar", "..\\x.jar", "C:x.jar", ".oculto.jar", "", "a..b.jar", "nul\u{0}.jar"] {
        assert!(!is_safe_filename(bad), "debe rechazar {bad:?}");
    }
    assert!(is_safe_filename("sodium-0.6.0+mc1.21.1.jar"));
}

#[tokio::test(flavor = "multi_thread")]
async fn quitar_con_y_sin_dependientes() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("g");
    install(&server, &game, "solo").await;
    install(&server, &game, "chain1").await;

    // chain2 es dependencia de chain1: no se puede quitar sola.
    let err = remove(&game, "chain2").unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid);
    assert!(err.message.contains("chain2") || err.to_string().contains("chain1"));

    // Quitar chain1 arrastra sus dependencias que nadie más necesita, pero no solo.
    let removed = remove(&game, "chain1").unwrap();
    assert_eq!(removed, ["chain1", "chain2", "chain3"]);
    assert!(!mods_file(&game, "chain3-1.0.0.jar").exists());
    let left: Vec<String> = list_installed(&game).unwrap().into_iter().map(|m| m.project_id).collect();
    assert_eq!(left, ["solo"]);

    // Sin dependientes: se quita solo el pedido.
    assert_eq!(remove(&game, "solo").unwrap(), ["solo"]);
    assert!(list_installed(&game).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn dependencia_pedida_por_el_usuario_no_se_arrastra() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("g");
    install(&server, &game, "solo").await;
    install(&server, &game, "usesolo").await;

    // solo ya estaba instalado a mano (required_by = None): quitar usesolo no lo borra.
    let removed = remove(&game, "usesolo").unwrap();
    assert_eq!(removed, ["usesolo"]);
    assert_eq!(list_installed(&game).unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn incompatible_con_instalado_se_detecta() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("g");
    install(&server, &game, "solo").await;

    let dl = downloader();
    let plan = plan_install(&server.client(), &dl, &game, MC, "fabric", "incroot").await.unwrap();
    assert_eq!(plan.conflicts, ["solo"]);
    let err = apply_plan(&dl, &game, &plan, &NullSink, &CancelToken::new()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid);
    assert!(!mods_file(&game, "incroot.jar").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_antes_de_descargar_no_crea_archivos() {
    let server = Server::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("g");
    let dl = downloader();
    let plan = plan_install(&server.client(), &dl, &game, MC, "fabric", "chain1").await.unwrap();
    let cancel = CancelToken::new();
    cancel.cancel();
    let err = apply_plan(&dl, &game, &plan, &NullSink, &cancel).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert!(!game.join("mods").join("chain1-1.0.0.jar").exists());
    assert!(list_installed(&game).unwrap().is_empty());
}
