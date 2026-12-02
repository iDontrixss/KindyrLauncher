//! Gestor de cuentas: une el login (kp-auth) con el almacén cifrado (kp-secrets).
//! Los tokens nunca salen de aquí hacia la interfaz: solo se exponen vistas sin secretos.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use kp_auth::{AuthClient, AuthEndpoints, MinecraftAccount, PublicAccount};
use kp_secrets::SecretStore;
use kp_types::{ErrorCode, Event, EventSink, KpError, KpResult};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default)]
struct Stored {
    accounts: Vec<MinecraftAccount>,
    active: Option<String>,
}

/// Lo que ve la interfaz de una cuenta.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    #[serde(flatten)]
    pub account: PublicAccount,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    /// Cuentas encontradas en el almacén de la versión Electron.
    pub found: usize,
    pub imported: usize,
    /// Ya existían aquí, o les faltaban datos imprescindibles.
    pub skipped: usize,
}

/// Cuenta con la que se lanza, ya resuelta: sesión online, o offline con el nombre de la cuenta activa.
#[derive(Debug, Clone)]
pub struct LaunchAccount {
    /// Sesión online válida (token renovado si hizo falta). `None` si se lanza offline.
    pub online: Option<MinecraftAccount>,
    /// Nombre con el que lanzar offline: el de la cuenta activa si se conoce; `None` si no hay cuenta.
    pub offline_name: Option<String>,
}

const RELOGIN_WARNING: &str = "Esta cuenta necesita volver a iniciar sesión: se inicia sin sesión online. Vuelve a iniciar sesión en Cuentas.";
const OFFLINE_WARNING: &str = "Sin conexión: se inicia sin sesión online; los servidores online no funcionarán.";
const UNREADABLE_WARNING: &str = "No se pudo leer el almacén de cuentas (accounts.dat): se inicia sin sesión online. El archivo no se ha borrado; revisa tus cuentas.";

pub struct AccountManager {
    store: SecretStore,
    client: AuthClient,
    endpoints: AuthEndpoints,
    /// Serializa leer-modificar-escribir del almacén.
    lock: Mutex<()>,
    /// Un candado asíncrono por cuenta: serializa las renovaciones de esa cuenta (ver `renew_once`).
    refresh_gates: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    path: PathBuf,
    /// `true` si `accounts.dat` estaba corrupto y se apartó (ver `quarantine`).
    recovered: AtomicBool,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Bloqueo tolerante al envenenamiento: un pánico previo no deja el gestor inutilizable.
fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AccountManager {
    pub fn new(root: &Path, endpoints: AuthEndpoints) -> KpResult<Self> {
        let path = root.join("accounts.dat");
        Ok(Self {
            store: SecretStore::new(path.clone()),
            client: AuthClient::new(endpoints.clone())?,
            endpoints,
            lock: Mutex::new(()),
            refresh_gates: Mutex::new(HashMap::new()),
            path,
            recovered: AtomicBool::new(false),
        })
    }

    pub fn store_path(&self) -> &Path {
        &self.path
    }

    /// `true` si el almacén estaba corrupto o no se pudo descifrar y se apartó a `accounts.dat.corrupt-<ms>`:
    /// desde entonces se trabaja con un almacén vacío. Se mantiene hasta reiniciar el gestor.
    pub fn store_recovered(&self) -> bool {
        self.recovered.load(Ordering::SeqCst)
    }

    /// Lectura sin efectos: un almacén ilegible devuelve error y el archivo no se toca.
    fn read(&self) -> KpResult<Stored> {
        Ok(self.store.load::<Stored>()?.unwrap_or_default())
    }

    /// Lectura previa a una escritura: si el almacén está corrupto (`Auth`), lo aparta y sigue con uno vacío,
    /// así el login, quitar o cambiar cuentas no quedan bloqueados. Otros errores (E/S) se devuelven tal cual.
    fn read_for_write(&self) -> KpResult<Stored> {
        match self.read() {
            Err(e) if e.code == ErrorCode::Auth => {
                self.quarantine()?;
                Ok(Stored::default())
            }
            other => other,
        }
    }

    /// Aparta `accounts.dat` a `accounts.dat.corrupt-<ms>`. No borra nada: queda para recuperarlo a mano.
    fn quarantine(&self) -> KpResult<()> {
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "accounts.dat".into());
        let dest = self.path.with_file_name(format!("{name}.corrupt-{}", now_ms()));
        match std::fs::rename(&self.path, &dest) {
            Ok(()) => {
                self.recovered.store(true, Ordering::SeqCst);
                Ok(())
            }
            // Ya no está (otro proceso lo apartó): se continúa con un almacén vacío.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(KpError::from_io("No se pudo apartar el almacén de cuentas dañado", &e)),
        }
    }

