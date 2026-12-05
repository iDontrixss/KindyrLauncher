//! Perfil de versión de Fabric: lista de loaders disponibles y descarga del JSON de perfil.
//!
//! Las funciones públicas usan `https://meta.fabricmc.net`; las variantes `*_from` aceptan una
//! URL base para poder probarlas contra un servidor local.

use std::path::Path;

use kp_download::Downloader;
use kp_types::{ErrorCode, KpError, KpResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::is_safe_component;

const FABRIC_META: &str = "https://meta.fabricmc.net";

/// Una versión del loader de Fabric para una versión de Minecraft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FabricLoader {
    pub version: String,
    pub stable: bool,
}

/// Forma real de cada elemento de `/v2/versions/loader/<mc>`. El resto de campos se ignora.
#[derive(Deserialize)]
struct LoaderEntry {
    loader: LoaderInfo,
}

#[derive(Deserialize)]
struct LoaderInfo {
    version: String,
    stable: bool,
}

pub(crate) fn invalid(msg: impl Into<String>) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, msg)
}

pub(crate) fn check_component(value: &str, what: &str) -> KpResult<()> {
    if is_safe_component(value) {
        Ok(())
    } else {
        Err(invalid(format!("{what} no válida: {value:?}")))
    }
}

/// Devuelve las versiones del loader de Fabric para `mc_version`, en el orden de la API
/// (la primera estable es la recomendada). Usa caché JSON en `cache_dir`.
pub async fn fabric_loader_versions(
    dl: &Downloader,
    cache_dir: &Path,
    mc_version: &str,
) -> KpResult<Vec<FabricLoader>> {
    fabric_loader_versions_from(dl, cache_dir, mc_version, FABRIC_META).await
}

/// Como `fabric_loader_versions`, contra otra URL base (un espejo o un servidor de pruebas).
pub async fn fabric_loader_versions_from(
    dl: &Downloader,
    cache_dir: &Path,
    mc_version: &str,
    base: &str,
) -> KpResult<Vec<FabricLoader>> {
    check_component(mc_version, "Versión de Minecraft")?;
    let url = format!("{base}/v2/versions/loader/{mc_version}");
    let cache = cache_dir.join(format!("fabric-loader-{mc_version}.json"));
    let entries: Vec<LoaderEntry> = dl.fetch_json(&url, Some(&cache)).await?;
    if entries.is_empty() {
        return Err(invalid(format!("Fabric no tiene ningún loader para Minecraft {mc_version}")));
    }
    Ok(entries
        .into_iter()
        .map(|e| FabricLoader { version: e.loader.version, stable: e.loader.stable })
        .collect())
}

/// Descarga el perfil de Fabric y lo guarda en `<versions_dir>/<id>/<id>.json`.
/// Si `loader_version` es None usa la primera versión estable. Devuelve el `id` del perfil.
pub async fn install_fabric_profile(
    dl: &Downloader,
    versions_dir: &Path,
    cache_dir: &Path,
    mc_version: &str,
    loader_version: Option<&str>,
) -> KpResult<String> {
    install_fabric_profile_from(dl, versions_dir, cache_dir, mc_version, loader_version, FABRIC_META)
        .await
}

/// Como `install_fabric_profile`, contra otra URL base (un espejo o un servidor de pruebas).
pub async fn install_fabric_profile_from(
    dl: &Downloader,
    versions_dir: &Path,
    cache_dir: &Path,
    mc_version: &str,
    loader_version: Option<&str>,
    base: &str,
) -> KpResult<String> {
    check_component(mc_version, "Versión de Minecraft")?;
    let loader = match loader_version {
        Some(v) => {
            check_component(v, "Versión del loader")?;
            v.to_string()
        }
        None => fabric_loader_versions_from(dl, cache_dir, mc_version, base)
            .await?
            .into_iter()
            .find(|l| l.stable)
            .map(|l| l.version)
            .ok_or_else(|| {
                invalid(format!("Fabric no tiene ningún loader estable para Minecraft {mc_version}"))
            })?,
    };

    let url = format!("{base}/v2/versions/loader/{mc_version}/{loader}/profile/json");
    let profile: Value = dl.fetch_json(&url, None).await?;
    let id = validate_profile(&profile, mc_version)?;

    let dir = versions_dir.join(&id);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| KpError::from_io("No se pudo crear la carpeta de la versión", &e))?;
    let bytes = serde_json::to_vec_pretty(&profile)
        .map_err(|e| invalid(format!("No se pudo serializar el perfil: {e}")))?;
    write_atomic(&dir.join(format!("{id}.json")), &bytes).await?;
    Ok(id)
}

