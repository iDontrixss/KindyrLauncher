//! Cliente de la API de CurseForge (Minecraft, gameId 432) para el prototipo de Kindyr.
//!
//! Portado de `main/providers/curseforge.js` y `main/install/curseforge.js` del launcher actual.
//! La clave de API viaja solo en la cabecera `x-api-key`; nunca en la URL, en `Debug` ni en errores.
//! El cliente recibe la clave como parámetro: no la lee del entorno, de disco ni la incrusta.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use kp_types::{ErrorCode, KpError, KpResult};
use reqwest::header::{ACCEPT, RETRY_AFTER};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const DEFAULT_BASE_URL: &str = "https://api.curseforge.com/v1";
/// Identificador de Minecraft en CurseForge.
pub const MINECRAFT_GAME_ID: u32 = 432;
/// `classId` de la clase "Mods" de Minecraft en CurseForge (las dependencias de otra clase no son mods).
pub const MOD_CLASS_ID: u32 = 6;
/// `relationType` de CurseForge (FileRelationType): 3 = obligatoria, 5 = incompatible.
pub const REQUIRED_DEPENDENCY: u32 = 3;
pub const INCOMPATIBLE_DEPENDENCY: u32 = 5;
/// Límites heredados de la referencia JS (`limit` 1..50, `offset` 0..10000).
const MAX_PAGE_SIZE: u32 = 50;
const MAX_INDEX: u32 = 10_000;
/// Igual que la referencia: como máximo 8 categorías por búsqueda fusionada.
const MAX_CATEGORIES: usize = 8;
/// Archivos por página al listar un mod (máximo de la API). Antes eran 20 y el "más nuevo" salía solo
/// de los primeros 20 (H1-10).
const FILES_PAGE_SIZE: u32 = 50;
/// Reintentos ante 429 (cuota) y tope de la espera que pide `Retry-After`.
const MAX_RATE_RETRIES: u32 = 2;
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);

/// Espera que indica `Retry-After` en segundos, con tope de 30 s. Sin cabecera usable (p. ej. una fecha
/// HTTP): 1 s.
fn retry_after_delay(value: Option<&str>) -> Duration {
    value
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(Duration::from_secs(1))
        .min(MAX_RETRY_AFTER)
}

/// Redirecciones solo dentro del mismo origen (esquema, host y puerto), como máximo 5 saltos. Así la
/// cabecera `x-api-key` nunca llega a otro host. Si la redirección sale del origen, se devuelve la
/// respuesta 3xx tal cual (y el llamador la trata como error HTTP).
fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > 5 {
            return attempt.error("demasiadas redirecciones");
        }
        let same_origin = attempt
            .previous()
            .last()
            .is_some_and(|prev| prev.origin() == attempt.url().origin());
        if same_origin {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

/// Cliente HTTP de CurseForge con el User-Agent indicado (`kp_download::user_agent_for`).
fn http_client(user_agent: &str) -> KpResult<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(user_agent)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .redirect(redirect_policy())
        .build()
        .map_err(|e| KpError::new(ErrorCode::Unknown, "No se pudo crear el cliente HTTP").with_detail(e.without_url().to_string()))
}

/// Filtros de búsqueda. `class` acepta: mod, modpack, resourcepack, shader, datapack, plugin.
/// `loader` acepta: forge, fabric, quilt, neoforge. `sort` acepta: relevance (por defecto),
/// downloads, follows, updated, newest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CfFilter {
    pub class: Option<String>,
    pub category_id: Option<u32>,
    pub game_version: Option<String>,
    pub loader: Option<String>,
    pub sort: Option<String>,
}

/// Resultado de búsqueda con el total que informa la API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CfSearchPage {
    pub mods: Vec<CfMod>,
    pub total_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CfMod {
    pub id: u64,
    pub slug: String,
    pub name: String,
    pub summary: String,
    /// Primer autor, o "CurseForge" si no viene.
    pub author: String,
    pub download_count: u64,
    pub logo_url: Option<String>,
    pub categories: Vec<String>,
    /// Clase de CurseForge (ver `class_type`).
    pub class_id: Option<u32>,
    pub date_created: String,
    pub date_modified: String,
    /// `false` si el autor desactivó la distribución por API (solo web).
    pub allow_mod_distribution: bool,
    /// Página web del proyecto; vacío si la API no la da.
    pub website_url: String,
}

