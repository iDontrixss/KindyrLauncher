//! Instalaciones simultáneas en una misma instancia sin pisarse.
//!
//! Varias instalaciones pueden correr a la vez (cada una con sus descargas en paralelo), pero lo que decide
//! "qué falta por instalar" y lo que escribe en `mods\` y en `kindyr-content.json` tiene que ser coherente:
//! dos mods que piden la misma dependencia no deben bajarla dos veces, ni una instalación puede dejar una
//! dependencia a medias porque otra la daba por hecha.
//!
//! Cada instancia (su carpeta de juego) tiene una `InstanceGate`:
//! - `lock_resolve`: candado asíncrono que serializa la fase de resolución (leer el manifiesto, planificar y
//!   reservar). No se retiene durante las descargas.
//! - Reservas: claves (`mr:<proyecto>`, `cf:<mod>`…) de lo que una instalación en curso va a dejar instalado.
//!   Quien planifica después trata esas claves como "pendientes" (no las repite) y, al acabar las suyas,
//!   espera a que se liberen y comprueba que quedaron instaladas.
//!
//! El estado vive en memoria del proceso (como `kp_types::atomic::with_path_lock`): basta porque el launcher
//! solo admite una instancia de sí mismo por carpeta de datos.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use kp_types::{CancelToken, ErrorCode, KpError, KpResult};

/// Cada cuánto se comprueba si se liberó una reserva ajena.
const POLL: Duration = Duration::from_millis(80);
/// Tiempo máximo esperando a otra instalación (un fallo de red tarda mucho menos en soltar la reserva).
const MAX_WAIT: Duration = Duration::from_secs(20 * 60);

#[derive(Default)]
pub struct InstanceGate {
    resolve: tokio::sync::Mutex<()>,
    reserved: Mutex<HashSet<String>>,
}

static GATES: OnceLock<Mutex<HashMap<PathBuf, Arc<InstanceGate>>>> = OnceLock::new();

/// Puerta de la instancia cuya carpeta de juego es `game_dir` (una por carpeta, compartida en el proceso).
pub fn gate_for(game_dir: &Path) -> Arc<InstanceGate> {
    let key = std::fs::canonicalize(game_dir).unwrap_or_else(|_| game_dir.to_path_buf());
    let mut map = GATES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    // Poda (S7-21): las puertas que nadie usa (solo las retiene el mapa, p. ej. de instancias ya borradas) se
    // sueltan. Quien tiene una reserva o espera en una puerta posee un `Arc`, así que esas nunca se podan.
    if map.len() > 16 {
        map.retain(|_, g| Arc::strong_count(g) > 1);
    }
    map.entry(key).or_default().clone()
}

/// Claves reservadas por una instalación; se liberan al soltarla (también si falla o se cancela).
pub struct Reservation {
    gate: Arc<InstanceGate>,
    keys: Vec<String>,
}

impl Reservation {
    pub fn keys(&self) -> &[String] {
        &self.keys
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut set = self.gate.reserved.lock().unwrap_or_else(|e| e.into_inner());
        for k in &self.keys {
            set.remove(k);
        }
    }
}

impl InstanceGate {
    /// Candado de la fase de resolución. Quien lo tiene planifica y reserva sin que nadie más lo haga a la vez.
    pub async fn lock_resolve(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.resolve.lock().await
    }

    /// Claves reservadas ahora mismo por otras instalaciones.
    pub fn reserved(&self) -> HashSet<String> {
        self.reserved.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Reserva `keys` (las ya reservadas por otro se ignoran: solo se libera lo que se tomó aquí).
    /// Debe llamarse con el candado de resolución tomado.
    pub fn reserve(self: &Arc<Self>, keys: impl IntoIterator<Item = String>) -> Reservation {
        let mut set = self.reserved.lock().unwrap_or_else(|e| e.into_inner());
        let taken: Vec<String> = keys.into_iter().filter(|k| set.insert(k.clone())).collect();
        Reservation { gate: self.clone(), keys: taken }
    }

    /// Espera a poder reservar `key` (otra instalación del mismo contenido la tiene) y la reserva.
    pub async fn acquire(self: &Arc<Self>, key: String, cancel: &CancelToken) -> KpResult<Reservation> {
        let started = Instant::now();
        loop {
            cancel.check()?;
            {
                let _guard = self.resolve.lock().await;
                if !self.reserved.lock().unwrap_or_else(|e| e.into_inner()).contains(&key) {
                    return Ok(self.reserve([key]));
                }
            }
            if started.elapsed() > MAX_WAIT {
                return Err(KpError::new(ErrorCode::Unknown, "Otra instalación del mismo contenido no termina."));
            }
            tokio::time::sleep(POLL).await;
        }
    }

    /// Espera a que ninguna de `keys` (menos las de `ignore`, que son del propio llamador) siga reservada.
    pub async fn wait_released(&self, keys: &[String], ignore: &HashSet<String>, cancel: &CancelToken) -> KpResult<()> {
        let started = Instant::now();
        loop {
            cancel.check()?;
            let busy = {
                let set = self.reserved.lock().unwrap_or_else(|e| e.into_inner());
                keys.iter().any(|k| set.contains(k) && !ignore.contains(k))
            };
            if !busy {
                return Ok(());
            }
            if started.elapsed() > MAX_WAIT {
                return Err(KpError::new(ErrorCode::Unknown, "Otra instalación en esta instancia no termina."));
            }
            tokio::time::sleep(POLL).await;
        }
    }
}
