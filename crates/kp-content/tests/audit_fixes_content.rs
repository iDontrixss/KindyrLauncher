//! Tests sin red de los arreglos de la auditoría en kp-content (paquete F-CONTENT): orden y pérdida de datos
//! en reemplazo/instalación/borrado, recuperación del manifiesto con `.bak`, política https + hash, exportación.
//! Usan carpetas temporales y, donde hace falta, un servidor HTTP local (127.0.0.1, puerto 0).
//!
//! Para simular "el archivo no se puede borrar" (jar abierto por el juego) se usa una carpeta no vacía con el
//! nombre del archivo: `remove_file` falla en cualquier sistema, y renombrarla a `.disabled` sí es posible.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kp_content::curseforge::{self, CfInstallPlan, CfPlanItem};
use kp_content::export;
use kp_content::replace::{replace_file, NewFile};
use kp_content::single::{install_single, SingleEntry, SingleFile};
use kp_content::{apply_plan, list_installed, presence, InstallPlan, PlanItem};
use kp_download::Downloader;
use kp_modrinth::Version;
use kp_types::{CancelToken, ErrorCode, NullSink};
use serde_json::json;
use sha1::{Digest, Sha1};

// ------------------------------------------------------------------ utilidades

fn sha1_hex(data: &[u8]) -> String {
    hex::encode(Sha1::digest(data))
}

/// Servidor HTTP mínimo: sirve `files` por ruta y responde 404 al resto. Devuelve `http://127.0.0.1:<puerto>`.
fn serve(files: HashMap<String, Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let files = Arc::new(files);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let files = Arc::clone(&files);
            std::thread::spawn(move || handle(stream, &files));
        }
    });
    format!("http://{addr}")
}

fn handle(mut stream: TcpStream, files: &HashMap<String, Vec<u8>>) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => return,
        }
    }
    let text = String::from_utf8_lossy(&head).to_string();
    let path = text.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/").to_string();
    let response = match files.get(&path) {
        Some(body) => {
            let mut r = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
            r.extend_from_slice(body);
            r
        }
        None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
    };
    let _ = stream.write_all(&response);
}

fn dl() -> Downloader {
    Downloader::new(4).unwrap().with_retries(0)
}

fn manifest_path(game: &Path) -> PathBuf {
    game.join("kindyr-content.json")
}

/// Escribe un manifiesto con entradas `(project_id, filename, required_by, kind)`.
fn seed(game: &Path, mods: &[(&str, &str, Option<&str>, Option<&str>)], requires: serde_json::Value) {
    let list: Vec<_> = mods
        .iter()
        .map(|(id, file, by, kind)| {
            let mut m = json!({ "projectId": id, "title": id, "versionId": "v1", "versionNumber": "1", "filename": file, "sha1": "00", "requiredBy": by });
            if let Some(k) = kind {
                m["kind"] = json!(k);
            }
            m
        })
        .collect();
    std::fs::write(manifest_path(game), serde_json::to_vec_pretty(&json!({ "version": 1, "mods": list, "requires": requires })).unwrap()).unwrap();
}

/// Crea un "archivo imborrable": una carpeta no vacía con ese nombre.
fn make_undeletable(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    std::fs::write(path.join("dentro.txt"), b"x").unwrap();
}

// ------------------------------------------------------------------ S7-01: replace_file

#[tokio::test]
async fn replace_file_commits_manifest_before_deleting_old_and_survives_locked_old() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    // El jar viejo no se puede borrar (en uso).
    make_undeletable(&game.join("mods/old.jar"));
    seed(game, &[("proj", "old.jar", None, None)], json!({}));
    let new_bytes = b"nuevo-contenido".to_vec();
    let base = serve(HashMap::from([("/new.jar".to_string(), new_bytes.clone())]));

    let new = NewFile {
        url: format!("{base}/new.jar"),
        filename: "new.jar".into(),
        sha1: sha1_hex(&new_bytes),
        size: new_bytes.len() as u64,
        version_id: "v2".into(),
        version_number: "2".into(),
    };
    // Antes devolvía Err con el manifiesto ya cambiado; ahora tiene éxito y deja el viejo desactivado.
    let updated = replace_file(&dl(), game, "mod", "old.jar", new, "modrinth", &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(updated.filename, "new.jar");
    let listed = list_installed(game).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].filename, "new.jar");
    assert_eq!(std::fs::read(game.join("mods/new.jar")).unwrap(), new_bytes);
    assert!(!game.join("mods/old.jar").exists(), "el viejo no debe seguir activo (dos versiones del mismo mod)");
    assert!(game.join("mods/old.jar.disabled").exists(), "el viejo se desactiva cuando no se puede borrar");
}