impl CfMod {
    /// URL de la página: la de la API o, si no viene, la del slug (como en Kindyr).
    pub fn page_url(&self) -> String {
        if self.website_url.is_empty() {
            format!("https://www.curseforge.com/minecraft/mc-mods/{}", self.slug)
        } else {
            self.website_url.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfAuthor {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfScreenshot {
    pub url: String,
    pub thumbnail_url: String,
    pub title: String,
}

/// Detalle de un proyecto: la ficha de búsqueda más autores, capturas, versiones y descripción HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfModDetail {
    pub info: CfMod,
    pub authors: Vec<CfAuthor>,
    pub screenshots: Vec<CfScreenshot>,
    /// Hasta 8 versiones de Minecraft (`latestFilesIndexes`), sin duplicados.
    pub latest_game_versions: Vec<String>,
    pub body_html: String,
}

/// Categoría oficial de Minecraft (sin las de clase, como en Kindyr).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CfCategory {
    pub id: u32,
    pub name: String,
    pub slug: String,
    pub class_id: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfFile {
    pub id: u64,
    pub mod_id: u64,
    pub file_name: String,
    pub display_name: String,
    pub file_length: u64,
    pub download_count: u64,
    /// Ausente cuando el autor desactiva la distribución por API (solo web).
    pub download_url: Option<String>,
    pub sha1: Option<String>,
    pub game_versions: Vec<String>,
    /// `datePublished` o, si falta, `fileDate` (ISO 8601). Vacío si ninguno viene.
    pub date_published: String,
    pub dependencies: Vec<CfDependency>,
    /// `releaseType` de CurseForge: 1 = release, 2 = beta, 3 = alpha. Sin dato se toma como release.
    pub release_type: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfDependency {
    pub mod_id: u64,
    /// `relationType` tal cual (ver `REQUIRED_DEPENDENCY` e `INCOMPATIBLE_DEPENDENCY`).
    pub relation_type: u32,
    /// `true` si `relationType` es 3 (RequiredDependency).
    pub required: bool,
}

impl CfFile {
    /// Devuelve la URL de descarga, o `InvalidMetadata` si el autor no permite
    /// la descarga por API. Reintentar no lo arregla, por eso no es reintentable.
    pub fn downloadable_url(&self) -> KpResult<&str> {
        match self.download_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(url) => Ok(url),
            None => {
                let name = if self.display_name.is_empty() { &self.file_name } else { &self.display_name };
                Err(KpError::new(
                    ErrorCode::InvalidMetadata,
                    format!("El autor no permite descargar \"{name}\" desde el launcher (solo se ve en la web)."),
                ))
            }
        }
    }

    /// `true` si el archivo no trae URL de descarga (distribución desactivada por el autor).
    pub fn is_web_only(&self) -> bool {
        self.downloadable_url().is_err()
    }
}

/// Elige el archivo a instalar como en Kindyr: el más nuevo ENTRE los descargables.
/// Si no hay ninguno descargable, error específico y no reintentable (solo web).
pub fn pick_primary_file(files: &[CfFile]) -> KpResult<&CfFile> {
    if files.is_empty() {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "CurseForge: sin archivos compatibles."));
    }
    let mut best: Option<&CfFile> = None;
    for f in files.iter().filter(|f| f.downloadable_url().is_ok()) {
        match best {
            None => best = Some(f),
            Some(b) if f.date_published > b.date_published => best = Some(f),
            Some(_) => {}
        }
    }
    best.ok_or_else(|| {
        KpError::new(
            ErrorCode::InvalidMetadata,
            "CurseForge: el proyecto no permite descargas desde el launcher (solo se ve en la web).",
        )
    })
}

/// Vida de las respuestas en memoria: un archivo por id no cambia; la ficha y la lista de archivos de un mod
/// pueden cambiar, pero unos minutos de retraso no importan al planificar instalaciones.
const TTL_FILE: Duration = Duration::from_secs(30 * 60);
const TTL_MOD: Duration = Duration::from_secs(10 * 60);
const TTL_LIST: Duration = Duration::from_secs(3 * 60);
/// Tope de entradas por caché; al llegar se vacía.
const CACHE_CAP: usize = 1024;

type Slot<K, T> = Mutex<HashMap<K, (Instant, T)>>;

#[derive(Default)]
struct Caches {
    mods: Slot<u64, CfMod>,
    lists: Slot<String, Vec<CfFile>>,
    files: Slot<(u64, u64), CfFile>,
}

fn cache_get<K: std::hash::Hash + Eq, T: Clone>(slot: &Slot<K, T>, key: &K, ttl: Duration) -> Option<T> {
    let map = slot.lock().unwrap_or_else(|e| e.into_inner());
    map.get(key).filter(|(at, _)| at.elapsed() < ttl).map(|(_, v)| v.clone())
}

fn cache_put<K: std::hash::Hash + Eq, T>(slot: &Slot<K, T>, key: K, value: T) {
    let mut map = slot.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= CACHE_CAP {
        map.clear();
    }
    map.insert(key, (Instant::now(), value));
}

/// Cliente HTTP de CurseForge. La clave se oculta en `Debug`. Reutilizar el mismo cliente conserva las
/// conexiones abiertas (sin repetir el saludo TLS) y las cachés en memoria de sus respuestas.
pub struct CurseForgeClient {
    base_url: String,
    api_key: String,
    http: reqwest::Client,
    cache: Caches,
}

impl fmt::Debug for CurseForgeClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CurseForgeClient")
            .field("base_url", &self.base_url)
            .field("api_key", &"<oculta>")
            .finish_non_exhaustive()
    }
}