    pub fn list(&self) -> KpResult<Vec<AccountView>> {
        let stored = self.read()?;
        Ok(stored.accounts.iter().map(|a| AccountView { account: a.public(), active: stored.active.as_deref() == Some(a.id.as_str()) }).collect())
    }

    /// URL que debe abrir la ventana de inicio de sesión.
    pub fn authorize_url(&self) -> String {
        kp_auth::authorize_url(&self.endpoints, "select_account")
    }

    /// ¿Esta navegación es el final del login? Ver `kp_auth::extract_code`.
    pub fn extract_code(&self, navigated_url: &str) -> Option<KpResult<String>> {
        kp_auth::extract_code(&self.endpoints, navigated_url)
    }

    /// Completa el login con el código de autorización, guarda la cuenta y la deja activa.
    pub async fn finish_login(&self, code: &str) -> KpResult<PublicAccount> {
        let account = self.client.login_with_code(code).await?;
        let public = account.public();
        let _guard = lock_or_recover(&self.lock);
        let mut stored = self.read_for_write()?;
        stored.accounts.retain(|a| a.id != account.id);
        stored.active = Some(account.id.clone());
        stored.accounts.push(account);
        self.store.save(&stored)?;
        Ok(public)
    }

    pub fn remove(&self, id: &str) -> KpResult<()> {
        let _guard = lock_or_recover(&self.lock);
        let mut stored = self.read_for_write()?;
        stored.accounts.retain(|a| a.id != id);
        if stored.active.as_deref() == Some(id) {
            stored.active = stored.accounts.first().map(|a| a.id.clone());
        }
        self.store.save(&stored)
    }

    pub fn set_active(&self, id: &str) -> KpResult<()> {
        let _guard = lock_or_recover(&self.lock);
        let mut stored = self.read_for_write()?;
        if !stored.accounts.iter().any(|a| a.id == id) {
            return Err(KpError::new(ErrorCode::Auth, "Esa cuenta no existe."));
        }
        stored.active = Some(id.to_string());
        self.store.save(&stored)
    }

    /// Devuelve la cuenta activa con un token válido, renovándolo si caducó. `None` si no hay cuenta.
    pub async fn fresh_active(&self) -> KpResult<Option<MinecraftAccount>> {
        let active = {
            let stored = self.read()?;
            match stored.active {
                Some(id) => id,
                None => return Ok(None),
            }
        };
        self.renew_once(&active).await
    }

