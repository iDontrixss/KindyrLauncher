//! Descargas robustas para el prototipo: paralelas, con verificación de hash, reintentos,
//! reanudación (`Range`), cancelación cooperativa y caché de JSON para uso sin conexión.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult, Unit};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Versión de la app anunciada en el User-Agent por defecto. La app la sustituye con
/// `Downloader::with_app_version`.
pub const DEFAULT_APP_VERSION: &str = "0.3.1-beta.1";
/// Contacto público en el User-Agent, como piden las APIs (Modrinth: identificador único y con contacto).
pub const USER_AGENT_CONTACT: &str = "github.com/iDontrixss/KindyrLauncher";
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
const CANCEL_POLL: Duration = Duration::from_millis(40);
/// Tope de cuerpo para metadatos (JSON, caché): una respuesta mayor se rechaza sin cargarla en memoria.
const MAX_METADATA_BYTES: u64 = 64 * 1024 * 1024;
/// Tope de una descarga cuyo tamaño no se conoce de antemano.
const MAX_UNSIZED_DOWNLOAD: u64 = 4 * 1024 * 1024 * 1024;
/// Redirecciones permitidas en una petición.
const MAX_REDIRECTS: usize = 5;

/// Suma de verificación esperada, en hexadecimal minúsculas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checksum {
    Sha1(String),
    Sha256(String),
}

#[derive(Debug, Clone)]
pub struct DownloadItem {
    pub url: String,
    pub dest: PathBuf,
    pub checksum: Option<Checksum>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DownloadSummary {
    pub total: usize,
    pub downloaded: usize,
    pub skipped: usize,
    pub bytes: u64,
}

pub struct Downloader {
    client: reqwest::Client,
    concurrency: usize,
    retries: u32,
}

// ---------------------------------------------------------------- utilidades

enum Hasher {
    S1(Sha1),
    S2(Sha256),
}

impl Hasher {
    fn for_checksum(c: &Checksum) -> Self {
        match c {
            Checksum::Sha1(_) => Hasher::S1(Sha1::new()),
            Checksum::Sha256(_) => Hasher::S2(Sha256::new()),
        }
    }
    fn update(&mut self, data: &[u8]) {
        match self {
            Hasher::S1(h) => h.update(data),
            Hasher::S2(h) => h.update(data),
        }
    }
    fn finish_hex(self) -> String {
        match self {
            Hasher::S1(h) => hex::encode(h.finalize()),
            Hasher::S2(h) => hex::encode(h.finalize()),
        }
    }
}

fn expected_hex(c: &Checksum) -> &str {
    match c {
        Checksum::Sha1(s) | Checksum::Sha256(s) => s,
    }
}

/// Interpreta el contenido de un `.sha256` / `.sha1` publicado: primer token, hexadecimal y de la
/// longitud correcta (64 o 40). Formato Maven habitual: `<hex>  <archivo>`.
pub fn parse_checksum_text(text: &str, sha256: bool) -> Option<Checksum> {
    let tok = text.split_whitespace().next()?.to_ascii_lowercase();
    if !tok.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match (sha256, tok.len()) {
        (true, 64) => Some(Checksum::Sha256(tok)),
        (false, 40) => Some(Checksum::Sha1(tok)),
        _ => None,
    }
}

async fn hash_file(path: &Path, checksum: &Checksum) -> std::io::Result<String> {
    let mut file = fs::File::open(path).await?;
    let mut hasher = Hasher::for_checksum(checksum);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finish_hex())
}

/// ¿El archivo existe y coincide con el checksum / tamaño esperados?
/// Sin ninguno de los dos basta con que exista y no esté vacío.
pub async fn file_matches(path: &Path, checksum: Option<&Checksum>, size: Option<u64>) -> bool {
    let meta = match fs::metadata(path).await {
        Ok(m) if m.is_file() => m,
        _ => return false,
    };
    if let Some(s) = size {
        if meta.len() != s {
            return false;
        }
    }
    match checksum {
        Some(c) => match hash_file(path, c).await {
            Ok(h) => h.eq_ignore_ascii_case(expected_hex(c)),
            Err(_) => false,
        },
        None => size.is_some() || meta.len() > 0,
    }
}