impl CurseForgeClient {
    /// Cliente contra la API oficial.
    pub fn new(api_key: impl Into<String>) -> KpResult<Self> {
        Self::with_base_url(api_key, DEFAULT_BASE_URL)
    }

    /// Cliente contra una base distinta (tests con servidor local).
    pub fn with_base_url(api_key: impl Into<String>, base: impl Into<String>) -> KpResult<Self> {
        let api_key = api_key.into();
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(KpError::new(ErrorCode::Auth, "Falta la clave de CurseForge"));
        }
        let http = http_client(&kp_download::default_user_agent())?;
        Ok(Self {
            base_url: base.into().trim_end_matches('/').to_string(),
            api_key: api_key.to_string(),
            http,
            cache: Caches::default(),
        })
    }

    /// Sustituye la versión anunciada en el User-Agent (la app la inyecta desde su versión).
    pub fn with_app_version(mut self, app_version: &str) -> KpResult<Self> {
        self.http = http_client(&kp_download::user_agent_for(app_version))?;
        Ok(self)
    }

    /// Busca mods de Minecraft y devuelve solo la página de resultados.
    pub async fn search(&self, query: &str, filter: &CfFilter, page_size: u32, index: u32) -> KpResult<Vec<CfMod>> {
        Ok(self.search_page(query, filter, page_size, index).await?.mods)
    }

    /// Busca mods de Minecraft con filtros, orden y total. `page_size` se acota a 1..=50 e
    /// `index` a 0..=10000, como en la referencia JS.
    pub async fn search_page(&self, query: &str, filter: &CfFilter, page_size: u32, index: u32) -> KpResult<CfSearchPage> {
        let mut params: Vec<(&str, String)> = vec![("gameId", MINECRAFT_GAME_ID.to_string())];
        if let Some(q) = non_empty(Some(query)) {
            params.push(("searchFilter", q.to_string()));
        }
        if let Some(class) = non_empty(filter.class.as_deref()) {
            params.push(("classId", class_id(class)?.to_string()));
        }
        if let Some(cat) = filter.category_id {
            params.push(("categoryId", cat.to_string()));
        }
        if let Some(gv) = non_empty(filter.game_version.as_deref()) {
            params.push(("gameVersion", gv.to_string()));
        }
        if let Some(loader) = non_empty(filter.loader.as_deref()) {
            let id = loader_id(loader)?;
            // La referencia solo aplica el loader a mod, modpack y plugin.
            if loader_applies(filter.class.as_deref()) {
                params.push(("modLoaderType", id.to_string()));
            }
        }
        params.push(("sortField", sort_field(filter.sort.as_deref().unwrap_or("")).to_string()));
        params.push(("sortOrder", "desc".to_string()));
        params.push(("pageSize", page_size.clamp(1, MAX_PAGE_SIZE).to_string()));
        params.push(("index", index.min(MAX_INDEX).to_string()));

        let env: PagedEnvelope<Vec<WireMod>> = self.get_json("/mods/search", &params).await?;
        let mods: Vec<CfMod> = env.data.into_iter().map(CfMod::from).collect();
        // Igual que Kindyr: si la API no da total, se usa el número de resultados recibidos.
        let total_count = env
            .pagination
            .map(|p| p.total_count)
            .filter(|n| *n > 0)
            .unwrap_or(mods.len() as u64);
        Ok(CfSearchPage { mods, total_count })
    }

    /// Varias categorías a la vez (chip "Todo" de Kindyr): una petición por categoría, fusión sin
    /// duplicados y reordenación local por descargas o fecha. Las páginas profundas son aproximadas.
    /// Con 0 o 1 categoría equivale a `search_page`.
    /// Diferencia: las peticiones son secuenciales; Kindyr las lanza en paralelo.
    pub async fn search_categories(
        &self,
        query: &str,
        filter: &CfFilter,
        category_ids: &[u32],
        page_size: u32,
        index: u32,
    ) -> KpResult<CfSearchPage> {
        let mut ids: Vec<u32> = Vec::new();
        for &id in category_ids {
            if id > 0 && !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids.truncate(MAX_CATEGORIES);
        if ids.len() <= 1 {
            let mut f = filter.clone();
            f.category_id = ids.first().copied().or(filter.category_id);
            return self.search_page(query, &f, page_size, index).await;
        }
        let limit = page_size.clamp(1, MAX_PAGE_SIZE);
        let mut seen: HashSet<u64> = HashSet::new();
        let mut merged: Vec<CfMod> = Vec::new();
        let mut total_count = 0u64;
        for id in ids {
            let mut f = filter.clone();
            f.category_id = Some(id);
            let page = self.search_page(query, &f, limit, index).await?;
            total_count += page.total_count;
            for m in page.mods {
                if seen.insert(m.id) {
                    merged.push(m);
                }
            }
        }
        match sort_field(filter.sort.as_deref().unwrap_or("")) {
            6 => merged.sort_by_key(|b| std::cmp::Reverse(b.download_count)),
            // newest (11) no expone fecha de creación en la búsqueda: se aproxima con date_modified.
            3 | 11 => merged.sort_by(|a, b| b.date_modified.cmp(&a.date_modified)),
            _ => {}
        }
        merged.truncate(limit as usize);
        Ok(CfSearchPage { mods: merged, total_count })
    }

    /// Categorías oficiales de Minecraft sin las de clase. Kindyr las cachea 24 h: esa caché es del llamador.
    pub async fn categories(&self) -> KpResult<Vec<CfCategory>> {
        let params = vec![("gameId", MINECRAFT_GAME_ID.to_string())];
        let items: Vec<WireCategory> = self.get_data("/categories", &params).await?;
        Ok(items
            .into_iter()
            .filter(|c| !c.is_class.unwrap_or(false))
            .map(|c| CfCategory { id: c.id, name: c.name, slug: c.slug, class_id: c.class_id })
            .collect())
    }

    /// Información básica de un proyecto, sin descripción ni capturas (para planificar instalaciones).
    pub async fn mod_info(&self, mod_id: u64) -> KpResult<CfMod> {
        if let Some(m) = cache_get(&self.cache.mods, &mod_id, TTL_MOD) {
            return Ok(m);
        }
        let info: WireMod = self.get_data(&format!("/mods/{mod_id}"), &[]).await?;
        let info = CfMod::from(info);
        cache_put(&self.cache.mods, mod_id, info.clone());
        Ok(info)
    }

    /// Detalle de un proyecto: información, autores, capturas, versiones y descripción HTML.
    /// La descripción es opcional: si falla, `body_html` queda vacío (igual que Kindyr).
    pub async fn mod_detail(&self, mod_id: u64) -> KpResult<CfModDetail> {
        let info_path = format!("/mods/{mod_id}");
        let description_path = format!("/mods/{mod_id}/description");
        let (info, description) = tokio::join!(
            self.get_data::<WireMod>(&info_path, &[]),
            self.get_data::<String>(&description_path, &[]),
        );
        let info = info?;
        let body_html = description.unwrap_or_default();

        let mut latest_game_versions: Vec<String> = Vec::new();
        for idx in info.latest_files_indexes.as_deref().unwrap_or(&[]) {
            if let Some(v) = idx.game_version.as_deref() {
                if looks_like_mc_version(v) && !latest_game_versions.iter().any(|x| x == v) {
                    latest_game_versions.push(v.to_string());
                }
            }
        }
        latest_game_versions.truncate(8);

        let authors: Vec<CfAuthor> = info
            .authors
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter_map(|a| {
                let name = a.name.clone().filter(|n| !n.is_empty())?;
                Some(CfAuthor { name, url: a.url.clone().unwrap_or_default() })
            })
            .collect();

        let screenshots: Vec<CfScreenshot> = info
            .screenshots
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter_map(|s| {
                let thumb = s.thumbnail_url.clone().filter(|u| !u.is_empty());
                let full = s.url.clone().filter(|u| !u.is_empty()).or_else(|| thumb.clone())?;
                let thumbnail_url = thumb.unwrap_or_else(|| full.clone());
                Some(CfScreenshot { url: full, thumbnail_url, title: s.title.clone().unwrap_or_default() })
            })
            .collect();

        Ok(CfModDetail {
            authors,
            screenshots,
            latest_game_versions,
            body_html,
            info: CfMod::from(info),
        })
    }

    /// Archivos de un mod, opcionalmente filtrados por versión de juego y loader.
    /// Devuelve la primera página (hasta 50 archivos). El "más nuevo" se elige entre ellos.
    pub async fn files(&self, mod_id: u64, game_version: Option<&str>, loader: Option<&str>) -> KpResult<Vec<CfFile>> {
        let mut params: Vec<(&str, String)> = vec![
            ("pageSize", FILES_PAGE_SIZE.to_string()),
            ("index", "0".to_string()),
        ];
        if let Some(gv) = non_empty(game_version) {
            params.push(("gameVersion", gv.to_string()));
        }
        if let Some(l) = non_empty(loader) {
            params.push(("modLoaderType", loader_id(l)?.to_string()));
        }
        let list_key = format!("{mod_id}|{params:?}");
        if let Some(list) = cache_get(&self.cache.lists, &list_key, TTL_LIST) {
            return Ok(list);
        }
        let files: Vec<WireFile> = self.get_data(&format!("/mods/{mod_id}/files"), &params).await?;
        let files: Vec<CfFile> = files.into_iter().map(|f| f.into_file(mod_id)).collect();
        for f in &files {
            cache_put(&self.cache.files, (mod_id, f.id), f.clone());
        }
        cache_put(&self.cache.lists, list_key, files.clone());
        Ok(files)
    }

    /// Un archivo concreto de un mod.
    pub async fn file(&self, mod_id: u64, file_id: u64) -> KpResult<CfFile> {
        if let Some(f) = cache_get(&self.cache.files, &(mod_id, file_id), TTL_FILE) {
            return Ok(f);
        }
        let file: WireFile = self.get_data(&format!("/mods/{mod_id}/files/{file_id}"), &[]).await?;
        let file = file.into_file(mod_id);
        cache_put(&self.cache.files, (mod_id, file_id), file.clone());
        Ok(file)
    }

    /// GET con la cabecera `x-api-key`; devuelve el campo `data` del sobre.
    async fn get_data<T: DeserializeOwned>(&self, path: &str, params: &[(&str, String)]) -> KpResult<T> {
        let envelope: Envelope<T> = self.get_json(path, params).await?;
        Ok(envelope.data)
    }

    /// GET con la cabecera `x-api-key`; deserializa el cuerpo completo (sobre incluido).
    /// Ante 429 espera `Retry-After` (tope 30 s) y reintenta hasta 2 veces.
    async fn get_json<T: DeserializeOwned>(&self, path: &str, params: &[(&str, String)]) -> KpResult<T> {
        let url = format!("{}{}", self.base_url, path);
        let mut rate_retries = 0u32;
        let bytes = loop {
            let started = std::time::Instant::now();
            let response = self
                .http
                .get(&url)
                .query(params)
                .header("x-api-key", self.api_key.as_str())
                .header(ACCEPT, "application/json")
                .send()
                .await
                .map_err(|e| net_err(path, e))?;
            let status = response.status();
            kp_download::trace_http("GET", &url, started, status.is_success());
            if status.as_u16() == 429 && rate_retries < MAX_RATE_RETRIES {
                let header = response.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok());
                tokio::time::sleep(retry_after_delay(header)).await;
                rate_retries += 1;
                continue;
            }
            if !status.is_success() {
                return Err(status_err(path, status.as_u16()));
            }
            break response.bytes().await.map_err(|e| net_err(path, e))?;
        };
        serde_json::from_slice(&bytes).map_err(|e| {
            KpError::new(ErrorCode::InvalidMetadata, "Respuesta de CurseForge con formato inválido")
                .with_detail(format!("{path}: {e}"))
        })
    }
}

