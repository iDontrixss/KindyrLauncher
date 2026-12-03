//! Skins de Minecraft (prototipo): cliente de api.minecraftservices.com, validacion de PNG,
//! biblioteca local de skins y URLs de previsualizacion de mc-heads.
//!
//! Reimplementa el comportamiento de Kindyr (Electron): main/skins.js y skin-security.js.
//! El access token llega como parametro y nunca se escribe en logs, errores ni `Debug`.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kp_types::{ErrorCode, KpError, KpResult};
use reqwest::header::{CONTENT_TYPE, RETRY_AFTER};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;
use url::Url;

/// Limite de bytes de una skin (igual que Kindyr: 5 MiB).
pub const MAX_SKIN_BYTES: usize = 5 * 1024 * 1024;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
/// Unicas fuentes permitidas para "aplicar por URL" (igual que Kindyr).
const SOURCE_HOSTS: [&str; 2] = ["mc-heads.net", "www.mc-heads.net"];
const MAX_REDIRECTS: usize = 3;
const MAX_UPLOAD_RETRIES: u32 = 3;
const MAX_NAME_CHARS: usize = 80;
const MAX_MESSAGE_CHARS: usize = 200;
// User-Agent: `kp_download::default_user_agent()`, la misma versión para todo el launcher.
/// Tope de espera que pide el servidor con `Retry-After` (segundos).
const MAX_RETRY_AFTER_SECS: u64 = 30;

/// URLs de Minecraft Services. Igual que `AuthEndpoints` en kp-auth: sobrescribibles en tests.
#[derive(Debug, Clone)]
pub struct SkinEndpoints {
    pub profile: String,
    pub upload: String,
    /// Búsqueda de perfil por nombre (Mojang). Se le añade `/<nombre>`.
    pub lookup: String,
}

impl Default for SkinEndpoints {
    fn default() -> Self {
        Self {
            profile: "https://api.minecraftservices.com/minecraft/profile".into(),
            upload: "https://api.minecraftservices.com/minecraft/profile/skins".into(),
            lookup: "https://api.mojang.com/users/profiles/minecraft".into(),
        }
    }
}

/// Variante del modelo de brazos. Cualquier valor distinto de "slim" es classic (como Kindyr).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkinModel {
    Classic,
    Slim,
}

impl SkinModel {
    pub fn from_label(label: &str) -> Self {
        if label.eq_ignore_ascii_case("slim") {
            Self::Slim
        } else {
            Self::Classic
        }
    }

    pub fn as_variant(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Slim => "slim",
        }
    }
}

/// Skin activa del perfil. `url` es `None` si la cuenta usa la skin por defecto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentSkin {
    pub uuid: String,
    pub name: String,
    pub url: Option<String>,
    pub model: SkinModel,
}

/// Entrada de la biblioteca local. `file_name` es `<nombre>-<ms>.png`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSkin {
    pub file_name: String,
    pub name: String,
    pub size_bytes: u64,
    pub modified_ms: u64,
}

/// Cliente HTTP de skins. Dos clientes: uno para la API (sin redirecciones) y otro
/// para descargas desde mc-heads (limite de redirecciones y allowlist en cada salto).
pub struct SkinClient {
    http: reqwest::Client,
    downloads: reqwest::Client,
    endpoints: SkinEndpoints,
}

