//! Perfil de versión de Quilt: lista de loaders disponibles y descarga del JSON de perfil.
//!
//! Las funciones públicas usan `https://meta.quiltmc.org`; las variantes `*_from` aceptan una
//! URL base para poder probarlas contra un servidor local.
//!
//! Diferencias con Fabric (comprobadas con respuestas reales de 1.21.1):
//! - La lista no trae campo `stable`. Quilt marca las preversiones en el propio texto de la
//!   versión (`0.20.0-beta.9`), así que una versión es estable si no lleva sufijo con `-`.
//! - El `id` del perfil es `quilt-loader-<loader>-<mc>` (p. ej. `quilt-loader-0.24.0-1.21.1`).
//! - Las librerías del perfil solo traen `name` y `url`, sin hash (`md5`/`sha1`/`sha512`).

use std::path::Path;

use kp_download::Downloader;
use kp_types::{KpError, KpResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fabric::{check_component, invalid, write_atomic};
use crate::is_safe_component;

const QUILT_META: &str = "https://meta.quiltmc.org";

/// Una versión del loader de Quilt para una versión de Minecraft.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QuiltLoader {
    pub version: String,
    pub stable: bool,
}

/// Forma real de cada elemento de `/v3/versions/loader/<mc>`. El resto de campos se ignora.
#[derive(Deserialize)]
struct LoaderEntry {
    loader: LoaderInfo,
}

#[derive(Deserialize)]
struct LoaderInfo {
    version: String,
}

/// Estable = sin sufijo de preversión (`-beta.N`, `-alpha.N`...). Ver la nota del módulo.
fn is_stable(version: &str) -> bool {
    !version.contains('-')
}

/// Devuelve las versiones del loader de Quilt para `mc_version`, en el orden de la API.
/// Usa caché JSON en `cache_dir`.
pub async fn quilt_loader_versions(
    dl: &Downloader,
    cache_dir: &Path,
    mc_version: &str,
) -> KpResult<Vec<QuiltLoader>> {
    quilt_loader_versions_from(dl, cache_dir, mc_version, QUILT_META).await
}

/// Como `quilt_loader_versions`, contra otra URL base (un espejo o un servidor de pruebas).
pub async fn quilt_loader_versions_from(
    dl: &Downloader,
    cache_dir: &Path,
    mc_version: &str,
    base: &str,
) -> KpResult<Vec<QuiltLoader>> {
    check_component(mc_version, "Versión de Minecraft")?;
    let url = format!("{base}/v3/versions/loader/{mc_version}");
    let cache = cache_dir.join(format!("quilt-loader-{mc_version}.json"));
    let entries: Vec<LoaderEntry> = dl.fetch_json(&url, Some(&cache)).await?;
    if entries.is_empty() {
        return Err(invalid(format!("Quilt no tiene ningún loader para Minecraft {mc_version}")));
    }
    Ok(entries
        .into_iter()
        .map(|e| {
            let stable = is_stable(&e.loader.version);
            QuiltLoader { version: e.loader.version, stable }
        })
        .collect())
}

/// Descarga el perfil de Quilt y lo guarda en `<versions_dir>/<id>/<id>.json`.
/// Si `loader_version` es None usa la primera versión estable de la lista. Devuelve el `id`.
pub async fn install_quilt_profile(
    dl: &Downloader,
    versions_dir: &Path,
    cache_dir: &Path,
    mc_version: &str,
    loader_version: Option<&str>,
) -> KpResult<String> {
    install_quilt_profile_from(dl, versions_dir, cache_dir, mc_version, loader_version, QUILT_META)
        .await
}