    /// Candado asíncrono de una cuenta. Dentro de un proceso, dos renovaciones simultáneas de la misma
    /// cuenta usarían el mismo refresh token; si Microsoft lo rota, una de las dos falla o pisa a la otra.
    fn refresh_gate(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut gates = lock_or_recover(&self.refresh_gates);
        gates.entry(id.to_string()).or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))).clone()
    }

    /// Devuelve la cuenta `id` con un token vigente. Si caducó, la renueva una sola vez: quien espera el
    /// candado vuelve a leer el almacén y, si otra tarea ya la renovó, usa ese resultado sin llamar a Microsoft.
    /// `Ok(None)` si la cuenta ya no existe. Una cuenta guardada con otro client ID devuelve `Auth` sin red
    /// (`MSG_RELOGIN`): hay que volver a iniciar sesión.
    async fn renew_once(&self, id: &str) -> KpResult<Option<MinecraftAccount>> {
        let gate = self.refresh_gate(id);
        let _turn = gate.lock().await;
        let Some(current) = self.read()?.accounts.into_iter().find(|a| a.id == id) else {
            return Ok(None);
        };
        if !current.is_expired(now_ms()) {
            return Ok(Some(current));
        }
        // La petición de red va con el candado de la cuenta, no con el del almacén.
        let renewed = self.client.refresh_account(&current).await?;
        self.save_renewed(id, &renewed)?;
        Ok(Some(renewed))
    }

    /// Sustituye la cuenta renovada en el almacén. Solo toca la entrada que sigue existiendo: si el usuario
    /// la quitó mientras se renovaba, no la vuelve a añadir. La cuenta activa cambia solo si era esta.
    fn save_renewed(&self, old_id: &str, renewed: &MinecraftAccount) -> KpResult<()> {
        let _guard = lock_or_recover(&self.lock);
        let mut stored = self.read_for_write()?;
        if renewed.id != old_id {
            // Un id distinto no puede duplicar una cuenta que ya existe.
            stored.accounts.retain(|a| a.id != renewed.id);
        }
        let Some(pos) = stored.accounts.iter().position(|a| a.id == old_id) else {
            // Quitada durante la renovación: no se guarda nada.
            return Ok(());
        };
        stored.accounts[pos] = renewed.clone();
        if stored.active.as_deref() == Some(old_id) {
            stored.active = Some(renewed.id.clone());
        }
        self.store.save(&stored)
    }

    /// Cuenta con la que lanzar. Nunca bloquea un lanzamiento offline:
    /// - Sin cuenta activa: `offline_name` vacío (el usuario elige el nombre). Almacén ilegible: igual, con aviso; el archivo no se toca.
    /// - Token caducado y sin red al renovar: lanza offline con el nombre de la cuenta y avisa.
    /// - Cuenta guardada con otro client ID: no se intenta la red; lanza offline y avisa de que hay que volver a iniciar sesión.
    /// - Autorización rechazada (cuenta revocada, `invalid_grant`): devuelve el error `Auth`; hay que volver a iniciar sesión.
    /// Los avisos salen por `sink` como `Event::Log` de nivel `warn`.
    pub async fn fresh_active_for_launch(&self, sink: &dyn EventSink) -> KpResult<LaunchAccount> {
        let no_account = LaunchAccount { online: None, offline_name: None };
        let stored = match self.read() {
            Ok(s) => s,
            Err(_) => {
                sink.emit(Event::Log { level: "warn".into(), message: UNREADABLE_WARNING.into() });
                return Ok(no_account);
            }
        };
        let current = match stored.active.as_deref().and_then(|id| stored.accounts.iter().find(|a| a.id == id)) {
            Some(a) => a.clone(),
            None => return Ok(no_account),
        };
        if !current.is_expired(now_ms()) {
            return Ok(LaunchAccount { online: Some(current), offline_name: None });
        }
        // Con otro client ID la renovación nunca funcionará: no se gasta la red y se lanza offline con aviso.
        if current.client_id != kp_auth::client_id() {
            sink.emit(Event::Log { level: "warn".into(), message: RELOGIN_WARNING.into() });
            return Ok(LaunchAccount { online: None, offline_name: Some(current.name) });
        }
        match self.renew_once(&current.id).await {
            Ok(Some(renewed)) => Ok(LaunchAccount { online: Some(renewed), offline_name: None }),
            Ok(None) => Ok(no_account),
            Err(e) if e.code == ErrorCode::Network => {
                sink.emit(Event::Log { level: "warn".into(), message: OFFLINE_WARNING.into() });
                Ok(LaunchAccount { online: None, offline_name: Some(current.name) })
            }
            Err(e) => Err(e),
        }
    }

    /// Importa las cuentas guardadas por la versión Electron (archivo cifrado con safeStorage).
    /// No modifica ni borra el archivo de origen. Las cuentas que ya existen aquí no se pisan.
    pub fn import_from_electron(&self, electron_user_data: &Path) -> KpResult<ImportReport> {
        let raw = kp_secrets::read_electron_accounts(electron_user_data)?;
        let _guard = lock_or_recover(&self.lock);
        let mut stored = self.read_for_write()?;
        let mut report = ImportReport { found: raw.len(), imported: 0, skipped: 0 };
        let mut active_from_electron = None;
        for item in &raw {
            let text = |k: &str| item.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let id = { let id = text("id"); if id.is_empty() { text("uuid") } else { id } }.replace('-', "");
            let refresh_token = text("refresh_token");
            // Sin id o sin token de renovación la cuenta no sirve: habría que iniciar sesión de nuevo.
            if id.is_empty() || refresh_token.is_empty() || stored.accounts.iter().any(|a| a.id == id) {
                report.skipped += 1;
                continue;
            }
            if item.get("active").and_then(|v| v.as_bool()) == Some(true) {
                active_from_electron = Some(id.clone());
            }
            stored.accounts.push(MinecraftAccount {
                id,
                name: text("name"),
                xuid: text("xuid"),
                access_token: text("access_token"),
                refresh_token,
                expires_at: item.get("expires_at").and_then(|v| v.as_u64()).unwrap_or(0),
                client_id: { let c = text("client_id"); if c.is_empty() { kp_auth::CLIENT_ID.to_string() } else { c } },
            });
            report.imported += 1;
        }
        if stored.active.is_none() {
            stored.active = active_from_electron.or_else(|| stored.accounts.first().map(|a| a.id.clone()));
        }
        if report.imported > 0 {
            self.store.save(&stored)?;
        }
        Ok(report)
    }
}