#[tokio::test]
async fn replace_file_removes_old_and_disabled_variant_normally() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods/old.jar"), b"old").unwrap();
    std::fs::write(game.join("mods/old.jar.disabled"), b"old").unwrap();
    seed(game, &[("proj", "old.jar", None, None)], json!({}));
    let bytes = b"v2".to_vec();
    let base = serve(HashMap::from([("/new.jar".to_string(), bytes.clone())]));
    let new = NewFile {
        url: format!("{base}/new.jar"),
        filename: "new.jar".into(),
        sha1: sha1_hex(&bytes),
        size: bytes.len() as u64,
        version_id: "v2".into(),
        version_number: "2".into(),
    };
    replace_file(&dl(), game, "mod", "old.jar", new, "modrinth", &NullSink, &CancelToken::new()).await.unwrap();
    assert!(game.join("mods/new.jar").exists());
    assert!(!game.join("mods/old.jar").exists());
    assert!(!game.join("mods/old.jar.disabled").exists());
}

#[tokio::test]
async fn replace_file_requires_https_and_hash() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods/old.jar"), b"old").unwrap();
    seed(game, &[("proj", "old.jar", None, None)], json!({}));
    let mk = |url: &str, sha1: &str| NewFile {
        url: url.to_string(),
        filename: "new.jar".into(),
        sha1: sha1.to_string(),
        size: 3,
        version_id: "v2".into(),
        version_number: "2".into(),
    };
    // URL http no local: rechazada sin tocar la red.
    let e = replace_file(&dl(), game, "mod", "old.jar", mk("http://example.com/new.jar", &sha1_hex(b"abc")), "modrinth", &NullSink, &CancelToken::new())
        .await
        .err()
        .unwrap();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    // Hash vacío: rechazado.
    let e = replace_file(&dl(), game, "mod", "old.jar", mk("https://cdn.example.com/new.jar", ""), "modrinth", &NullSink, &CancelToken::new())
        .await
        .err()
        .unwrap();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    // Nada cambió.
    assert_eq!(list_installed(game).unwrap()[0].filename, "old.jar");
    assert!(game.join("mods/old.jar").exists());
    assert!(!game.join("mods/new.jar").exists());
}

#[tokio::test]
async fn replace_file_without_entry_removes_only_what_it_created() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    seed(game, &[("proj", "other.jar", None, None)], json!({}));
    let bytes = b"contenido".to_vec();
    let base = serve(HashMap::from([("/new.jar".to_string(), bytes.clone())]));
    let mk = || NewFile {
        url: format!("{base}/new.jar"),
        filename: "new.jar".into(),
        sha1: sha1_hex(&bytes),
        size: bytes.len() as u64,
        version_id: "v2".into(),
        version_number: "2".into(),
    };
    // La entrada "old.jar" no existe: falla el manifiesto y el archivo recién creado se borra.
    assert!(replace_file(&dl(), game, "mod", "old.jar", mk(), "modrinth", &NullSink, &CancelToken::new()).await.is_err());
    assert!(!game.join("mods/new.jar").exists(), "no debe quedar un jar suelto sin registrar");
    // Si new.jar ya existía (y coincide), un fallo del manifiesto NO lo borra.
    std::fs::write(game.join("mods/new.jar"), &bytes).unwrap();
    assert!(replace_file(&dl(), game, "mod", "old.jar", mk(), "modrinth", &NullSink, &CancelToken::new()).await.is_err());
    assert!(game.join("mods/new.jar").exists(), "un archivo preexistente no se borra");
}

// ------------------------------------------------------------------ S7-02: install_single