impl SkinClient {
    pub fn new(endpoints: SkinEndpoints) -> KpResult<Self> {
        // La API lleva el token de Minecraft: no sigue redirecciones.
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(kp_download::default_user_agent())
            .build()
            .map_err(|_| KpError::new(ErrorCode::Unknown, "No se pudo crear el cliente HTTP."))?;
        let policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS || !is_allowed_source(attempt.url()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        });
        let downloads = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(15))
            .redirect(policy)
            .user_agent(kp_download::default_user_agent())
            .build()
            .map_err(|_| KpError::new(ErrorCode::Unknown, "No se pudo crear el cliente HTTP."))?;
        Ok(Self { http, downloads, endpoints })
    }

    /// Lee el perfil y devuelve la skin activa (GET /minecraft/profile).
    pub async fn current_skin(&self, access_token: &str) -> KpResult<CurrentSkin> {
        let resp = self
            .http
            .get(&self.endpoints.profile)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| net_error("consulta del perfil", &e))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.map_err(|e| net_error("consulta del perfil", &e))?;
        if !(200..300).contains(&status) {
            return Err(classify(status, &text).0);
        }
        let profile: ProfileResponse = serde_json::from_str(&text).map_err(|_| invalid_response())?;
        let active = profile.skins.iter().find(|s| s.state.eq_ignore_ascii_case("ACTIVE"));
        Ok(CurrentSkin {
            uuid: profile.id,
            name: profile.name,
            url: active.filter(|s| s.url.starts_with("https://")).map(|s| s.url.clone()),
            model: active.map_or(SkinModel::Classic, |s| SkinModel::from_label(&s.variant)),
        })
    }

    /// Valida el PNG y lo sube (POST /minecraft/profile/skins, multipart).
    /// Reintenta 429/502/503/504 con backoff de 1, 2, 4 s (o Retry-After), como Kindyr.
    pub async fn upload_skin(&self, access_token: &str, png: &[u8], model: SkinModel) -> KpResult<()> {
        validate_skin_png(png)?;
        let boundary = format!("----KpSkinBoundary{:x}", now_nanos());
        let body = multipart_body(&boundary, model, png);
        let mut attempt: u32 = 0;
        loop {
            match self.post_upload(access_token, &boundary, body.clone()).await {
                Ok(()) => return Ok(()),
                Err(failure) if failure.transient && attempt < MAX_UPLOAD_RETRIES => {
                    let delay = failure.retry_after.unwrap_or(1u64 << attempt).min(MAX_RETRY_AFTER_SECS);
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                    attempt += 1;
                }
                Err(failure) => return Err(failure.error),
            }
        }
    }

    /// Descarga desde mc-heads (solo https y allowlist) y sube la skin.
    pub async fn upload_skin_from_url(&self, access_token: &str, source: &str, model: SkinModel) -> KpResult<()> {
        let png = self.download_skin_source(source).await?;
        self.upload_skin(access_token, &png, model).await
    }

    /// Descarga una skin de una fuente permitida, con tope de 5 MiB y validacion PNG.
    pub async fn download_skin_source(&self, source: &str) -> KpResult<Vec<u8>> {
        let url = validate_skin_source_url(source)?;
        let mut resp = self
            .downloads
            .get(url)
            .send()
            .await
            .map_err(|e| net_error("descarga de la skin", &e))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(KpError::new(
                ErrorCode::Network,
                format!("No se pudo descargar la skin (error {status}). Inténtalo de nuevo más tarde."),
            ));
        }
        if resp.content_length().is_some_and(|len| len > MAX_SKIN_BYTES as u64) {
            return Err(too_large());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|e| net_error("descarga de la skin", &e))? {
            if bytes.len() + chunk.len() > MAX_SKIN_BYTES {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        validate_skin_png(&bytes)?;
        Ok(bytes)
    }

    /// Busca un perfil de Minecraft por nombre de usuario (la interfaz no puede hacerlo: CORS).
    pub async fn lookup_profile(&self, username: &str) -> KpResult<ProfileLookup> {
        let name = validate_username(username)?;
        let url = format!("{}/{}", self.endpoints.lookup.trim_end_matches('/'), name);
        let resp = self.http.get(url).send().await.map_err(|e| net_error("búsqueda del usuario", &e))?;
        match resp.status().as_u16() {
            200 => {}
            204 | 404 => {
                return Err(KpError::new(ErrorCode::InvalidMetadata, format!("No se encontró el usuario \"{name}\".")))
            }
            429 => {
                return Err(KpError::new(
                    ErrorCode::Network,
                    "Mojang recibió demasiadas consultas. Espera un momento e inténtalo de nuevo.",
                ))
            }
            s => {
                return Err(KpError::new(
                    ErrorCode::Network,
                    format!("No se pudo buscar el usuario (error {s}). Inténtalo de nuevo más tarde."),
                ))
            }
        }
        let found: ProfileLookup = resp.json().await.map_err(|_| invalid_response())?;
        if found.id.len() != 32 || !found.id.bytes().all(|b| b.is_ascii_hexdigit()) || found.name.is_empty() {
            return Err(invalid_response());
        }
        Ok(found)
    }

    async fn post_upload(&self, access_token: &str, boundary: &str, body: Vec<u8>) -> Result<(), UploadFailure> {
        let resp = self
            .http
            .post(&self.endpoints.upload)
            .bearer_auth(access_token)
            .header(CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
            .body(body)
            .send()
            .await
            .map_err(|e| UploadFailure {
                error: net_error("subida de la skin", &e),
                transient: false,
                retry_after: None,
            })?;
        let status = resp.status().as_u16();
        if status == 200 || status == 204 {
            return Ok(());
        }
        let retry_after = resp
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let text = resp.text().await.unwrap_or_default();
        let (error, transient) = classify(status, &text);
        Err(UploadFailure { error, transient, retry_after })
    }
}

/// Perfil devuelto por la búsqueda por nombre: UUID sin guiones y nombre con su capitalización real.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileLookup {
    pub id: String,
    pub name: String,
}

