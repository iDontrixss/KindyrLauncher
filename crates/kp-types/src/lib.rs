//! Tipos compartidos del núcleo de Kindyr (prototipo): errores, eventos de progreso y cancelación.
//! Este crate no depende de ninguna interfaz gráfica ni de Tauri.

pub mod atomic;
pub mod child_env;

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

/// Código estable de error. La interfaz traduce el código; `message` va al log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    /// Fallo de red (DNS, conexión, timeout, HTTP 5xx). Reintentable.
    Network,
    /// Sin conexión y sin datos en caché suficientes para continuar.
    Offline,
    /// El contenido descargado no coincide con el hash o tamaño esperado.
    HashMismatch,
    /// Metadatos remotos o locales con formato inválido o campos ausentes.
    InvalidMetadata,
    /// No hay un runtime de Java que cumpla la versión requerida.
    JavaMissing,
    /// La instancia no existe o su configuración es inválida.
    InstanceInvalid,
    /// Disco lleno o sin permisos de escritura.
    Disk,
    /// Operación cancelada por el usuario.
    Cancelled,
    /// Fallo de autenticación (login cancelado, cuenta sin Xbox o sin Minecraft, token caducado).
    Auth,
    /// El proceso del juego terminó con error.
    GameCrashed,
    /// Error de E/S no clasificado.
    Io,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KpError {
    pub code: ErrorCode,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl KpError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        let retryable = matches!(code, ErrorCode::Network | ErrorCode::HashMismatch);
        Self { code, message: message.into(), retryable, detail: None }
    }
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "Operación cancelada.")
    }
    /// Clasifica un error de E/S: disco lleno o permisos pasan a `Disk`.
    pub fn from_io(context: &str, e: &std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        let code = match e.kind() {
            PermissionDenied | StorageFull | ReadOnlyFilesystem => ErrorCode::Disk,
            _ => ErrorCode::Io,
        };
        Self::new(code, format!("{context}: {e}"))
    }
}

impl fmt::Display for KpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{:?}] {}", self.code, self.message)?;
        if let Some(d) = &self.detail {
            write!(f, " ({d})")?;
        }
        Ok(())
    }
}
impl std::error::Error for KpError {}

pub type KpResult<T> = Result<T, KpError>;

/// Unidad de una barra de progreso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Bytes,
    Files,
    Steps,
}

/// Eventos que el núcleo emite hacia quien lo use (CLI, Tauri, tests).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Event {
    /// Empieza una etapa con nombre estable, p. ej. "libraries", "assets", "fabric", "launch".
    StageStarted { stage: String },
    /// Avance dentro de una etapa.
    Progress { stage: String, done: u64, total: u64, unit: Unit },
    StageFinished { stage: String },
    /// Línea informativa para el log (no para mostrar tal cual al usuario).
    Log { level: String, message: String },
    /// Línea de salida del juego.
    GameOutput { line: String },
    GameExited { code: Option<i32> },
}

/// Receptor de eventos. Debe ser barato: se llama desde tareas concurrentes.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: Event);
}

/// Receptor que descarta todo.
pub struct NullSink;
impl EventSink for NullSink {
    fn emit(&self, _event: Event) {}
}

/// Receptor que guarda los eventos en memoria (para tests).
#[derive(Default)]
pub struct MemorySink {
    pub events: Mutex<Vec<Event>>,
}
impl EventSink for MemorySink {
    fn emit(&self, event: Event) {
        // Un candado envenenado no debe tumbar los `emit` siguientes: se recupera el contenido.
        self.events.lock().unwrap_or_else(|e| e.into_inner()).push(event);
    }
}

/// Señal de cancelación cooperativa, clonable y compartible entre tareas.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    /// `true` si ambos son el mismo token (clones del mismo).
    pub fn same(&self, other: &CancelToken) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    /// Devuelve `Err(Cancelled)` si ya se pidió cancelar.
    pub fn check(&self) -> KpResult<()> {
        if self.is_cancelled() {
            Err(KpError::cancelled())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_serializes_with_stable_code() {
        let e = KpError::new(ErrorCode::HashMismatch, "x");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["code"], "HASH_MISMATCH");
        assert_eq!(v["retryable"], true);
    }

    #[test]
    fn cancel_token_is_shared_between_clones() {
        let a = CancelToken::new();
        let b = a.clone();
        assert!(b.check().is_ok());
        a.cancel();
        assert_eq!(b.check().unwrap_err().code, ErrorCode::Cancelled);
    }

    #[test]
    fn event_serializes_as_tagged_kebab_case() {
        let v = serde_json::to_value(Event::Progress { stage: "assets".into(), done: 1, total: 2, unit: Unit::Files }).unwrap();
        assert_eq!(v["type"], "progress");
        assert_eq!(v["unit"], "files");
    }
}