fn single_file(base: &str, bytes: &[u8]) -> SingleFile {
    SingleFile { url: format!("{base}/pack.zip"), filename: "pack.zip".into(), sha1: sha1_hex(bytes), size: bytes.len() as u64 }
}

fn single_entry() -> SingleEntry {
    SingleEntry { project_id: "rp1".into(), title: "Pack".into(), version_id: "v1".into(), version_number: "1".into(), source: "modrinth".into() }
}

#[tokio::test]
async fn install_single_keeps_preexisting_file_when_manifest_fails() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    let bytes = b"resource-pack".to_vec();
    let base = serve(HashMap::from([("/pack.zip".to_string(), bytes.clone())]));
    // Un directorio con el nombre del manifiesto hace fallar su lectura/escritura.
    std::fs::create_dir_all(manifest_path(game)).unwrap();
    std::fs::create_dir_all(game.join("resourcepacks")).unwrap();
    std::fs::write(game.join("resourcepacks/pack.zip"), &bytes).unwrap();

    let r = install_single(&dl(), game, "resourcepack", single_entry(), &single_file(&base, &bytes), &NullSink, &CancelToken::new()).await;
    assert!(r.is_err());
    assert!(game.join("resourcepacks/pack.zip").exists(), "el archivo que ya estaba no se pierde");

    // Sin archivo previo, el recién descargado sí se retira al fallar el manifiesto.
    std::fs::remove_file(game.join("resourcepacks/pack.zip")).unwrap();
    let r = install_single(&dl(), game, "resourcepack", single_entry(), &single_file(&base, &bytes), &NullSink, &CancelToken::new()).await;
    assert!(r.is_err());
    assert!(!game.join("resourcepacks/pack.zip").exists());
}

#[tokio::test]
async fn install_single_locked_old_file_does_not_leave_duplicate() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    let bytes = b"resource-pack-v2".to_vec();
    let base = serve(HashMap::from([("/pack.zip".to_string(), bytes.clone())]));
    std::fs::create_dir_all(game.join("resourcepacks")).unwrap();
    make_undeletable(&game.join("resourcepacks/old.zip"));
    seed(game, &[("rp1", "old.zip", None, Some("resourcepack"))], json!({}));

    let entry = install_single(&dl(), game, "resourcepack", single_entry(), &single_file(&base, &bytes), &NullSink, &CancelToken::new())
        .await
        .unwrap();
    assert_eq!(entry.filename, "pack.zip");
    assert!(game.join("resourcepacks/pack.zip").exists());
    assert!(!game.join("resourcepacks/old.zip").exists());
    assert!(game.join("resourcepacks/old.zip.disabled").exists());
}

// ------------------------------------------------------------------ S7-03 / H1-05: remove parcial

#[test]
fn remove_deletes_what_it_can_and_keeps_the_rest_listed() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods/root.jar"), b"r").unwrap();
    std::fs::write(game.join("mods/dep1.jar"), b"d").unwrap();
    std::fs::write(game.join("mods/dep1.jar.disabled"), b"d").unwrap();
    make_undeletable(&game.join("mods/dep2.jar")); // bloqueada
    seed(
        game,
        &[("root", "root.jar", None, None), ("dep1", "dep1.jar", Some("root"), None), ("dep2", "dep2.jar", Some("root"), None)],
        json!({ "root": ["dep1", "dep2"] }),
    );
    let err = kp_content::remove(game, "root").expect_err("error parcial");
    assert_eq!(err.code, ErrorCode::Disk);
    // Lo borrado desaparece del disco y del manifiesto; lo bloqueado sigue listado (y en disco).
    assert!(!game.join("mods/root.jar").exists());
    assert!(!game.join("mods/dep1.jar").exists());
    assert!(!game.join("mods/dep1.jar.disabled").exists());
    assert!(game.join("mods/dep2.jar").exists());
    let listed = list_installed(game).unwrap();
    assert_eq!(listed.iter().map(|m| m.project_id.as_str()).collect::<Vec<_>>(), vec!["dep2"]);
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(manifest_path(game)).unwrap()).unwrap();
    assert!(raw["requires"].get("root").is_none());
}