/// Temporal canónico `<dest>.part`: reanudable por `Range` entre llamadas (ver `download_with_retries`).
fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// Destinos con una descarga activa en este proceso.
static PARTS_IN_USE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Reserva del `.part` canónico de un destino; se libera al soltarla.
struct PartClaim(PathBuf);

fn claim_part(dest: &Path) -> Option<PartClaim> {
    let mut used = PARTS_IN_USE.lock().unwrap_or_else(|e| e.into_inner());
    if used.iter().any(|p| p == dest) {
        return None;
    }
    used.push(dest.to_path_buf());
    Some(PartClaim(dest.to_path_buf()))
}

impl Drop for PartClaim {
    fn drop(&mut self) {
        let mut used = PARTS_IN_USE.lock().unwrap_or_else(|e| e.into_inner());
        used.retain(|p| p != &self.0);
    }
}

static PART_SEQ: AtomicU64 = AtomicU64::new(0);

/// Temporal exclusivo de una descarga (STB-05): `<dest>.<pid>-<n>.part`. Dos descargas al mismo
/// destino (mismo proceso o procesos distintos) no comparten archivo parcial.
fn unique_part_path(dest: &Path) -> PathBuf {
    let n = PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut s = dest.as_os_str().to_owned();
    s.push(format!(".{}-{n}.part", std::process::id()));
    PathBuf::from(s)
}

async fn wait_cancel(cancel: &CancelToken) {
    while !cancel.is_cancelled() {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

/// Espera `d` o hasta que se cancele (devuelve `Cancelled`).
async fn sleep_or_cancel(d: Duration, cancel: &CancelToken) -> KpResult<()> {
    tokio::select! {
        _ = tokio::time::sleep(d) => Ok(()),
        _ = wait_cancel(cancel) => Err(KpError::cancelled()),
    }
}

/// URL sin query ni fragmento: los parámetros pueden llevar tokens y no deben llegar a errores ni a la UI.
fn url_sin_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

fn net_err(url: &str, e: reqwest::Error) -> KpError {
    KpError::new(ErrorCode::Network, "Fallo de red durante la descarga")
        .with_detail(format!("{}: {}", url_sin_query(url), e.without_url()))
}

fn status_err(url: &str, status: reqwest::StatusCode) -> KpError {
    let mut e = KpError::new(ErrorCode::Network, format!("El servidor respondió {status}"))
        .with_detail(format!("{} -> HTTP {}", url_sin_query(url), status.as_u16()));
    e.retryable = status.is_server_error() || status.as_u16() == 429;
    e
}

/// Metadatos que superan `MAX_METADATA_BYTES`.
fn too_big(url: &str) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, "La respuesta del servidor es demasiado grande")
        .with_detail(url_sin_query(url).to_string())
}

/// Primer byte de una cabecera `Content-Range: bytes <inicio>-<fin>/<total>`.
fn content_range_start(value: &str) -> Option<u64> {
    value.trim().strip_prefix("bytes ")?.split('-').next()?.trim().parse().ok()
}

/// Redirecciones: como máximo `MAX_REDIRECTS` saltos y nunca de https a http.
fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let from_https = attempt.previous().last().is_some_and(|prev| prev.scheme() == "https");
        if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("demasiadas redirecciones")
        } else if from_https && attempt.url().scheme() != "https" {
            attempt.error("redirección de https a http rechazada")
        } else {
            attempt.follow()
        }
    })
}

/// Traza de peticiones de metadatos (solo con la variable `KP_HTTP_TRACE`): una línea por petición en stderr
/// con la hora (ms desde que se pidió la primera traza), la duración y la URL sin parámetros.
pub fn trace_http(verb: &str, url: &str, started: Instant, ok: bool) {
    if std::env::var_os("KP_HTTP_TRACE").is_none() {
        return;
    }
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let t0 = *T0.get_or_init(|| started);
    let path = url_sin_query(url);
    let short = path.split("//").nth(1).unwrap_or(path);
    eprintln!(
        "[http] t={:>6}ms dur={:>5}ms {} {} {}",
        started.saturating_duration_since(t0).as_millis(),
        started.elapsed().as_millis(),
        if ok { "ok " } else { "ERR" },
        verb,
        short
    );
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_millis((250u64 << attempt.min(4)).min(4000))
}