/// Un nombre de Minecraft válido: 3 a 16 caracteres `[A-Za-z0-9_]` (sin espacios alrededor).
pub fn validate_username(username: &str) -> KpResult<&str> {
    let name = username.trim();
    let valid = (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if valid {
        Ok(name)
    } else {
        Err(KpError::new(
            ErrorCode::InvalidMetadata,
            "El nombre de usuario debe tener de 3 a 16 caracteres: letras, números o guion bajo.",
        ))
    }
}

struct UploadFailure {
    error: KpError,
    transient: bool,
    retry_after: Option<u64>,
}

#[derive(Deserialize)]
struct ProfileResponse {
    id: String,
    name: String,
    #[serde(default)]
    skins: Vec<ProfileSkin>,
}

#[derive(Deserialize)]
struct ProfileSkin {
    #[serde(default)]
    state: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    variant: String,
}

/// Biblioteca local de skins guardadas en un directorio que pasa el llamador
/// (en Kindyr: `<kindyr data root>/skins`). Formato: PNG validado, `<nombre>-<ms>.png`.
pub struct SkinLibrary {
    dir: PathBuf,
}

impl SkinLibrary {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Guarda un PNG validado. Nunca sobrescribe; permisos 0600 en Unix. Escribe en un temporal con
    /// extensión `.tmp` (que `list` ignora), lo sincroniza y lo renombra: un fallo a mitad no deja una
    /// skin truncada con nombre válido.
    pub fn add(&self, name: &str, png: &[u8]) -> KpResult<SavedSkin> {
        validate_skin_png(png)?;
        create_private_dir(&self.dir)?;
        let file_name = format!("{}-{}.png", sanitize_skin_name(name), now_ms());
        let path = self.dir.join(&file_name);
        if path.exists() {
            return Err(KpError::new(ErrorCode::Io, "Ya existe una skin con ese nombre. Inténtalo de nuevo."));
        }
        let tmp = self.dir.join(format!(".{file_name}.{}.tmp", std::process::id()));
        let _ = fs::remove_file(&tmp);
        let written = (|| -> KpResult<()> {
            let mut file = open_private_new(&tmp)?;
            file.write_all(png).map_err(|e| KpError::from_io("escribir la skin", &e))?;
            file.sync_all().map_err(|e| KpError::from_io("escribir la skin", &e))
        })();
        let renamed = written.and_then(|()| fs::rename(&tmp, &path).map_err(|e| KpError::from_io("guardar la skin", &e)));
        if let Err(e) = renamed {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        let meta = fs::metadata(&path).map_err(|e| KpError::from_io("leer la skin guardada", &e))?;
        Ok(describe(file_name, &meta))
    }

    /// Lista las skins guardadas, mas recientes primero. Directorio inexistente = lista vacia.
    pub fn list(&self) -> KpResult<Vec<SavedSkin>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(KpError::from_io("leer la biblioteca de skins", &e)),
        };
        let mut skins = Vec::new();
        for entry in entries {
            // Una entrada ilegible (bloqueada, sin permisos) se salta: no oculta el resto de la biblioteca.
            let Ok(entry) = entry else { continue };
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if !is_library_file_name(&file_name) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_file() {
                skins.push(describe(file_name, &meta));
            }
        }
        skins.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms).then_with(|| a.file_name.cmp(&b.file_name)));
        Ok(skins)
    }

    /// Lee y revalida un PNG guardado (para subirlo despues con `upload_skin`).
    pub fn read(&self, file_name: &str) -> KpResult<Vec<u8>> {
        let path = self.resolve(file_name)?;
        let meta = fs::metadata(&path).map_err(|e| KpError::from_io("leer la skin guardada", &e))?;
        if meta.len() > MAX_SKIN_BYTES as u64 {
            return Err(too_large());
        }
        let bytes = fs::read(&path).map_err(|e| KpError::from_io("leer la skin guardada", &e))?;
        validate_skin_png(&bytes)?;
        Ok(bytes)
    }

    /// Borra una skin guardada. Solo acepta nombres de archivo simples (sin rutas).
    pub fn remove(&self, file_name: &str) -> KpResult<()> {
        let path = self.resolve(file_name)?;
        fs::remove_file(&path).map_err(|e| KpError::from_io("borrar la skin", &e))
    }

    fn resolve(&self, file_name: &str) -> KpResult<PathBuf> {
        if !is_library_file_name(file_name) {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "Nombre de skin no válido."));
        }
        Ok(self.dir.join(file_name))
    }
}