#[test]
fn remove_changes_nothing_if_the_requested_file_cannot_be_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    make_undeletable(&game.join("mods/root.jar"));
    std::fs::write(game.join("mods/dep1.jar"), b"d").unwrap();
    seed(game, &[("root", "root.jar", None, None), ("dep1", "dep1.jar", Some("root"), None)], json!({ "root": ["dep1"] }));
    assert!(kp_content::remove(game, "root").is_err());
    assert!(game.join("mods/dep1.jar").exists(), "las dependencias no se tocan si falla el archivo pedido");
    assert_eq!(list_installed(game).unwrap().len(), 2);
}

#[test]
fn remove_validates_every_name_before_deleting_anything() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods/root.jar"), b"r").unwrap();
    seed(game, &[("root", "root.jar", None, None), ("dep1", "../evil.jar", Some("root"), None)], json!({ "root": ["dep1"] }));
    let e = kp_content::remove(game, "root").err().unwrap();
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
    assert!(game.join("mods/root.jar").exists(), "no se borró nada antes de validar");
    assert_eq!(list_installed(game).unwrap().len(), 2);
}

#[test]
fn remove_uses_the_kind_folder_and_disabled_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("resourcepacks")).unwrap();
    std::fs::write(game.join("resourcepacks/rp.zip.disabled"), b"x").unwrap();
    seed(game, &[("rp", "rp.zip", None, Some("resourcepack"))], json!({}));
    assert_eq!(kp_content::remove(game, "rp").unwrap(), vec!["rp".to_string()]);
    assert!(!game.join("resourcepacks/rp.zip.disabled").exists());
}

#[test]
fn curseforge_remove_is_partial_too() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods/root.jar"), b"r").unwrap();
    make_undeletable(&game.join("mods/dep.jar"));
    let mut mods = json!([
        { "projectId": "1", "title": "r", "versionId": "1", "versionNumber": "1", "filename": "root.jar", "sha1": "00", "requiredBy": null, "source": "curseforge" },
        { "projectId": "2", "title": "d", "versionId": "1", "versionNumber": "1", "filename": "dep.jar", "sha1": "00", "requiredBy": "1", "source": "curseforge" }
    ]);
    std::fs::write(manifest_path(game), serde_json::to_vec(&json!({ "version": 1, "mods": mods.take(), "requires": { "1": ["2"] } })).unwrap()).unwrap();
    assert!(curseforge::remove(game, "1").is_err());
    assert!(!game.join("mods/root.jar").exists());
    let left = list_installed(game).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].project_id, "2");
    assert_eq!(left[0].source.as_deref(), Some("curseforge"), "se conserva el proveedor");
}

// ------------------------------------------------------------------ K-08 / S7-05: manifiesto con .bak

#[test]
fn corrupt_manifest_is_restored_from_bak_and_is_detectable() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods/a.jar"), b"a").unwrap();
    std::fs::write(game.join("mods/b.jar"), b"b").unwrap();
    std::fs::write(game.join("mods/c.jar"), b"c").unwrap();
    seed(game, &[("a", "a.jar", None, None), ("b", "b.jar", Some("a"), None), ("c", "c.jar", None, None)], json!({ "a": ["b"] }));
    // Una operación válida deja el manifiesto y su copia .bak.
    kp_content::remove(game, "c").unwrap();
    let bak = game.join("kindyr-content.json.bak");
    assert!(bak.exists(), "debe existir la copia .bak");

    // Se corrompe el principal (truncado).
    let raw = std::fs::read(manifest_path(game)).unwrap();
    std::fs::write(manifest_path(game), &raw[..raw.len() / 2]).unwrap();

    let listed = list_installed(game).unwrap();
    assert_eq!(listed.len(), 2, "se recupera el estado de la copia .bak, no un manifiesto vacío");
    let rec = kp_content::take_manifest_recovery(game).expect("la recuperación debe ser detectable");
    assert!(rec.restored_from_backup);
    assert!(rec.quarantined.exists());
    assert_eq!(kp_content::quarantined_manifests(game).len(), 1);
    assert!(kp_content::take_manifest_recovery(game).is_none(), "el aviso se entrega una sola vez");
    // Y el grafo de dependencias sigue protegiendo: b es dependencia de a.
    assert!(kp_content::remove(game, "b").is_err());
}