// ------------------------------------------------------------------ mapeos

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

/// `sortField` de CurseForge según la referencia: relevance 1, downloads 6, follows 2, updated 3, newest 11.
/// Valor desconocido o vacío: relevancia.
pub fn sort_field(sort: &str) -> u32 {
    match sort.trim().to_ascii_lowercase().as_str() {
        "downloads" => 6,
        "follows" => 2,
        "updated" => 3,
        "newest" => 11,
        _ => 1,
    }
}

/// Clase de CurseForge para Minecraft (IDs de la referencia JS, verificados allí contra /v1/categories).
fn class_id(class: &str) -> KpResult<u32> {
    match class.to_ascii_lowercase().as_str() {
        "mod" => Ok(6),
        "modpack" => Ok(4471),
        "resourcepack" => Ok(12),
        "shader" => Ok(6552),
        "datapack" => Ok(6945),
        "plugin" => Ok(5),
        _ => Err(KpError::new(ErrorCode::InvalidMetadata, format!("Clase de CurseForge desconocida: {class}"))),
    }
}

/// `modLoaderType` oficial (docs: FileIndex.modLoaderType, 0 = Any, 1 = Forge, 4 = Fabric, 5 = Quilt, 6 = NeoForge).
fn loader_id(loader: &str) -> KpResult<u32> {
    match loader.to_ascii_lowercase().as_str() {
        "forge" => Ok(1),
        "fabric" => Ok(4),
        "quilt" => Ok(5),
        "neoforge" => Ok(6),
        _ => Err(KpError::new(ErrorCode::InvalidMetadata, format!("Loader desconocido para CurseForge: {loader}"))),
    }
}

