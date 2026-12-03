//! Cliente de la API v2 de Modrinth (prototipo Kindyr).
//! Solo consulta metadatos: búsqueda, proyectos y versiones. No descarga archivos;
//! eso lo hace `kp-download` a partir de `VersionFile::url` y sus hashes.
//! Las peticiones pasan siempre por `kp_download::Downloader::fetch_json`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kp_download::Downloader;
use kp_types::{ErrorCode, KpError, KpResult};
use serde::{Deserialize, Deserializer, Serialize};
use url::Url;

/// Raíz por defecto de la API pública de Modrinth.
pub const DEFAULT_BASE_URL: &str = "https://api.modrinth.com/v2";

/// Límite máximo de resultados por página que admite la API.
const MAX_LIMIT: u32 = 100;

#[derive(Debug, Clone)]
pub struct ModrinthClient {
    base_url: String,
    cache: Arc<Caches>,
}

/// Vida de las respuestas en memoria. Una versión por id no cambia; las listas de versiones y los proyectos
/// sí pueden cambiar (versión nueva, título), pero no importa verlos con unos minutos de retraso.
const TTL_VERSION: Duration = Duration::from_secs(30 * 60);
const TTL_LIST: Duration = Duration::from_secs(3 * 60);
const TTL_PROJECT: Duration = Duration::from_secs(10 * 60);
/// Tope de entradas por caché; al llegar se vacía (basta para una sesión).
const CACHE_CAP: usize = 1024;
/// Identificadores por petición en los endpoints de varios elementos (la URL lleva la lista en JSON).
const BATCH: usize = 40;

type Slot<T> = Mutex<HashMap<String, (Instant, T)>>;

/// Cachés en memoria de la sesión: evitan repetir las mismas consultas al planificar, instalar y comprobar
/// dependencias (la API pide un límite de uso y cada ida y vuelta cuesta cientos de milisegundos).
#[derive(Debug, Default)]
struct Caches {
    projects: Slot<Project>,
    lists: Slot<Vec<Version>>,
    versions: Slot<Version>,
}

fn cache_get<T: Clone>(slot: &Slot<T>, key: &str, ttl: Duration) -> Option<T> {
    let map = slot.lock().unwrap_or_else(|e| e.into_inner());
    map.get(key).filter(|(at, _)| at.elapsed() < ttl).map(|(_, v)| v.clone())
}

fn cache_put<T>(slot: &Slot<T>, key: String, value: T) {
    let mut map = slot.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= CACHE_CAP {
        map.clear();
    }
    map.insert(key, (Instant::now(), value));
}

/// Filtros de búsqueda. Cada campo presente añade un grupo de facets (AND entre grupos).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFilter {
    /// mod, modpack, resourcepack, shader, datapack
    pub project_type: Option<String>,
    /// Versión de Minecraft, p. ej. "1.21.1".
    pub game_version: Option<String>,
    /// Loader, p. ej. "fabric". Se compara en minúsculas.
    pub loader: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchPage {
    pub hits: Vec<ProjectHit>,
    pub total_hits: u64,
    pub offset: u64,
    pub limit: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub project_type: String,
    pub downloads: u64,
    #[serde(default, deserialize_with = "empty_as_none")]
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub project_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub version_number: String,
    /// release | beta | alpha
    pub version_type: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    pub date_published: String,
    #[serde(default)]
    pub files: Vec<VersionFile>,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
}

/// La API envía los hashes anidados en `hashes`; aquí se exponen planos.
/// Se acepta también el formato plano (`sha1`/`sha512` en la raíz del archivo).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "VersionFileWire")]
pub struct VersionFile {
    pub url: String,
    pub filename: String,
    pub primary: bool,
    pub size: u64,
    pub sha1: String,
    pub sha512: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dependency {
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    /// required | optional | incompatible | embedded
    pub dependency_type: String,
}

#[derive(Deserialize)]
struct VersionFileWire {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    hashes: Option<HashesWire>,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    sha512: Option<String>,
}

#[derive(Deserialize)]
struct HashesWire {
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    sha512: Option<String>,
}

impl From<VersionFileWire> for VersionFile {
    fn from(w: VersionFileWire) -> Self {
        let (h_sha1, h_sha512) = match w.hashes {
            Some(h) => (h.sha1, h.sha512),
            None => (None, None),
        };
        VersionFile {
            url: w.url,
            filename: w.filename,
            primary: w.primary,
            size: w.size,
            sha1: h_sha1.or(w.sha1).unwrap_or_default(),
            sha512: h_sha512.or(w.sha512).unwrap_or_default(),
        }
    }
}

impl Version {
    /// Archivo principal: el marcado `primary` o, si ninguno lo está, el primero.
    pub fn primary_file(&self) -> Option<&VersionFile> {
        self.files.iter().find(|f| f.primary).or_else(|| self.files.first())
    }
}

impl Default for ModrinthClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ModrinthClient {
    pub fn new() -> Self {
        Self::with_base_url(DEFAULT_BASE_URL)
    }