#[test]
fn corrupt_manifest_without_backup_starts_empty_but_reports_it() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::write(manifest_path(game), b"{no es json").unwrap();
    assert!(list_installed(game).unwrap().is_empty());
    let rec = kp_content::take_manifest_recovery(game).expect("debe avisar");
    assert!(!rec.restored_from_backup);
    assert!(rec.quarantined.exists());
}

#[test]
fn manifest_entries_with_missing_text_fields_are_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::write(
        manifest_path(game),
        serde_json::to_vec(&json!({ "version": 1, "mods": [{ "projectId": "p", "filename": "p.jar", "requiredBy": null }], "requires": {} })).unwrap(),
    )
    .unwrap();
    let listed = list_installed(game).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].title, "");
    assert!(kp_content::take_manifest_recovery(game).is_none(), "no es una corrupción: no hay cuarentena");
}

// ------------------------------------------------------------------ S7-04 / H1-02: apply_plan exige https y hash

fn modrinth_version(url: &str, sha1: &str) -> Version {
    serde_json::from_value(json!({
        "id": "v1", "project_id": "p1", "name": "1", "version_number": "1", "version_type": "release",
        "game_versions": ["1.21.1"], "loaders": ["fabric"], "date_published": "2025-01-01T00:00:00Z",
        "files": [{ "url": url, "filename": "p1.jar", "primary": true, "size": 3, "hashes": { "sha1": sha1 } }],
        "dependencies": []
    }))
    .unwrap()
}

#[tokio::test]
async fn modrinth_apply_plan_rejects_empty_hash_and_insecure_url() {
    let tmp = tempfile::tempdir().unwrap();
    for (url, sha1) in [("https://cdn.example.com/p1.jar", ""), ("http://example.com/p1.jar", "abc123")] {
        let plan = InstallPlan {
            items: vec![PlanItem { project_id: "p1".into(), title: "P1".into(), version: modrinth_version(url, sha1), required_by: None }],
            ..Default::default()
        };
        let e = apply_plan(&dl(), tmp.path(), &plan, &NullSink, &CancelToken::new()).await.err().unwrap();
        assert_eq!(e.code, ErrorCode::InvalidMetadata, "{url} / {sha1:?}");
    }
    assert!(!tmp.path().join("mods/p1.jar").exists());
    assert!(!manifest_path(tmp.path()).exists());
}

fn cf_item(url: &str, sha1: &str) -> CfPlanItem {
    CfPlanItem {
        project_id: "10".into(),
        title: "Mod".into(),
        file_id: 1,
        version_number: "1".into(),
        filename: "mod.jar".into(),
        sha1: sha1.into(),
        file_length: 3,
        download_url: url.into(),
        required_by: None,
        required: vec![],
    }
}

#[tokio::test]
async fn curseforge_apply_plan_rejects_empty_hash_and_insecure_url() {
    let tmp = tempfile::tempdir().unwrap();
    for (url, sha1) in [("https://edge.forgecdn.net/mod.jar", ""), ("http://edge.forgecdn.net/mod.jar", "abc123")] {
        let plan = CfInstallPlan { items: vec![cf_item(url, sha1)], ..Default::default() };
        let e = curseforge::apply_plan(&dl(), tmp.path(), &plan, &NullSink, &CancelToken::new()).await.err().unwrap();
        assert_eq!(e.code, ErrorCode::InvalidMetadata, "{url} / {sha1:?}");
    }
    assert!(!tmp.path().join("mods/mod.jar").exists());
}

// ------------------------------------------------------------------ H1-07: reactivación fallida no se calla