/// Valida un PNG de skin: no vacio, <= 5 MiB, firma PNG, cabecera IHDR de 64x64 o 64x32.
/// Solo lee la cabecera (no decodifica los pixeles, a diferencia de nativeImage en Kindyr).
pub fn validate_skin_png(bytes: &[u8]) -> KpResult<()> {
    if bytes.is_empty() || bytes.len() > MAX_SKIN_BYTES {
        return Err(KpError::new(
            ErrorCode::InvalidMetadata,
            "La skin está vacía o supera el límite de 5 MiB.",
        ));
    }
    if bytes.len() < 24 || bytes[..8] != PNG_SIGNATURE[..] || bytes[12..16] != b"IHDR"[..] {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "La skin debe ser un PNG válido."));
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width != 64 || (height != 32 && height != 64) {
        return Err(KpError::new(
            ErrorCode::InvalidMetadata,
            "La skin debe medir 64×64 o 64×32 píxeles.",
        ));
    }
    Ok(())
}

/// Valida una URL de origen: https y host en la allowlist (mc-heads.net).
pub fn validate_skin_source_url(value: &str) -> KpResult<Url> {
    let url = Url::parse(value).map_err(|_| source_not_allowed())?;
    if is_allowed_source(&url) {
        Ok(url)
    } else {
        Err(source_not_allowed())
    }
}

/// Nombre seguro para archivo: NFKD sin diacriticos, solo [A-Za-z0-9._-], max 80 caracteres.
pub fn sanitize_skin_name(value: &str) -> String {
    let mut replaced = String::new();
    let mut in_invalid_run = false;
    for c in value.nfkd().filter(|c| !is_combining_mark(*c)) {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            replaced.push(c);
            in_invalid_run = false;
        } else if !in_invalid_run {
            replaced.push('-');
            in_invalid_run = true;
        }
    }
    let trimmed = replaced.trim_matches(|c| c == '.' || c == '-');
    let limited: String = trimmed.chars().take(MAX_NAME_CHARS).collect();
    let base = if limited.is_empty() { "skin".to_string() } else { limited };
    // Un primer segmento reservado por Windows (`nul.x`, `con.txt`) se toma como dispositivo: se antepone un
    // prefijo para que el nombre nunca sea un dispositivo.
    let first = base.split('.').next().unwrap_or("").to_ascii_uppercase();
    if is_windows_reserved(&first) {
        format!("skin-{base}")
    } else {
        base
    }
}

/// Nombres de dispositivo reservados en Windows: CON, PRN, AUX, NUL, COM1-COM9 y LPT1-LPT9.
fn is_windows_reserved(upper: &str) -> bool {
    matches!(upper, "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
}

/// Cabeza completa (skin) en mc-heads para un UUID (con o sin guiones).
pub fn mc_heads_skin_url(uuid: &str) -> String {
    format!("https://mc-heads.net/skin/{}", hex_only(uuid))
}

/// Avatar en mc-heads (Kindyr usa 48 px en la UI).
pub fn mc_heads_avatar_url(uuid: &str, px: u32) -> String {
    format!("https://mc-heads.net/avatar/{}/{px}", hex_only(uuid))
}

/// Cuerpo en mc-heads (Kindyr usa 160 px en la UI).
pub fn mc_heads_body_url(uuid: &str, px: u32) -> String {
    format!("https://mc-heads.net/body/{}/{px}", hex_only(uuid))
}

fn hex_only(uuid: &str) -> String {
    uuid.chars().filter(|c| c.is_ascii_hexdigit()).collect()
}

/// https, host de la allowlist, sin credenciales y sin puerto explícito (`:443` se normaliza a ninguno).
fn is_allowed_source(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url
            .host_str()
            .is_some_and(|h| SOURCE_HOSTS.contains(&h.to_ascii_lowercase().as_str()))
}

fn source_not_allowed() -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, "La fuente de la skin no está permitida.")
}