    /// Cliente contra otra raíz (tests con servidor local, espejos). Sin barra final.
    pub fn with_base_url(base: impl Into<String>) -> Self {
        Self { base_url: base.into().trim_end_matches('/').to_string(), cache: Arc::new(Caches::default()) }
    }

    /// Vacía las cachés en memoria (los tests y "buscar actualizaciones" pueden querer datos recién pedidos).
    pub fn clear_cache(&self) {
        self.cache.projects.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.cache.lists.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.cache.versions.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Búsqueda paginada. `limit` se acota a 1..=100.
    pub async fn search(
        &self,
        dl: &Downloader,
        query: &str,
        filter: &SearchFilter,
        limit: u32,
        offset: u32,
    ) -> KpResult<SearchPage> {
        let mut params: Vec<(&str, String)> = Vec::new();
        if !query.trim().is_empty() {
            params.push(("query", query.trim().to_string()));
        }
        params.push(("limit", limit.clamp(1, MAX_LIMIT).to_string()));
        params.push(("offset", offset.to_string()));
        let facets = build_facets(filter);
        if !facets.is_empty() {
            let json = serde_json::to_string(&facets).map_err(|e| invalid_meta("facets no serializables", e))?;
            params.push(("facets", json));
        }
        let url = self.url("/search", &params)?;
        dl.fetch_json::<SearchPage>(&url, None).await
    }

    /// Ficha de un proyecto por id o slug.
    pub async fn project(&self, dl: &Downloader, id_or_slug: &str) -> KpResult<Project> {
        let seg = validate_segment(id_or_slug, "proyecto")?;
        if let Some(p) = cache_get(&self.cache.projects, seg, TTL_PROJECT) {
            return Ok(p);
        }
        let url = self.url(&format!("/project/{seg}"), &[])?;
        let project = dl
            .fetch_json::<Project>(&url, None)
            .await
            .map_err(|e| map_not_found(e, "proyecto no encontrado"))?;
        self.remember_project(seg, &project);
        Ok(project)
    }

    fn remember_project(&self, asked: &str, project: &Project) {
        cache_put(&self.cache.projects, asked.to_string(), project.clone());
        cache_put(&self.cache.projects, project.id.clone(), project.clone());
        cache_put(&self.cache.projects, project.slug.clone(), project.clone());
    }

    /// Varios proyectos en una sola petición (`/projects?ids=`). Devuelve los encontrados; los ids que la API no
    /// conoce faltan en el resultado. Las fichas quedan en caché para `project`.
    pub async fn projects_by_ids(&self, dl: &Downloader, ids: &[String]) -> KpResult<Vec<Project>> {
        let mut out: Vec<Project> = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        for id in ids {
            let seg = validate_segment(id, "proyecto")?;
            match cache_get(&self.cache.projects, seg, TTL_PROJECT) {
                Some(p) => out.push(p),
                None => missing.push(seg.to_string()),
            }
        }
        for chunk in missing.chunks(BATCH) {
            let url = self.url("/projects", &[("ids", json_array(chunk)?)])?;
            let found = dl.fetch_json::<Vec<Project>>(&url, None).await?;
            for p in found {
                self.remember_project(&p.id.clone(), &p);
                out.push(p);
            }
        }
        Ok(out)
    }

    /// Versiones compatibles, de la más nueva a la más antigua (orden de la API).
    pub async fn versions(
        &self,
        dl: &Downloader,
        id_or_slug: &str,
        game_version: Option<&str>,
        loader: Option<&str>,
    ) -> KpResult<Vec<Version>> {
        let seg = validate_segment(id_or_slug, "proyecto")?;
        let mut params: Vec<(&str, String)> = Vec::new();
        if let Some(gv) = game_version.map(str::trim).filter(|s| !s.is_empty()) {
            params.push(("game_versions", json_array(&[gv.to_string()])?));
        }
        if let Some(l) = loader.map(str::trim).filter(|s| !s.is_empty()) {
            params.push(("loaders", json_array(&[l.to_lowercase()])?));
        }
        let url = self.url(&format!("/project/{seg}/version"), &params)?;
        if let Some(list) = cache_get(&self.cache.lists, &url, TTL_LIST) {
            return Ok(list);
        }
        let list = dl
            .fetch_json::<Vec<Version>>(&url, None)
            .await
            .map_err(|e| map_not_found(e, "proyecto no encontrado"))?;
        for v in &list {
            cache_put(&self.cache.versions, v.id.clone(), v.clone());
        }
        cache_put(&self.cache.lists, url, list.clone());
        Ok(list)
    }

    /// Una versión concreta por su id.
    pub async fn version(&self, dl: &Downloader, version_id: &str) -> KpResult<Version> {
        let seg = validate_segment(version_id, "versión")?;
        if let Some(v) = cache_get(&self.cache.versions, seg, TTL_VERSION) {
            return Ok(v);
        }
        let url = self.url(&format!("/version/{seg}"), &[])?;
        let version = dl
            .fetch_json::<Version>(&url, None)
            .await
            .map_err(|e| map_not_found(e, "versión no encontrada"))?;
        cache_put(&self.cache.versions, seg.to_string(), version.clone());
        Ok(version)
    }

    /// Varias versiones en una sola petición (`/versions?ids=`). Devuelve las encontradas; las que la API no
    /// conoce faltan. Quedan en caché para `version`.
    pub async fn versions_by_ids(&self, dl: &Downloader, ids: &[String]) -> KpResult<Vec<Version>> {
        let mut out: Vec<Version> = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        for id in ids {
            let seg = validate_segment(id, "versión")?;
            match cache_get(&self.cache.versions, seg, TTL_VERSION) {
                Some(v) => out.push(v),
                None => missing.push(seg.to_string()),
            }
        }
        for chunk in missing.chunks(BATCH) {
            let url = self.url("/versions", &[("ids", json_array(chunk)?)])?;
            let found = dl.fetch_json::<Vec<Version>>(&url, None).await?;
            for v in found {
                cache_put(&self.cache.versions, v.id.clone(), v.clone());
                out.push(v);
            }
        }
        Ok(out)
    }

    /// Construye una URL absoluta sobre la raíz del cliente, con los parámetros codificados.
    fn url(&self, path: &str, params: &[(&str, String)]) -> KpResult<String> {
        let mut url = Url::parse(&format!("{}{}", self.base_url, path))
            .map_err(|e| invalid_meta("URL base de Modrinth inválida", e))?;
        if !params.is_empty() {
            let mut q = url.query_pairs_mut();
            for (k, v) in params {
                q.append_pair(k, v);
            }
        }
        Ok(url.to_string())
    }
}

/// Facets en el formato de la API: lista de grupos; dentro de un grupo es OR.
fn build_facets(f: &SearchFilter) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    if let Some(t) = non_empty(&f.project_type) {
        out.push(vec![format!("project_type:{t}")]);
    }
    if let Some(v) = non_empty(&f.game_version) {
        out.push(vec![format!("versions:{v}")]);
    }
    if let Some(l) = non_empty(&f.loader) {
        out.push(vec![format!("categories:{}", l.to_lowercase())]);
    }
    out
}

fn non_empty(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn json_array(items: &[String]) -> KpResult<String> {
    serde_json::to_string(items).map_err(|e| invalid_meta("parámetro no serializable", e))
}

/// Acepta solo [A-Za-z0-9_-] para que nunca alteren la ruta de la URL.
fn validate_segment<'a>(value: &'a str, what: &str) -> KpResult<&'a str> {
    let ok = !value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if ok {
        Ok(value)
    } else {
        Err(KpError::new(ErrorCode::InvalidMetadata, format!("identificador de {what} inválido")))
    }
}

fn invalid_meta(what: &str, e: impl std::fmt::Display) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, what).with_detail(e.to_string())
}

/// `Downloader` reporta un 404 como `Network` no reintentable con detalle "... -> HTTP 404".
/// Aquí se traduce a `InvalidMetadata` con el mensaje de recurso no encontrado.
fn map_not_found(e: KpError, message: &str) -> KpError {
    let is_404 = e.code == ErrorCode::Network
        && !e.retryable
        && e.detail.as_deref().is_some_and(|d| d.ends_with("HTTP 404"));
    if is_404 {
        let detail = e.detail.clone().unwrap_or_default();
        KpError::new(ErrorCode::InvalidMetadata, message).with_detail(detail)
    } else {
        e
    }
}

fn empty_as_none<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.filter(|s| !s.is_empty()))
}