#[tokio::test]
async fn failed_reactivation_is_reported_in_the_log() {
    struct Collect(std::sync::Mutex<Vec<String>>);
    impl kp_types::EventSink for Collect {
        fn emit(&self, event: kp_types::Event) {
            if let kp_types::Event::Log { message, .. } = event {
                self.0.lock().unwrap().push(message);
            }
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    // El archivo `dep.jar.disabled` no existe: el `rename` de la reactivación falla con NotFound y debe quedar
    // registrado en el log (antes se descartaba con `let _ =`).
    let plan = InstallPlan { reactivate: vec!["dep.jar.disabled".into()], ..Default::default() };
    let sink = Collect(Default::default());
    // Sin items el plan no descarga nada, pero la reactivación se intenta antes.
    let r = apply_plan(&dl(), game, &plan, &sink, &CancelToken::new()).await;
    assert!(r.is_ok());
    let log = sink.0.lock().unwrap().clone();
    assert!(log.iter().any(|m| m.contains("dep.jar.disabled")), "se esperaba un aviso, hubo: {log:?}");
}

// ------------------------------------------------------------------ H1-12: previous.files con rutas no seguras

#[tokio::test]
async fn modpack_record_with_traversal_paths_never_deletes_outside_game_dir() {
    use kp_content::update::{read_modpack_record, update_modpack};
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods/old.jar"), b"old").unwrap();
    let victim = tmp.path().join("victima.txt");
    std::fs::write(&victim, b"no me borres").unwrap();
    std::fs::write(
        game.join("kindyr-modpack.json"),
        serde_json::to_vec(&json!({ "name": "P", "mcVersion": "1.21.1", "loader": "fabric", "files": ["../victima.txt", "mods/old.jar"] })).unwrap(),
    )
    .unwrap();
    // El registro descarta la ruta no segura al leerlo.
    assert_eq!(read_modpack_record(&game).unwrap().unwrap().files, vec!["mods/old.jar".to_string()]);

    // Pack nuevo vacío (sin archivos): borra lo que el anterior escribió, pero solo lo seguro.
    let pack = tmp.path().join("nuevo.mrpack");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&pack).unwrap());
    zip.start_file("modrinth.index.json", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(
        &serde_json::to_vec(&json!({ "formatVersion": 1, "game": "minecraft", "versionId": "2", "name": "P",
            "files": [], "dependencies": { "minecraft": "1.21.1", "fabric-loader": "0.16.9" } }))
        .unwrap(),
    )
    .unwrap();
    zip.finish().unwrap();
    let report = update_modpack(&game, &pack, None, &dl(), &NullSink, &CancelToken::new()).await.unwrap();
    assert_eq!(report.removed, vec!["mods/old.jar".to_string()]);
    assert!(victim.exists(), "el archivo fuera de la carpeta del juego no se toca");
}

// ------------------------------------------------------------------ S7-06: presencia en streaming

fn jar_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        for (name, data) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn presence_scan_hashes_and_reads_metadata_from_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path();
    std::fs::create_dir_all(game.join("mods")).unwrap();
    let jar = jar_with(&[("fabric.mod.json", br#"{"id":"foo","version":"1.2.3","depends":{"fabric-api":">=0.9"}}"#)]);
    std::fs::write(game.join("mods/foo.jar"), &jar).unwrap();
    std::fs::write(game.join("mods/roto.jar"), b"esto no es un zip").unwrap();

    let found = presence::scan(game, &[]);
    let foo = found.found.iter().find(|f| f.filename == "foo.jar").expect("foo.jar");
    assert_eq!(foo.mod_id.as_deref(), Some("foo"));
    assert_eq!(foo.version.as_deref(), Some("1.2.3"));
    let by_hash = found.find_sha1(&sha1_hex(&jar)).expect("coincide por sha1 (calculado en streaming)");
    assert_eq!(by_hash.filename, "foo.jar");
    // Un archivo que no es zip se hashea igual, sin metadatos.
    let roto = found.found.iter().find(|f| f.filename == "roto.jar").unwrap();
    assert!(roto.mod_id.is_none());
    assert!(found.find_sha1(&sha1_hex(b"esto no es un zip")).is_some());

    // La variante genérica lee de un archivo igual que de bytes.
    let from_file = presence::read_jar_meta_from(std::fs::File::open(game.join("mods/foo.jar")).unwrap()).unwrap();
    assert_eq!(Some(from_file), presence::read_jar_meta(&jar));
}

// ------------------------------------------------------------------ K-30: exportación

fn export_fixture() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    for d in ["mods", "config", "shaderpacks"] {
        std::fs::create_dir_all(game.join(d)).unwrap();
    }
    std::fs::write(game.join("mods/a.jar"), b"jar-a").unwrap();
    std::fs::write(game.join("mods/verificado.jar"), b"jar-v").unwrap();
    std::fs::write(game.join("config/ok.toml"), b"a=1").unwrap();
    std::fs::write(game.join("config/discord_token.json"), b"{\"t\":\"x\"}").unwrap();
    std::fs::write(game.join("config/Secrets.toml"), b"s=1").unwrap();
    std::fs::write(game.join("config/server.key"), b"k").unwrap();
    std::fs::write(game.join("config/mi-password.cfg"), b"p").unwrap();
    std::fs::write(game.join("config/creds-credentials.json"), b"c").unwrap();
    // Un nombre "sensible" fuera de config/ no se filtra (el criterio es solo para config/).
    std::fs::write(game.join("mods/token-helper.jar"), b"jar-t").unwrap();
    (tmp, game)
}

fn zip_names(path: &Path) -> Vec<String> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut v: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
    v.sort();
    v
}

#[test]
fn export_reports_skipped_files_and_filters_sensitive_config_names() {
    let (tmp, game) = export_fixture();
    let dest = tmp.path().join("salida.mrpack");
    let verified: HashSet<String> = ["mods/verificado.jar".to_string()].into_iter().collect();
    let report = export::write_mrpack_report(&dest, b"{}", &game, &verified).unwrap();
    let names = zip_names(&dest);
    assert!(names.contains(&"overrides/mods/a.jar".to_string()));
    assert!(names.contains(&"overrides/config/ok.toml".to_string()));
    assert!(names.contains(&"overrides/mods/token-helper.jar".to_string()));
    assert!(!names.iter().any(|n| n.contains("verificado")));
    for sensitive in ["discord_token.json", "Secrets.toml", "server.key", "mi-password.cfg", "creds-credentials.json"] {
        assert!(!names.iter().any(|n| n.ends_with(sensitive)), "{sensitive} no debe exportarse");
    }
    // Lo omitido se informa con su ruta y motivo.
    assert_eq!(report.skipped.len(), 5, "{:?}", report.skipped);
    assert!(report.skipped.iter().any(|s| s.path == "config/discord_token.json" && !s.reason.is_empty()));
    assert_eq!(report.written, 3);
    // La firma antigua sigue funcionando y devuelve lo escrito.
    let dest2 = tmp.path().join("salida2.mrpack");
    assert_eq!(export::write_mrpack(&dest2, b"{}", &game, &verified).unwrap(), 3);
}

#[test]
fn export_does_not_include_its_own_destination_and_leaves_no_temp() {
    let (_tmp, game) = export_fixture();
    // El destino está DENTRO de una carpeta exportada: antes se copiaba a sí mismo.
    let dest = game.join("config/pack.mrpack");
    std::fs::write(&dest, b"version anterior").unwrap();
    let report = export::write_mrpack_report(&dest, b"{}", &game, &HashSet::new()).unwrap();
    let names = zip_names(&dest);
    assert!(!names.iter().any(|n| n.contains("pack.mrpack")), "el pack no se incluye a sí mismo: {names:?}");
    assert!(report.written >= 1);
    assert!(!game.join("config/pack.mrpack.part").exists(), "no queda el temporal");
}

#[test]
fn export_failure_keeps_previous_pack_and_cleans_temp() {
    let (tmp, game) = export_fixture();
    // `dest` es una carpeta: el `rename` final falla. No debe quedar el temporal ni tocarse el destino.
    let dest = tmp.path().join("ocupado.mrpack");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("marca.txt"), b"m").unwrap();
    assert!(export::write_mrpack_report(&dest, b"{}", &game, &HashSet::new()).is_err());
    assert!(dest.join("marca.txt").exists());
    assert!(!tmp.path().join("ocupado.mrpack.part").exists());
}

#[test]
fn export_overwrites_previous_pack_atomically_on_success() {
    let (tmp, game) = export_fixture();
    let dest = tmp.path().join("salida.mrpack");
    std::fs::write(&dest, b"viejo").unwrap();
    export::write_mrpack_report(&dest, b"{}", &game, &HashSet::new()).unwrap();
    assert!(zip_names(&dest).contains(&"modrinth.index.json".to_string()));
}
