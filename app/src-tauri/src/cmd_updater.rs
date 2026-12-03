// Actualizador del prototipo: namespace `updater` de adapter/updater.js. Prefijo k_ como el resto de comandos.
//
// Equivalencias con Kindyr (Electron: main/ipc/updates.js y main/updater.js):
// - Historial de versiones: <datos>/update-history.json. Se registra la versión en ejecución al arrancar si cambió.
// - Lista de releases: misma consulta a la API de GitHub y misma regla semver.
// - Reversión a una versión anterior: retirada de la interfaz y del comando IPC.
//
// Todo lo que lee el historial o consulta la red existe solo con la feature `updater`. Sin ella, las respuestas
// tienen la misma forma y dicen que el build no incluye actualizador.

use std::path::Path;

use serde_json::Value;
use tauri::AppHandle;

use kp_core::kp_types::KpError;

#[cfg(feature = "updater")]
mod imp {
    use std::cmp::Ordering;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use kp_core::kp_types::KpResult;
    use kp_download::Downloader;
    use serde::{Deserialize, Serialize};
    use serde_json::{json, Value};

    /// Mismo repositorio de releases que usa el updater de Kindyr.
    const UPDATE_REPO: &str = "iDontrixss/KindyrLauncher";
    const HISTORY_FILE: &str = "update-history.json";
    const HISTORY_MAX: usize = 50;
    const LIST_MAX: usize = 8;

    /// Versión semver: x.y.z con prerelease opcional. El build metadata se ignora.
    struct Ver {
        core: [u64; 3],
        pre: Vec<String>,
    }

    fn strip_v(s: &str) -> &str {
        s.strip_prefix('v').or_else(|| s.strip_prefix('V')).unwrap_or(s)
    }

    fn version_of(tag: &str) -> String {
        strip_v(tag).to_string()
    }

    fn parse(raw: &str) -> Option<Ver> {
        let s = strip_v(raw.trim()).split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let parts: Vec<&str> = core.split('.').collect();
        if parts.len() != 3 {
            return None;
        }
        let mut nums = [0u64; 3];
        for (slot, part) in nums.iter_mut().zip(parts) {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *slot = part.parse().ok()?;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(p) => {
                let ids: Vec<String> = p.split('.').map(str::to_string).collect();
                if ids.iter().any(|i| i.is_empty()) {
                    return None;
                }
                ids
            }
        };
        Some(Ver { core: nums, pre })
    }

    fn cmp_ver(a: &Ver, b: &Ver) -> Ordering {
        a.core.cmp(&b.core).then_with(|| match (a.pre.is_empty(), b.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => cmp_pre(&a.pre, &b.pre),
        })
    }

    fn cmp_pre(a: &[String], b: &[String]) -> Ordering {
        for (x, y) in a.iter().zip(b) {
            let o = match (x.parse::<u64>(), y.parse::<u64>()) {
                (Ok(p), Ok(q)) => p.cmp(&q),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                (Err(_), Err(_)) => x.cmp(y),
            };
            if o != Ordering::Equal {
                return o;
            }
        }
        a.len().cmp(&b.len())
    }

    // ---------- Historial de versiones ----------

    #[derive(Serialize, Deserialize, Default)]
    struct History {
        #[serde(default)]
        current: String,
        #[serde(default)]
        versions: Vec<Entry>,
    }

    #[derive(Serialize, Deserialize, Clone)]
    struct Entry {
        version: String,
        /// Segundos desde la época Unix en que se registró esta versión al arrancar.
        since: u64,
    }

    fn history_path(root: &Path) -> PathBuf {
        root.join(HISTORY_FILE)
    }

    fn load(root: &Path) -> History {
        fs::read_to_string(history_path(root))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Registra la versión en ejecución si cambió desde el último arranque. Un fallo aquí no es crítico: se ignora.
    pub(super) fn registrar(root: &Path, version: &str) {
        let mut history = load(root);
        if history.current == version {
            return;
        }
        let since = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        history.versions.push(Entry { version: version.to_string(), since });
        if history.versions.len() > HISTORY_MAX {
            let extra = history.versions.len() - HISTORY_MAX;
            history.versions.drain(..extra);
        }
        history.current = version.to_string();
        let Ok(text) = serde_json::to_string_pretty(&history) else {
            return;
        };
        if fs::create_dir_all(root).is_err() {
            return;
        }
        // Escritura por archivo temporal para no dejar un JSON a medias si se corta la app.
        let tmp = root.join(format!("{HISTORY_FILE}.tmp"));
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::rename(&tmp, history_path(root));
        }
    }

    // ---------- Releases de GitHub ----------

    #[derive(Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
    }

    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        name: Option<String>,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
        published_at: Option<String>,
        html_url: Option<String>,
        #[serde(default)]
        assets: Vec<Asset>,
    }

    /// Releases publicadas (no borradores) con versión semver válida, de la más nueva a la más antigua.
    async fn published() -> KpResult<Vec<(Ver, Release)>> {
        let url = format!("https://api.github.com/repos/{UPDATE_REPO}/releases?per_page=20");
        let releases: Vec<Release> = Downloader::new(1)?.fetch_json(&url, None).await?;
        let mut items: Vec<(Ver, Release)> = releases
            .into_iter()
            .filter(|r| !r.draft)
            .filter_map(|r| parse(&r.tag_name).map(|v| (v, r)))
            .collect();
        items.sort_by(|a, b| cmp_ver(&b.0, &a.0));
        Ok(items)
    }

    /// Lista de versiones a las que se podría volver (iguales o anteriores a la actual), como `getPreviousVersions`.
    pub(super) async fn previous_versions(current: &str) -> Value {
        match published().await {
            Err(e) => json!({ "ok": false, "error": e.message }),
            Ok(items) => {
                let cur = parse(current);
                let versions: Vec<Value> = items
                    .into_iter()
                    .filter(|(v, _)| cur.as_ref().is_none_or(|c| cmp_ver(v, c) != Ordering::Greater))
                    .take(LIST_MAX)
                    .map(|(_, r)| {
                        json!({
                            "tag": r.tag_name,
                            "version": version_of(&r.tag_name),
                            "name": r.name.filter(|n| !n.is_empty()).unwrap_or_else(|| r.tag_name.clone()),
                            "prerelease": r.prerelease,
                            "published_at": r.published_at,
                            "url": r.html_url,
                            "assets": r.assets.iter().map(|a| json!({ "name": a.name, "url": a.browser_download_url })).collect::<Vec<Value>>(),
                        })
                    })
                    .collect();
                json!({ "ok": true, "current": current, "versions": versions })
            }
        }
    }

}

/// Llamado al arrancar desde main.rs: registra la versión en ejecución en update-history.json si cambió.
pub(crate) fn registrar_version(root: &Path, version: String) {
    #[cfg(feature = "updater")]
    imp::registrar(root, &version);
    #[cfg(not(feature = "updater"))]
    let _ = (root, version);
}

/// Historial de versiones a las que se puede volver (`getPreviousVersions`).
#[tauri::command]
pub(crate) async fn k_updater_previous_versions(app: AppHandle) -> Result<Value, KpError> {
    #[cfg(feature = "updater")]
    {
        let current = app.package_info().version.to_string();
        return Ok(imp::previous_versions(&current).await);
    }
    #[cfg(not(feature = "updater"))]
    {
        let _ = app;
        Ok(serde_json::json!({ "ok": false, "error": "Este build no incluye actualizador." }))
    }
}