fn too_large() -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, "La skin supera el límite de 5 MiB.")
}

fn invalid_response() -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, "Respuesta inesperada del servicio de skins.")
}

/// Clasifica un estado HTTP. Devuelve (error, transitorio). Nunca incluye el cuerpo crudo.
fn classify(status: u16, body: &str) -> (KpError, bool) {
    match status {
        401 => (
            KpError::new(ErrorCode::Auth, "La sesión de Minecraft caducó; inicia sesión de nuevo."),
            false,
        ),
        403 => (
            KpError::new(ErrorCode::Auth, "La cuenta no tiene permiso para cambiar la skin."),
            false,
        ),
        404 => (
            KpError::new(ErrorCode::Auth, "No se encontró el perfil de Minecraft de esta cuenta."),
            false,
        ),
        429 | 502 | 503 | 504 => (
            KpError::new(
                ErrorCode::Network,
                format!("El servicio de skins no está disponible (HTTP {status})."),
            ),
            true,
        ),
        _ => {
            let server_message = serde_json::from_str::<Value>(body).ok().and_then(|v| {
                v.get("error")
                    .or_else(|| v.get("errorMessage"))
                    .or_else(|| v.get("message"))
                    .and_then(Value::as_str)
                    .map(|s| s.chars().take(MAX_MESSAGE_CHARS).collect::<String>())
            });
            let message = match server_message {
                Some(m) => format!("Minecraft rechazó la operación: {m}"),
                None => format!("Minecraft rechazó la operación (HTTP {status})."),
            };
            (KpError::new(ErrorCode::Unknown, message), false)
        }
    }
}

fn net_error(step: &str, e: &reqwest::Error) -> KpError {
    let kind = if e.is_timeout() {
        "tiempo agotado"
    } else if e.is_connect() {
        "no se pudo conectar"
    } else {
        "error de red"
    };
    KpError::new(ErrorCode::Network, format!("Fallo de red en la {step} ({kind})."))
}

fn multipart_body(boundary: &str, model: SkinModel, png: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(png.len() + 512);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{}\r\n",
            model.as_variant()
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(png);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Nombre de archivo de la biblioteca: un solo componente, sin separadores ni `:`, terminado en .png.
fn is_library_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.ends_with(".png")
        && name != ".png"
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
}

fn describe(file_name: String, meta: &fs::Metadata) -> SavedSkin {
    let stem = file_name.strip_suffix(".png").unwrap_or(file_name.as_str());
    let name = match stem.rsplit_once('-') {
        Some((base, ts)) if !base.is_empty() && !ts.is_empty() && ts.bytes().all(|b| b.is_ascii_digit()) => {
            base.to_string()
        }
        _ => stem.to_string(),
    };
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    SavedSkin {
        file_name,
        name,
        size_bytes: meta.len(),
        modified_ms,
    }
}

fn create_private_dir(dir: &Path) -> KpResult<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    set_private_dir_mode(&mut builder);
    builder.create(dir).map_err(|e| KpError::from_io("crear la biblioteca de skins", &e))
}

fn open_private_new(path: &Path) -> KpResult<fs::File> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    set_private_file_mode(&mut opts);
    opts.open(path).map_err(|e| {
        if e.kind() == ErrorKind::AlreadyExists {
            KpError::new(ErrorCode::Io, "Ya existe una skin con ese nombre. Inténtalo de nuevo.")
        } else {
            KpError::from_io("crear el archivo de la skin", &e)
        }
    })
}

#[cfg(unix)]
fn set_private_dir_mode(builder: &mut fs::DirBuilder) {
    use std::os::unix::fs::DirBuilderExt;
    builder.mode(0o700);
}

#[cfg(not(unix))]
fn set_private_dir_mode(_builder: &mut fs::DirBuilder) {}

#[cfg(unix)]
fn set_private_file_mode(opts: &mut fs::OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    opts.mode(0o600);
}

#[cfg(not(unix))]
fn set_private_file_mode(_opts: &mut fs::OpenOptions) {}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}