fn loader_applies(class: Option<&str>) -> bool {
    matches!(
        class.map(|c| c.to_ascii_lowercase()).as_deref(),
        Some("mod") | Some("modpack") | Some("plugin")
    )
}

/// Aproximación de `^\d+\.\d+` de la referencia: "1.20.1" sí, "Fabric" o "1.x" no.
fn looks_like_mc_version(v: &str) -> bool {
    let mut parts = v.split('.');
    let digits = |p: Option<&str>| p.is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()));
    digits(parts.next()) && digits(parts.next())
}

fn net_err(path: &str, e: reqwest::Error) -> KpError {
    KpError::new(ErrorCode::Network, "Fallo de red al consultar CurseForge")
        .with_detail(format!("{path}: {}", e.without_url()))
}

fn status_err(path: &str, status: u16) -> KpError {
    let detail = format!("{path} -> HTTP {status}");
    let err = match status {
        401 | 403 => KpError::new(ErrorCode::Auth, "CurseForge rechazó la clave. Revísala e inténtalo de nuevo"),
        404 => KpError::new(ErrorCode::InvalidMetadata, "CurseForge no encontró el recurso pedido"),
        429 => KpError::new(ErrorCode::Network, "CurseForge limitó las peticiones (cuota). Reintenta más tarde"),
        500..=599 => KpError::new(ErrorCode::Network, "CurseForge no está disponible ahora mismo"),
        400 | 422 => KpError::new(ErrorCode::InvalidMetadata, "CurseForge rechazó la petición"),
        _ => KpError::new(ErrorCode::Unknown, "CurseForge respondió con un error inesperado"),
    };
    err.with_detail(detail)
}