/// Comprueba los campos que el launcher necesita del perfil y devuelve su `id`.
fn validate_profile(profile: &Value, mc_version: &str) -> KpResult<String> {
    let id = profile
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| is_safe_component(s))
        .ok_or_else(|| invalid("El perfil de Fabric no tiene un 'id' válido"))?;
    if profile.get("inheritsFrom").and_then(Value::as_str) != Some(mc_version) {
        return Err(invalid(format!("El perfil de Fabric no hereda de Minecraft {mc_version}")));
    }
    if profile.get("mainClass").and_then(Value::as_str).is_none_or(str::is_empty) {
        return Err(invalid("El perfil de Fabric no tiene 'mainClass'"));
    }
    if profile.get("libraries").and_then(Value::as_array).is_none_or(Vec::is_empty) {
        return Err(invalid("El perfil de Fabric no tiene 'libraries'"));
    }
    Ok(id.to_string())
}

/// Escritura atómica (temporal único, `fsync` y `rename`) mediante `kp_types::atomic::atomic_write`.
pub(crate) async fn write_atomic(path: &Path, data: &[u8]) -> KpResult<()> {
    let (path, data) = (path.to_path_buf(), data.to_vec());
    tokio::task::spawn_blocking(move || kp_types::atomic::atomic_write(&path, &data))
        .await
        .map_err(|e| KpError::new(ErrorCode::Io, format!("Tarea de escritura interrumpida: {e}")))?
        .map_err(|e| KpError::from_io("No se pudo guardar el perfil", &e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    const LIST_FIXTURE: &str = include_str!("../tests/fixtures/fabric-loader-1.21.1.json");
    const PROFILE_FIXTURE: &str = include_str!("../tests/fixtures/fabric-profile-1.21.1-0.20.1.json");
    const LIST_PATH: &str = "/v2/versions/loader/1.21.1";
    const PROFILE_PATH: &str = "/v2/versions/loader/1.21.1/0.20.1/profile/json";
    const ID: &str = "fabric-loader-0.20.1-1.21.1";

    /// Servidor HTTP mínimo en 127.0.0.1:0 que sirve `routes` (ruta -> cuerpo). Otras rutas dan 404.
    fn serve(routes: Vec<(&str, String)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let routes: HashMap<String, String> =
            routes.into_iter().map(|(p, b)| (p.to_string(), b)).collect();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut sock) = stream else { break };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                }
                let text = String::from_utf8_lossy(&buf).to_string();
                let path = text.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (status, body) = match routes.get(&path) {
                    Some(b) => ("200 OK", b.clone()),
                    None => ("404 Not Found", String::new()),
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes());
            }
        });
        format!("http://{addr}")
    }

    /// URL de un puerto sin nadie escuchando: las conexiones son rechazadas.
    fn dead_base() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        drop(l);
        format!("http://{addr}")
    }

    fn dl() -> Downloader {
        Downloader::new(4).unwrap().with_retries(0)
    }

    fn profile_with(edit: impl FnOnce(&mut Value)) -> String {
        let mut v: Value = serde_json::from_str(PROFILE_FIXTURE).unwrap();
        edit(&mut v);
        serde_json::to_string(&v).unwrap()
    }

    #[tokio::test]
    async fn parses_real_loader_list_and_caches_it() {
        let base = serve(vec![(LIST_PATH, LIST_FIXTURE.to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let v = fabric_loader_versions_from(&dl(), tmp.path(), "1.21.1", &base).await.unwrap();
        assert_eq!(v.len(), 3);
        assert_eq!(v[0], FabricLoader { version: "0.20.1".into(), stable: true });
        assert_eq!(v[1], FabricLoader { version: "0.20.0".into(), stable: false });
        assert!(tmp.path().join("fabric-loader-1.21.1.json").is_file());

        // Sin conexión, la segunda llamada usa la caché.
        let again = fabric_loader_versions_from(&dl(), tmp.path(), "1.21.1", &dead_base()).await.unwrap();
        assert_eq!(again, v);
    }

    #[tokio::test]
    async fn install_writes_profile_with_real_id_and_is_idempotent() {
        let base = serve(vec![(PROFILE_PATH, PROFILE_FIXTURE.to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let versions = tmp.path().join("versions");
        let cache = tmp.path().join("cache");

        let id = install_fabric_profile_from(&dl(), &versions, &cache, "1.21.1", Some("0.20.1"), &base)
            .await
            .unwrap();
        assert_eq!(id, ID);
        let file = versions.join(ID).join(format!("{ID}.json"));
        let first = std::fs::read(&file).unwrap();
        let parsed: Value = serde_json::from_slice(&first).unwrap();
        assert_eq!(parsed["id"], ID);
        assert!(!versions.join(ID).join(format!("{ID}.json.tmp")).exists());

        let id2 = install_fabric_profile_from(&dl(), &versions, &cache, "1.21.1", Some("0.20.1"), &base)
            .await
            .unwrap();
        assert_eq!(id2, ID);
        assert_eq!(std::fs::read(&file).unwrap(), first);
    }

    #[tokio::test]
    async fn none_loader_picks_first_stable() {
        let list = r#"[{"loader":{"version":"0.21.0-beta","stable":false}},{"loader":{"version":"0.20.1","stable":true}}]"#;
        let base = serve(vec![(LIST_PATH, list.to_string()), (PROFILE_PATH, PROFILE_FIXTURE.to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let id = install_fabric_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", None, &base)
            .await
            .unwrap();
        assert_eq!(id, ID);
    }

    #[tokio::test]
    async fn none_loader_without_stable_is_invalid_metadata() {
        let list = r#"[{"loader":{"version":"0.21.0-beta","stable":false}}]"#;
        let base = serve(vec![(LIST_PATH, list.to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let err = install_fabric_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", None, &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn empty_loader_list_is_invalid_metadata() {
        let base = serve(vec![(LIST_PATH, "[]".to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let err = fabric_loader_versions_from(&dl(), tmp.path(), "1.21.1", &base).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn profile_without_main_class_is_invalid_metadata() {
        let body = profile_with(|v| {
            v.as_object_mut().unwrap().remove("mainClass");
        });
        let base = serve(vec![(PROFILE_PATH, body)]);
        let tmp = tempfile::tempdir().unwrap();
        let err = install_fabric_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", Some("0.20.1"), &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
        assert!(!tmp.path().join(ID).exists());
    }

    #[tokio::test]
    async fn profile_with_other_inherits_from_is_invalid_metadata() {
        let body = profile_with(|v| v["inheritsFrom"] = Value::from("1.21"));
        let base = serve(vec![(PROFILE_PATH, body)]);
        let tmp = tempfile::tempdir().unwrap();
        let err = install_fabric_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", Some("0.20.1"), &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn profile_with_unsafe_id_is_rejected() {
        let body = profile_with(|v| v["id"] = Value::from("../evil"));
        let base = serve(vec![(PROFILE_PATH, body)]);
        let tmp = tempfile::tempdir().unwrap();
        let err = install_fabric_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", Some("0.20.1"), &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn server_down_without_cache_is_offline() {
        let tmp = tempfile::tempdir().unwrap();
        let err = fabric_loader_versions_from(&dl(), tmp.path(), "1.21.1", &dead_base()).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Offline);
    }

    #[tokio::test]
    async fn unsafe_mc_version_is_rejected_before_any_request() {
        let tmp = tempfile::tempdir().unwrap();
        let err = fabric_loader_versions_from(&dl(), tmp.path(), "../1.21", &dead_base()).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }
}