struct Throttle {
    last: Instant,
}
impl Throttle {
    fn new() -> Self {
        Self { last: Instant::now() }
    }
    fn ready(&mut self) -> bool {
        if self.last.elapsed() >= PROGRESS_INTERVAL {
            self.last = Instant::now();
            true
        } else {
            false
        }
    }
}

// ------------------------------------------------------------------ Downloader

/// User-Agent del launcher para una versión concreta: `KindyrLauncher/<versión> (<contacto>)`.
/// Único punto de definición: lo usan kp-download, kp-modrinth y kp-curseforge. Sin datos personales.
pub fn user_agent_for(app_version: &str) -> String {
    format!("KindyrLauncher/{app_version} ({USER_AGENT_CONTACT})")
}

/// User-Agent por defecto (versión `DEFAULT_APP_VERSION`).
pub fn default_user_agent() -> String {
    user_agent_for(DEFAULT_APP_VERSION)
}

/// Cliente HTTP con el User-Agent indicado y los mismos tiempos de espera que las descargas.
pub fn build_http_client(user_agent: &str) -> KpResult<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(user_agent)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .redirect(redirect_policy())
        .build()
        .map_err(|e| KpError::new(ErrorCode::Unknown, "No se pudo crear el cliente HTTP").with_detail(e.to_string()))
}

impl Downloader {
    pub fn new(concurrency: usize) -> KpResult<Self> {
        let client = build_http_client(&default_user_agent())?;
        Ok(Self { client, concurrency: concurrency.max(1), retries: 3 })
    }

    /// Sustituye la versión anunciada en el User-Agent (la app la inyecta desde su versión).
    pub fn with_app_version(mut self, app_version: &str) -> KpResult<Self> {
        self.client = build_http_client(&user_agent_for(app_version))?;
        Ok(self)
    }

    pub fn with_retries(mut self, retries: u32) -> Self {
        self.retries = retries;
        self
    }