// ------------------------------------------------------------ modelos de red

#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
}

#[derive(Deserialize)]
struct PagedEnvelope<T> {
    data: T,
    #[serde(default)]
    pagination: Option<WirePagination>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WirePagination {
    #[serde(default)]
    total_count: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireMod {
    id: u64,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    download_count: u64,
    #[serde(default)]
    logo: Option<WireLogo>,
    #[serde(default)]
    authors: Option<Vec<WireAuthor>>,
    #[serde(default)]
    categories: Option<Vec<WireModCategory>>,
    #[serde(default)]
    class_id: Option<u32>,
    #[serde(default)]
    date_created: Option<String>,
    #[serde(default)]
    date_modified: Option<String>,
    /// Ausente o null equivale a `true`, como en Kindyr (`!== false`).
    #[serde(default)]
    allow_mod_distribution: Option<bool>,
    #[serde(default)]
    links: Option<WireLinks>,
    #[serde(default)]
    screenshots: Option<Vec<WireScreenshot>>,
    #[serde(default)]
    latest_files_indexes: Option<Vec<WireFileIndex>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireLogo {
    #[serde(default)]
    thumbnail_url: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
struct WireAuthor {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
struct WireModCategory {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireLinks {
    #[serde(default)]
    website_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireScreenshot {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    thumbnail_url: Option<String>,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireFileIndex {
    #[serde(default)]
    game_version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireCategory {
    id: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    class_id: Option<u32>,
    #[serde(default)]
    is_class: Option<bool>,
}

impl From<WireMod> for CfMod {
    fn from(m: WireMod) -> Self {
        let logo_url = m
            .logo
            .and_then(|l| l.thumbnail_url.or(l.url))
            .filter(|s| !s.is_empty());
        let author = m
            .authors
            .as_deref()
            .and_then(|a| a.first())
            .and_then(|a| a.name.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "CurseForge".to_string());
        let categories = m
            .categories
            .unwrap_or_default()
            .into_iter()
            .filter_map(|c| c.name)
            .collect();
        CfMod {
            id: m.id,
            slug: m.slug,
            name: m.name,
            summary: m.summary,
            author,
            download_count: m.download_count,
            logo_url,
            categories,
            class_id: m.class_id,
            date_created: m.date_created.unwrap_or_default(),
            date_modified: m.date_modified.unwrap_or_default(),
            allow_mod_distribution: m.allow_mod_distribution.unwrap_or(true),
            website_url: m.links.and_then(|l| l.website_url).unwrap_or_default(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireFile {
    id: u64,
    #[serde(default)]
    mod_id: Option<u64>,
    #[serde(default)]
    file_name: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    file_length: u64,
    #[serde(default)]
    download_count: Option<u64>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    hashes: Option<Vec<WireHash>>,
    #[serde(default)]
    game_versions: Option<Vec<String>>,
    #[serde(default)]
    file_date: Option<String>,
    #[serde(default)]
    date_published: Option<String>,
    #[serde(default)]
    dependencies: Option<Vec<WireDependency>>,
    #[serde(default)]
    release_type: Option<u32>,
}

#[derive(Deserialize)]
struct WireHash {
    value: String,
    /// 1 = Sha1, 2 = Md5 (docs oficiales: FileHash.algo).
    algo: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireDependency {
    mod_id: u64,
    /// Ver `REQUIRED_DEPENDENCY` e `INCOMPATIBLE_DEPENDENCY` (docs oficiales: FileRelationType).
    relation_type: u32,
}

impl WireFile {
    fn into_file(self, fallback_mod_id: u64) -> CfFile {
        let sha1 = self
            .hashes
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .find(|h| h.algo == 1)
            .map(|h| h.value.to_ascii_lowercase());
        let date_published = self.date_published.or(self.file_date).unwrap_or_default();
        CfFile {
            id: self.id,
            mod_id: self.mod_id.unwrap_or(fallback_mod_id),
            file_name: self.file_name,
            display_name: self.display_name,
            file_length: self.file_length,
            download_count: self.download_count.unwrap_or(0),
            download_url: self.download_url,
            sha1,
            game_versions: self.game_versions.unwrap_or_default(),
            date_published,
            release_type: self.release_type.unwrap_or(1),
            dependencies: self
                .dependencies
                .unwrap_or_default()
                .into_iter()
                .map(|d| CfDependency {
                    mod_id: d.mod_id,
                    relation_type: d.relation_type,
                    required: d.relation_type == REQUIRED_DEPENDENCY,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_is_capped_and_defaults_to_one_second() {
        assert_eq!(retry_after_delay(Some("0")), Duration::ZERO);
        assert_eq!(retry_after_delay(Some(" 5 ")), Duration::from_secs(5));
        assert_eq!(retry_after_delay(Some("3600")), MAX_RETRY_AFTER);
        assert_eq!(retry_after_delay(Some("Wed, 21 Oct 2015 07:28:00 GMT")), Duration::from_secs(1));
        assert_eq!(retry_after_delay(None), Duration::from_secs(1));
    }
}