/// Como `install_quilt_profile`, contra otra URL base (un espejo o un servidor de pruebas).
pub async fn install_quilt_profile_from(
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
        None => quilt_loader_versions_from(dl, cache_dir, mc_version, base)
            .await?
            .into_iter()
            .find(|l| l.stable)
            .map(|l| l.version)
            .ok_or_else(|| {
                invalid(format!("Quilt no tiene ningún loader estable para Minecraft {mc_version}"))
            })?,
    };

    let url = format!("{base}/v3/versions/loader/{mc_version}/{loader}/profile/json");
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
        .ok_or_else(|| invalid("El perfil de Quilt no tiene un 'id' válido"))?;
    if profile.get("inheritsFrom").and_then(Value::as_str) != Some(mc_version) {
        return Err(invalid(format!("El perfil de Quilt no hereda de Minecraft {mc_version}")));
    }
    if profile.get("mainClass").and_then(Value::as_str).is_none_or(str::is_empty) {
        return Err(invalid("El perfil de Quilt no tiene 'mainClass'"));
    }
    if profile.get("libraries").and_then(Value::as_array).is_none_or(Vec::is_empty) {
        return Err(invalid("El perfil de Quilt no tiene 'libraries'"));
    }
    Ok(id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{dead_base, dl, serve};
    use kp_types::ErrorCode;

    const LIST_FIXTURE: &str = include_str!("../tests/fixtures/quilt-loader-1.21.1.json");
    const PROFILE_FIXTURE: &str = include_str!("../tests/fixtures/quilt-profile-1.21.1-0.24.0.json");
    const LIST_PATH: &str = "/v3/versions/loader/1.21.1";
    const PROFILE_PATH: &str = "/v3/versions/loader/1.21.1/0.24.0/profile/json";
    const ID: &str = "quilt-loader-0.24.0-1.21.1";

    fn profile_with(edit: impl FnOnce(&mut Value)) -> String {
        let mut v: Value = serde_json::from_str(PROFILE_FIXTURE).unwrap();
        edit(&mut v);
        serde_json::to_string(&v).unwrap()
    }

    #[tokio::test]
    async fn parses_real_loader_list_and_caches_it() {
        let base = serve(vec![(LIST_PATH, LIST_FIXTURE.to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let v = quilt_loader_versions_from(&dl(), tmp.path(), "1.21.1", &base).await.unwrap();
        assert_eq!(v.len(), 5);
        assert_eq!(v[0], QuiltLoader { version: "0.20.0-beta.9".into(), stable: false });
        assert_eq!(v[1], QuiltLoader { version: "0.24.0".into(), stable: true });
        assert_eq!(v[3], QuiltLoader { version: "0.20.2-beta.1".into(), stable: false });
        assert!(tmp.path().join("quilt-loader-1.21.1.json").is_file());

        // Sin conexión, la segunda llamada usa la caché.
        let again = quilt_loader_versions_from(&dl(), tmp.path(), "1.21.1", &dead_base()).await.unwrap();
        assert_eq!(again, v);
    }

    #[tokio::test]
    async fn install_writes_profile_with_real_id_and_is_idempotent() {
        let base = serve(vec![(PROFILE_PATH, PROFILE_FIXTURE.to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let versions = tmp.path().join("versions");
        let cache = tmp.path().join("cache");

        let id = install_quilt_profile_from(&dl(), &versions, &cache, "1.21.1", Some("0.24.0"), &base)
            .await
            .unwrap();
        assert_eq!(id, ID);
        let file = versions.join(ID).join(format!("{ID}.json"));
        let first = std::fs::read(&file).unwrap();
        let parsed: Value = serde_json::from_slice(&first).unwrap();
        assert_eq!(parsed["id"], ID);
        assert!(!versions.join(ID).join(format!("{ID}.json.tmp")).exists());

        let id2 = install_quilt_profile_from(&dl(), &versions, &cache, "1.21.1", Some("0.24.0"), &base)
            .await
            .unwrap();
        assert_eq!(id2, ID);
        assert_eq!(std::fs::read(&file).unwrap(), first);
    }

    #[tokio::test]
    async fn none_loader_picks_first_stable() {
        // La primera entrada es una preversión: debe saltarse y elegir 0.24.0.
        let list = r#"[{"loader":{"version":"0.21.0-beta.2"}},{"loader":{"version":"0.24.0"}},{"loader":{"version":"0.23.1"}}]"#;
        let base = serve(vec![(LIST_PATH, list.to_string()), (PROFILE_PATH, PROFILE_FIXTURE.to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let id = install_quilt_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", None, &base)
            .await
            .unwrap();
        assert_eq!(id, ID);
    }

    #[tokio::test]
    async fn none_loader_without_stable_is_invalid_metadata() {
        let list = r#"[{"loader":{"version":"0.21.0-beta.2"}}]"#;
        let base = serve(vec![(LIST_PATH, list.to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let err = install_quilt_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", None, &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn empty_loader_list_is_invalid_metadata() {
        let base = serve(vec![(LIST_PATH, "[]".to_string())]);
        let tmp = tempfile::tempdir().unwrap();
        let err = quilt_loader_versions_from(&dl(), tmp.path(), "1.21.1", &base).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn profile_without_main_class_is_invalid_metadata() {
        let body = profile_with(|v| {
            v.as_object_mut().unwrap().remove("mainClass");
        });
        let base = serve(vec![(PROFILE_PATH, body)]);
        let tmp = tempfile::tempdir().unwrap();
        let err = install_quilt_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", Some("0.24.0"), &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
        assert!(!tmp.path().join(ID).exists());
    }

    #[tokio::test]
    async fn profile_with_empty_libraries_is_invalid_metadata() {
        let body = profile_with(|v| v["libraries"] = Value::Array(Vec::new()));
        let base = serve(vec![(PROFILE_PATH, body)]);
        let tmp = tempfile::tempdir().unwrap();
        let err = install_quilt_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", Some("0.24.0"), &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn profile_with_other_inherits_from_is_invalid_metadata() {
        let body = profile_with(|v| v["inheritsFrom"] = Value::from("1.21"));
        let base = serve(vec![(PROFILE_PATH, body)]);
        let tmp = tempfile::tempdir().unwrap();
        let err = install_quilt_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", Some("0.24.0"), &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn profile_with_unsafe_id_is_rejected() {
        let body = profile_with(|v| v["id"] = Value::from("../evil"));
        let base = serve(vec![(PROFILE_PATH, body)]);
        let tmp = tempfile::tempdir().unwrap();
        let err = install_quilt_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", Some("0.24.0"), &base)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn unsafe_loader_version_is_rejected_before_any_request() {
        let tmp = tempfile::tempdir().unwrap();
        let err = install_quilt_profile_from(&dl(), tmp.path(), tmp.path(), "1.21.1", Some("../x"), &dead_base())
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidMetadata);
    }

    #[tokio::test]
    async fn server_down_without_cache_is_offline() {
        let tmp = tempfile::tempdir().unwrap();
        let err = quilt_loader_versions_from(&dl(), tmp.path(), "1.21.1", &dead_base()).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Offline);
    }
}