    /// Un intento de descarga. `resume` permite continuar el temporal `part` de este mismo intento previo.
    async fn attempt(
        &self,
        item: &DownloadItem,
        part: &Path,
        resume: bool,
        cancel: &CancelToken,
        progress: &mut (dyn FnMut(u64, u64) + Send),
    ) -> KpResult<u64> {
        cancel.check()?;
        let dest = &item.dest;
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .await
                    .map_err(|e| KpError::from_io("No se pudo crear el directorio", &e))?;
            }
        }

        // Sin checksum no se reanuda: sin él no hay forma de saber si el .part sigue siendo del mismo recurso.
        let mut offset = 0u64;
        if resume && item.checksum.is_some() {
            if let Ok(m) = fs::metadata(&part).await {
                offset = m.len();
            }
        }
        let mut req = self.client.get(&item.url);
        if offset > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={offset}-"));
        }
        let resp = tokio::select! {
            r = req.send() => r.map_err(|e| net_err(&item.url, e))?,
            _ = wait_cancel(cancel) => return Err(KpError::cancelled()),
        };
        let status = resp.status();
        let append = if status.as_u16() == 206 {
            offset > 0
        } else if status.as_u16() == 200 {
            false
        } else if status.as_u16() == 416 && offset > 0 {
            // El .part no encaja con el recurso remoto: empezar de cero en el reintento.
            let _ = fs::remove_file(&part).await;
            let mut e = status_err(&item.url, status);
            e.retryable = true;
            return Err(e);
        } else {
            return Err(status_err(&item.url, status));
        };
        if append {
            // El 206 tiene que empezar donde acaba el .part; si no, el archivo quedaría mezclado. Se descarta
            // el parcial y el reintento empieza de cero.
            let start = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(content_range_start);
            if start != Some(offset) {
                let _ = fs::remove_file(&part).await;
                return Err(KpError::new(ErrorCode::Network, "El servidor no reanudó la descarga como se pidió")
                    .with_detail(format!("{}: Content-Range inesperado", url_sin_query(&item.url))));
            }
        }
        if !append {
            offset = 0;
        }

        let total = item.size.unwrap_or_else(|| resp.content_length().map_or(0, |l| l + offset));
        // Tope de bytes en disco: el tamaño esperado si se conoce; si no, MAX_UNSIZED_DOWNLOAD.
        let limit = item.size.unwrap_or(MAX_UNSIZED_DOWNLOAD);
        let mut file = if append {
            fs::OpenOptions::new().append(true).open(&part).await
        } else {
            fs::File::create(&part).await
        }
        .map_err(|e| KpError::from_io("No se pudo abrir el archivo temporal", &e))?;

        let mut done = offset;
        progress(done, total);
        let mut stream = resp.bytes_stream();
        loop {
            let next = tokio::select! {
                n = stream.next() => n,
                _ = wait_cancel(cancel) => {
                    let _ = file.flush().await;
                    return Err(KpError::cancelled());
                }
            };
            match next {
                None => break,
                Some(Err(e)) => {
                    let _ = file.flush().await;
                    return Err(net_err(&item.url, e));
                }
                Some(Ok(chunk)) => {
                    if done + chunk.len() as u64 > limit {
                        drop(file);
                        let _ = fs::remove_file(&part).await;
                        return Err(match item.size {
                            Some(expected) => KpError::new(ErrorCode::HashMismatch, "Tamaño descargado incorrecto")
                                .with_detail(format!("{}: esperado {expected}, más de lo esperado", url_sin_query(&item.url))),
                            None => KpError::new(ErrorCode::Unknown, "La descarga supera el tamaño máximo permitido"),
                        });
                    }
                    file.write_all(&chunk)
                        .await
                        .map_err(|e| KpError::from_io("Error al escribir", &e))?;
                    done += chunk.len() as u64;
                    progress(done, total);
                }
            }
        }
        file.flush().await.map_err(|e| KpError::from_io("Error al escribir", &e))?;
        drop(file);

        // Verificación antes de publicar el archivo.
        let len = fs::metadata(&part)
            .await
            .map_err(|e| KpError::from_io("No se pudo leer el archivo temporal", &e))?
            .len();
        if let Some(expected) = item.size {
            if len != expected {
                let _ = fs::remove_file(&part).await;
                return Err(KpError::new(ErrorCode::HashMismatch, "Tamaño descargado incorrecto")
                    .with_detail(format!("{}: esperado {expected}, recibido {len}", url_sin_query(&item.url))));
            }
        }
        if let Some(c) = &item.checksum {
            let actual = hash_file(part, c)
                .await
                .map_err(|e| KpError::from_io("No se pudo verificar el archivo", &e))?;
            if !actual.eq_ignore_ascii_case(expected_hex(c)) {
                let _ = fs::remove_file(&part).await;
                return Err(KpError::new(ErrorCode::HashMismatch, "El hash del archivo no coincide")
                    .with_detail(format!(
                        "{}: esperado {}, obtenido {actual}",
                        url_sin_query(&item.url),
                        expected_hex(c)
                    )));
            }
        }
        cancel.check()?;
        fs::rename(&part, dest)
            .await
            .map_err(|e| KpError::from_io("No se pudo mover el archivo descargado", &e))?;
        progress(len, len.max(total));
        Ok(len)
    }

    async fn download_with_retries(
        &self,
        item: &DownloadItem,
        resume: bool,
        cancel: &CancelToken,
        progress: &mut (dyn FnMut(u64, u64) + Send),
    ) -> KpResult<u64> {
        // El `.part` canónico (reanudable entre llamadas) lo usa una sola descarga a la vez en este proceso.
        // Si ya hay otra al mismo destino, esta usa un temporal propio: no se reanuda ni se conserva.
        let claim = claim_part(&item.dest);
        let keep_partial = claim.is_some();
        let part = if keep_partial { part_path(&item.dest) } else { unique_part_path(&item.dest) };
        let mut n = 0u32;
        let result = loop {
            match self.attempt(item, &part, resume, cancel, progress).await {
                Ok(len) => break Ok(len),
                Err(e) if e.code == ErrorCode::Cancelled => break Err(e),
                Err(e) if e.retryable && n < self.retries => {
                    if let Err(c) = sleep_or_cancel(backoff(n), cancel).await {
                        break Err(c);
                    }
                    n += 1;
                }
                Err(e) => break Err(e),
            }
        };
        if result.is_err() && !keep_partial {
            let _ = fs::remove_file(&part).await;
        }
        drop(claim);
        result
    }

    pub async fn fetch_all(
        &self,
        items: Vec<DownloadItem>,
        stage: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<DownloadSummary> {
        self.fetch_all_impl(items, stage, sink, cancel, false).await
    }

    /// Como `fetch_all`, pero el avance se informa en BYTES de todo el conjunto (suave aunque haya un solo
    /// archivo grande) cuando se conoce el tamaño de todos; si falta alguno, en archivos como `fetch_all`.
    /// Pensado para instalar mods, donde casi siempre hay uno o dos archivos y la barra en archivos saltaba de 0 a 100.
    pub async fn fetch_all_bytes(
        &self,
        items: Vec<DownloadItem>,
        stage: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<DownloadSummary> {
        self.fetch_all_impl(items, stage, sink, cancel, true).await
    }

    async fn fetch_all_impl(
        &self,
        items: Vec<DownloadItem>,
        stage: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
        bytes_progress: bool,
    ) -> KpResult<DownloadSummary> {
        let total = items.len();
        sink.emit(Event::StageStarted { stage: stage.to_string() });
        // Un mismo destino repetido se descarga una sola vez; los duplicados cuentan como ya listos.
        let mut seen = std::collections::HashSet::new();
        let before = items.len();
        let items: Vec<DownloadItem> = items.into_iter().filter(|i| seen.insert(i.dest.clone())).collect();
        let duplicates = before - items.len();
        let finished = AtomicUsize::new(duplicates);
        let downloaded = AtomicUsize::new(0);
        let bytes = AtomicU64::new(0);
        // Progreso en bytes: solo si se sabe el tamaño de todos los archivos.
        let total_bytes: Option<u64> = if bytes_progress && !items.is_empty() && items.iter().all(|i| i.size.is_some_and(|s| s > 0)) {
            Some(items.iter().filter_map(|i| i.size).sum())
        } else {
            None
        };
        // Bytes ya recibidos del conjunto (con signo: un reintento empieza el archivo de cero y resta lo contado).
        let received = std::sync::atomic::AtomicI64::new(0);
        let throttle = Mutex::new(Throttle::new());
        let report = |force: bool| {
            let ready = match throttle.lock() {
                Ok(mut t) => t.ready(),
                Err(_) => true,
            };
            if force || ready {
                let (done, total, unit) = match total_bytes {
                    Some(tb) => (received.load(Ordering::Relaxed).max(0) as u64, tb, Unit::Bytes),
                    None => (finished.load(Ordering::Relaxed) as u64, total as u64, Unit::Files),
                };
                sink.emit(Event::Progress { stage: stage.to_string(), done: done.min(total), total, unit });
            }
        };

        // Token propio de este lote: al primer error (o si cancelan desde fuera) se cancelan las descargas en
        // curso y se ESPERA a que terminen. Soltarlas no basta: sus `rename`/escrituras de `tokio::fs` corren en
        // hilos bloqueantes y acaban igual, y podían recrear archivos después del rollback de quien llama.
        let inner = CancelToken::new();
        let mut results = futures_util::stream::iter(items)
            .map(|item| {
                let (finished, downloaded, bytes, report, received) = (&finished, &downloaded, &bytes, &report, &received);
                let cancel = &inner;
                async move {
                    cancel.check()?;
                    if file_matches(&item.dest, item.checksum.as_ref(), item.size).await {
                        finished.fetch_add(1, Ordering::Relaxed);
                        received.fetch_add(item.size.unwrap_or(0) as i64, Ordering::Relaxed);
                        report(false);
                        return Ok(());
                    }
                    // Bytes de este archivo contados hasta ahora (para sumar solo la diferencia al total).
                    let mut counted: i64 = 0;
                    let len = self
                        .download_with_retries(&item, false, cancel, &mut |done, _| {
                            if total_bytes.is_some() {
                                received.fetch_add(done as i64 - counted, Ordering::Relaxed);
                                counted = done as i64;
                                report(false);
                            }
                        })
                        .await?;
                    bytes.fetch_add(len, Ordering::Relaxed);
                    downloaded.fetch_add(1, Ordering::Relaxed);
                    finished.fetch_add(1, Ordering::Relaxed);
                    report(false);
                    KpResult::Ok(())
                }
            })
            .buffer_unordered(self.concurrency);

        let mut first_err: Option<KpError> = None;
        loop {
            let next = tokio::select! {
                r = results.next() => r,
                _ = wait_cancel(cancel), if !inner.is_cancelled() => {
                    inner.cancel();
                    continue;
                }
            };
            match next {
                None => break,
                Some(Ok(())) => {}
                Some(Err(e)) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                        inner.cancel();
                    }
                }
            }
        }
        drop(results);
        if let Some(e) = first_err {
            return Err(e);
        }
        cancel.check()?;
        report(true);
        sink.emit(Event::StageFinished { stage: stage.to_string() });
        let downloaded = downloaded.load(Ordering::Relaxed);
        Ok(DownloadSummary {
            total,
            downloaded,
            skipped: total - downloaded,
            bytes: bytes.load(Ordering::Relaxed),
        })
    }

    pub async fn fetch_one(
        &self,
        item: &DownloadItem,
        stage: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<()> {
        sink.emit(Event::StageStarted { stage: stage.to_string() });
        cancel.check()?;
        if !file_matches(&item.dest, item.checksum.as_ref(), item.size).await {
            let mut throttle = Throttle::new();
            let mut last = (0u64, 0u64);
            let mut progress = |done: u64, total: u64| {
                last = (done, total);
                if throttle.ready() {
                    sink.emit(Event::Progress {
                        stage: stage.to_string(),
                        done,
                        total,
                        unit: Unit::Bytes,
                    });
                }
            };
            self.download_with_retries(item, true, cancel, &mut progress).await?;
            sink.emit(Event::Progress {
                stage: stage.to_string(),
                done: last.0,
                total: last.1,
                unit: Unit::Bytes,
            });
        }
        sink.emit(Event::StageFinished { stage: stage.to_string() });
        Ok(())
    }

    /// Cuerpo completo de una petición de metadatos, con tope (`MAX_METADATA_BYTES`) y cancelable.
    async fn get_bytes(&self, url: &str, cancel: &CancelToken) -> KpResult<Vec<u8>> {
        let started = Instant::now();
        let out = self.get_bytes_inner(url, cancel).await;
        trace_http("GET", url, started, out.is_ok());
        out
    }

    async fn get_bytes_inner(&self, url: &str, cancel: &CancelToken) -> KpResult<Vec<u8>> {
        let mut n = 0u32;
        loop {
            match self.get_bytes_once(url, cancel).await {
                Err(e) if e.retryable && n < self.retries => {
                    sleep_or_cancel(backoff(n), cancel).await?;
                    n += 1;
                }
                other => return other,
            }
        }
    }

    async fn get_bytes_once(&self, url: &str, cancel: &CancelToken) -> KpResult<Vec<u8>> {
        let resp = tokio::select! {
            r = self.client.get(url).timeout(Duration::from_secs(60)).send() => r.map_err(|e| net_err(url, e))?,
            _ = wait_cancel(cancel) => return Err(KpError::cancelled()),
        };
        if !resp.status().is_success() {
            return Err(status_err(url, resp.status()));
        }
        if resp.content_length().is_some_and(|l| l > MAX_METADATA_BYTES) {
            return Err(too_big(url));
        }
        let mut body = Vec::new();
        let mut stream = resp.bytes_stream();
        loop {
            let next = tokio::select! {
                n = stream.next() => n,
                _ = wait_cancel(cancel) => return Err(KpError::cancelled()),
            };
            match next {
                None => return Ok(body),
                Some(Err(e)) => return Err(net_err(url, e)),
                Some(Ok(chunk)) => {
                    if body.len() as u64 + chunk.len() as u64 > MAX_METADATA_BYTES {
                        return Err(too_big(url));
                    }
                    body.extend_from_slice(&chunk);
                }
            }
        }
    }

    /// Una petición de texto pequeño. `Ok(None)` si el servidor responde 404.
    /// Una petición de texto pequeño. Los estados de `missing` (404 y, en checksums, 501) dan `Ok(None)`.
    async fn get_text_once_with(
        &self,
        url: &str,
        cancel: &CancelToken,
        missing: &[reqwest::StatusCode],
    ) -> KpResult<Option<String>> {
        let resp = tokio::select! {
            r = self.client.get(url).timeout(Duration::from_secs(60)).send() => r.map_err(|e| net_err(url, e))?,
            _ = wait_cancel(cancel) => return Err(KpError::cancelled()),
        };
        let status = resp.status();
        if missing.contains(&status) {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(status_err(url, status));
        }
        let text = tokio::select! {
            t = resp.text() => t.map_err(|e| net_err(url, e))?,
            _ = wait_cancel(cancel) => return Err(KpError::cancelled()),
        };
        Ok(Some(text))
    }

    /// Checksum publicado en el Maven junto al artefacto: `<url>.sha256` y, si no, `<url>.sha1`.
    /// `Ok(None)` si no se publica ninguno válido (404, 501 "HTTPS Required" de Maven Central o contenido no
    /// interpretable). `Err` solo ante fallos de red o HTTP, tras los reintentos de `retries`.
    pub async fn published_checksum(&self, artifact_url: &str, cancel: &CancelToken) -> KpResult<Option<Checksum>> {
        // 501 significa que el Maven no sirve esa URL (p. ej. http); no es un fallo de la instalación.
        let missing = [reqwest::StatusCode::NOT_FOUND, reqwest::StatusCode::NOT_IMPLEMENTED];
        for (ext, is256) in [("sha256", true), ("sha1", false)] {
            let url = format!("{artifact_url}.{ext}");
            let mut n = 0u32;
            let text = loop {
                match self.get_text_once_with(&url, cancel, &missing).await {
                    Err(e) if e.retryable && n < self.retries => {
                        sleep_or_cancel(backoff(n), cancel).await?;
                        n += 1;
                    }
                    other => break other?,
                }
            };
            if let Some(c) = text.as_deref().and_then(|t| parse_checksum_text(t, is256)) {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }

    pub async fn fetch_json<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        cache: Option<&Path>,
    ) -> KpResult<T> {
        self.fetch_json_cancellable(url, cache, &CancelToken::new()).await
    }

    /// Como `fetch_json`, pero la espera de red y de reintentos se puede cancelar.
    pub async fn fetch_json_cancellable<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        cache: Option<&Path>,
        cancel: &CancelToken,
    ) -> KpResult<T> {
        let invalid = |what: &str, e: serde_json::Error| {
            KpError::new(ErrorCode::InvalidMetadata, format!("Respuesta inválida del servidor ({what})"))
                .with_detail(format!("{}: {e}", url_sin_query(url)))
        };
        match self.get_bytes(url, cancel).await {
            Ok(body) => {
                let value: T = serde_json::from_slice(&body).map_err(|e| invalid("red", e))?;
                if let Some(path) = cache {
                    write_atomic(path, body).await?;
                }
                Ok(value)
            }
            Err(e) if e.code == ErrorCode::Network && e.retryable => {
                if let Some(path) = cache {
                    let small = fs::metadata(path).await.is_ok_and(|m| m.len() <= MAX_METADATA_BYTES);
                    if small {
                        if let Ok(body) = fs::read(path).await {
                            return serde_json::from_slice(&body).map_err(|e| invalid("caché", e));
                        }
                    }
                }
                let mut off = KpError::new(
                    ErrorCode::Offline,
                    "Sin conexión y sin datos guardados disponibles",
                );
                if let Some(d) = e.detail {
                    off = off.with_detail(d);
                }
                Err(off)
            }
            Err(e) => Err(e),
        }
    }
}

/// Escritura de caché atómica (temporal único, `fsync` y `rename`) fuera del hilo del ejecutor.
async fn write_atomic(path: &Path, data: Vec<u8>) -> KpResult<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| KpError::from_io("No se pudo crear el directorio de caché", &e))?;
        }
    }
    let target = path.to_path_buf();
    tokio::task::spawn_blocking(move || kp_types::atomic::atomic_write(&target, &data))
        .await
        .map_err(|e| KpError::new(ErrorCode::Io, "No se pudo guardar la caché").with_detail(e.to_string()))?
        .map_err(|e| KpError::from_io("No se pudo guardar la caché", &e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_start_parses_the_first_byte() {
        assert_eq!(content_range_start("bytes 100-199/200"), Some(100));
        assert_eq!(content_range_start(" bytes 0-9/10 "), Some(0));
        assert_eq!(content_range_start("items 1-2/3"), None);
        assert_eq!(content_range_start("bytes */200"), None);
    }

    #[test]
    fn url_sin_query_drops_query_and_fragment() {
        assert_eq!(url_sin_query("https://h/a/b.json?token=x#f"), "https://h/a/b.json");
        assert_eq!(url_sin_query("https://h/a"), "https://h/a");
    }
}
