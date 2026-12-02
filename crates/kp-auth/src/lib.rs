//! Cadena de inicio de sesión Microsoft -> Xbox Live -> XSTS -> Minecraft.
//!
//! Implementación propia del protocolo, sobre la aplicación propia de Kindyr registrada en
//! Microsoft Entra (cuentas personales, cliente público, sin client secret). Ningún token se
//! escribe en logs, errores ni salida de `Debug`.
//!
//! Referencias públicas: Minecraft Wiki, "Microsoft Authentication Scheme" (formato `d=` del
//! `RpsTicket`, endpoint `consumers` obligatorio para `XboxLive.signin`, 403 sin permiso de la
//! API de Minecraft para apps nuevas).

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use kp_types::{ErrorCode, KpError, KpResult};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use url::Url;

/// Client ID del launcher oficial de Minecraft. Kindyr nunca lo usa para iniciar sesión: solo sirve para
/// reconocer cuentas guardadas con él (versiones antiguas) y pedir que se vuelva a iniciar sesión.
pub const LEGACY_CLIENT_ID: &str = "00000000402b5328";
/// Variable de entorno que sobrescribe el client ID (pruebas).
pub const CLIENT_ID_ENV: &str = "KINDYR_MS_CLIENT_ID";

// Perfil de autenticación: aplicación propia de Kindyr en Microsoft Entra (cuentas personales, cliente
// público), aprobada por Mojang el 2026-11-25. Un único sitio: client ID, endpoints, redirect y scope.
pub const CLIENT_ID: &str = "0277993b-d083-486d-98e3-a5928e6e90c5";
/// Redirect de la plataforma "Aplicaciones móviles y de escritorio" de Azure.
pub const REDIRECT_URI: &str = "https://login.microsoftonline.com/common/oauth2/nativeclient";
const AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const SCOPE: &str = "XboxLive.signin offline_access";
// User-Agent: `kp_download::default_user_agent()`, la misma versión para todo el launcher.
const MC_RELYING_PARTY: &str = "rp://api.minecraftservices.com/";
const EXPIRY_MARGIN_MS: u64 = 5 * 60 * 1000;

/// Mensaje cuando Mojang no aprueba la app (403 en `login_with_xbox`).
pub const MSG_APP_NOT_APPROVED: &str = "Mojang rechazó el inicio de sesión de Kindyr con Microsoft. Inténtalo de nuevo más tarde; si sigue pasando, usa una cuenta offline.";
/// Mensaje cuando la cuenta se guardó con el client ID antiguo.
pub const MSG_RELOGIN: &str = "Esta cuenta se inició con el inicio de sesión anterior y no puede renovarse. Vuelve a iniciar sesión con tu cuenta de Microsoft.";

/// Client ID efectivo dado el valor de `KINDYR_MS_CLIENT_ID` (vacío o ausente -> `CLIENT_ID`).
pub fn resolve_client_id(env_value: Option<&str>) -> String {
    env_value.map(str::trim).filter(|v| !v.is_empty()).unwrap_or(CLIENT_ID).to_string()
}

/// Client ID efectivo de esta ejecución.
pub fn client_id() -> String {
    resolve_client_id(std::env::var(CLIENT_ID_ENV).ok().as_deref())
}

#[derive(Debug, Clone)]
pub struct AuthEndpoints {
    pub authorize: String,
    pub token: String,
    pub xbox_user: String,
    pub xsts: String,
    pub mc_login: String,
    pub mc_profile: String,
    pub mc_entitlements: String,
}

impl Default for AuthEndpoints {
    fn default() -> Self {
        Self {
            authorize: AUTHORIZE_URL.into(),
            token: TOKEN_URL.into(),
            xbox_user: "https://user.auth.xboxlive.com/user/authenticate".into(),
            xsts: "https://xsts.auth.xboxlive.com/xsts/authorize".into(),
            mc_login: "https://api.minecraftservices.com/authentication/login_with_xbox".into(),
            mc_profile: "https://api.minecraftservices.com/minecraft/profile".into(),
            mc_entitlements: "https://api.minecraftservices.com/entitlements/mcstore".into(),
        }
    }
}

fn enc(s: &str) -> String {
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

/// URL que debe abrir la ventana de login.
pub fn authorize_url(endpoints: &AuthEndpoints, prompt: &str) -> String {
    format!(
        "{}?client_id={}&response_type=code&redirect_uri={}&scope={}&prompt={}",
        endpoints.authorize,
        enc(&client_id()),
        enc(REDIRECT_URI),
        enc(SCOPE),
        enc(prompt)
    )
}

/// Analiza una URL de navegación. `None` si no es la de redirección.
/// Exige mismo esquema, host, puerto y ruta que el redirect (no basta con que lo contenga).
pub fn extract_code(_endpoints: &AuthEndpoints, navigated_url: &str) -> Option<KpResult<String>> {
    let nav = Url::parse(navigated_url).ok()?;
    let redirect = Url::parse(REDIRECT_URI).ok()?;
    if nav.scheme() != redirect.scheme()
        || nav.host_str() != redirect.host_str()
        || nav.port_or_known_default() != redirect.port_or_known_default()
        || nav.path() != redirect.path()
        || !nav.username().is_empty()
        || nav.password().is_some()
    {
        return None;
    }
    let mut code = None;
    let mut error = None;
    for (k, v) in nav.query_pairs() {
        match k.as_ref() {
            "error" if error.is_none() => error = Some(v.into_owned()),
            "code" if code.is_none() => code = Some(v.into_owned()),
            _ => {}
        }
    }
    if let Some(e) = error {
        let msg = if e == "access_denied" {
            "Inicio de sesión cancelado.".to_string()
        } else {
            format!("Microsoft devolvió un error de inicio de sesión ({}).", sanitize(&e))
        };
        return Some(Err(KpError::new(ErrorCode::Auth, msg)));
    }
    match code {
        Some(c) if !c.is_empty() => Some(Ok(c)),
        _ => Some(Err(KpError::new(
            ErrorCode::Auth,
            "Microsoft no devolvió un código de autorización.",
        ))),
    }
}

/// Deja solo caracteres seguros de un valor ajeno antes de mostrarlo.
fn sanitize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .take(64)
        .collect()
}

/// Cuenta con secretos. `Debug` manual que oculta los tokens.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftAccount {
    pub id: String,
    pub name: String,
    pub xuid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: u64,
    pub client_id: String,
}

impl fmt::Debug for MinecraftAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MinecraftAccount")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("xuid", &self.xuid)
            .field("access_token", &"<oculto>")
            .field("refresh_token", &"<oculto>")
            .field("expires_at", &self.expires_at)
            .field("client_id", &self.client_id)
            .finish()
    }
}

/// Vista sin secretos para enviar a la interfaz.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicAccount {
    pub id: String,
    pub name: String,
    pub xuid: String,
    pub expires_at: u64,
}

impl MinecraftAccount {
    pub fn public(&self) -> PublicAccount {
        PublicAccount {
            id: self.id.clone(),
            name: self.name.clone(),
            xuid: self.xuid.clone(),
            expires_at: self.expires_at,
        }
    }
    /// Caducada (o a punto de) con un margen de 5 minutos.
    pub fn is_expired(&self, now_ms: u64) -> bool {
        now_ms.saturating_add(EXPIRY_MARGIN_MS) >= self.expires_at
    }
    /// UUID con guiones (8-4-4-4-12). Si el id no tiene 32 caracteres se devuelve tal cual.
    pub fn uuid_dashed(&self) -> String {
        let s = &self.id;
        if s.len() != 32 || !s.is_ascii() {
            return s.clone();
        }
        format!("{}-{}-{}-{}-{}", &s[0..8], &s[8..12], &s[12..16], &s[16..20], &s[20..32])
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct AuthClient {
    http: reqwest::Client,
    endpoints: AuthEndpoints,
}

struct Reply {
    status: u16,
    json: Option<Value>,
}

impl Reply {
    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

fn invalid(step: &str) -> KpError {
    KpError::new(
        ErrorCode::InvalidMetadata,
        format!("Respuesta inesperada del servidor en el paso «{step}»."),
    )
}

fn rejected(what: &str, status: u16) -> KpError {
    KpError::new(ErrorCode::Auth, format!("{what} (HTTP {status})."))
}

fn net_err(step: &str, e: &reqwest::Error) -> KpError {
    let kind = if e.is_timeout() {
        "tiempo agotado"
    } else if e.is_connect() {
        "no se pudo conectar"
    } else {
        "error de red"
    };
    KpError::new(
        ErrorCode::Network,
        format!("No hubo conexión con Microsoft en el paso «{step}» ({kind}). Revisa tu conexión e inténtalo de nuevo."),
    )
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

impl AuthClient {
    pub fn new(endpoints: AuthEndpoints) -> KpResult<Self> {
        // Sin seguir redirecciones: los cuerpos llevan el code o el refresh token y no deben reenviarse.
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(kp_download::default_user_agent())
            .build()
            .map_err(|_| KpError::new(ErrorCode::Unknown, "No se pudo crear el cliente HTTP."))?;
        Ok(Self { http, endpoints })
    }

    /// Código de autorización -> cuenta completa.
    pub async fn login_with_code(&self, code: &str) -> KpResult<MinecraftAccount> {
        let cid = client_id();
        let body = form(&[
            ("client_id", cid.as_str()),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", REDIRECT_URI),
        ]);
        self.chain(body, None, cid).await
    }

    /// Renueva con el refresh token de Microsoft y repite la cadena.
    /// No comprueba el client ID de la cuenta; preferir `refresh_account`.
    pub async fn refresh(&self, refresh_token: &str) -> KpResult<MinecraftAccount> {
        let cid = client_id();
        let body = form(&[
            ("client_id", cid.as_str()),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ]);
        self.chain(body, Some(refresh_token), cid).await
    }

    /// Renueva una cuenta guardada. Si se guardó con otro client ID (p. ej. el launcher
    /// oficial) no hay petición de red: devuelve un error `Auth` que pide volver a iniciar sesión.
    pub async fn refresh_account(&self, account: &MinecraftAccount) -> KpResult<MinecraftAccount> {
        check_client_id(account)?;
        self.refresh(&account.refresh_token).await
    }

    async fn chain(&self, token_body: String, old_refresh: Option<&str>, cid: String) -> KpResult<MinecraftAccount> {
        // 1. Token de Microsoft.
        let step = "token de Microsoft";
        let r = self
            .send(
                step,
                self.http
                    .post(&self.endpoints.token)
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .header("Accept", "application/json")
                    .body(token_body),
            )
            .await?;
        let ok = r.ok();
        let ms = match r.json {
            Some(j) if ok => j,
            Some(j) => return Err(ms_error(&j)),
            None if ok => return Err(invalid(step)),
            None => return Err(rejected("Microsoft rechazó la autenticación", r.status)),
        };
        let ms_access = str_field(&ms, "access_token").ok_or_else(|| invalid(step))?;
        let ms_refresh = match (str_field(&ms, "refresh_token"), old_refresh) {
            (Some(n), _) => n.to_string(),
            (None, Some(old)) => old.to_string(),
            (None, None) => return Err(invalid(step)),
        };

        // 2. Xbox Live.
        let step = "Xbox Live";
        let r = self
            .send(
                step,
                self.http
                    .post(&self.endpoints.xbox_user)
                    .header("Accept", "application/json")
                    .json(&json!({
                        "Properties": {
                            "AuthMethod": "RPS",
                            "SiteName": "user.auth.xboxlive.com",
                            "RpsTicket": format!("d={ms_access}"),
                        },
                        "RelyingParty": "http://auth.xboxlive.com",
                        "TokenType": "JWT",
                    })),
            )
            .await?;
        if !r.ok() {
            return Err(rejected("Xbox Live rechazó la sesión", r.status));
        }
        let xbl = r.json.ok_or_else(|| invalid(step))?;
        let xbl_token = str_field(&xbl, "Token").ok_or_else(|| invalid(step))?;

        // 3. XSTS para Minecraft.
        let step = "XSTS";
        let r = self
            .send(
                step,
                self.http
                    .post(&self.endpoints.xsts)
                    .header("Accept", "application/json")
                    .json(&json!({
                        "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
                        "RelyingParty": MC_RELYING_PARTY,
                        "TokenType": "JWT",
                    })),
            )
            .await?;
        if let Some(xerr) = r.json.as_ref().and_then(|j| j.get("XErr")).and_then(Value::as_u64) {
            return Err(xerr_error(xerr));
        }
        if !r.ok() {
            return Err(rejected("XSTS rechazó la sesión", r.status));
        }
        let xsts = r.json.ok_or_else(|| invalid(step))?;
        let xsts_token = str_field(&xsts, "Token").ok_or_else(|| invalid(step))?;
        let uhs = xsts
            .pointer("/DisplayClaims/xui/0/uhs")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid(step))?;
        let identity = format!("XBL3.0 x={uhs};{xsts_token}");

        // 4. Login en Minecraft.
        let step = "inicio de sesión de Minecraft";
        let r = self
            .send(
                step,
                self.http
                    .post(&self.endpoints.mc_login)
                    .header("Accept", "application/json")
                    .json(&json!({ "identityToken": identity })),
            )
            .await?;
        // 403: Mojang no ha aprobado esta app (Minecraft API no autorizada para el client ID).
        if r.status == 403 {
            return Err(KpError::new(ErrorCode::Auth, MSG_APP_NOT_APPROVED));
        }
        if !r.ok() {
            return Err(rejected("Minecraft rechazó el inicio de sesión", r.status));
        }
        let mc = r.json.ok_or_else(|| invalid(step))?;
        let mc_token = str_field(&mc, "access_token").ok_or_else(|| invalid(step))?.to_string();
        let expires_in_ms = mc
            .get("expires_in")
            .and_then(Value::as_u64)
            .filter(|n| *n > 0)
            .unwrap_or(86_400)
            .saturating_mul(1000);
        let expires_at = now_ms().saturating_add(expires_in_ms);
        let xuid = xuid_from_jwt(&mc_token)?;

        // 5. Perfil.
        let step = "perfil de Minecraft";
        let r = self
            .send(
                step,
                self.http
                    .get(&self.endpoints.mc_profile)
                    .header("Accept", "application/json")
                    .header("Authorization", format!("Bearer {mc_token}")),
            )
            .await?;
        if r.status == 404 {
            return Err(self.no_java_error(&mc_token).await);
        }
        if !r.ok() {
            return Err(rejected("No se pudo obtener el perfil de Minecraft", r.status));
        }
        let profile = r.json.ok_or_else(|| invalid(step))?;
        let id = str_field(&profile, "id").ok_or_else(|| invalid(step))?;
        let name = str_field(&profile, "name").ok_or_else(|| invalid(step))?;

        Ok(MinecraftAccount {
            id: id.to_string(),
            name: name.to_string(),
            xuid,
            access_token: mc_token,
            refresh_token: ms_refresh,
            expires_at,
            client_id: cid,
        })
    }

    /// Perfil 404: consulta los entitlements para dar un mensaje más útil.
    async fn no_java_error(&self, mc_token: &str) -> KpError {
        let resp = self
            .send(
                "derechos de Minecraft",
                self.http
                    .get(&self.endpoints.mc_entitlements)
                    .header("Accept", "application/json")
                    .header("Authorization", format!("Bearer {mc_token}")),
            )
            .await;
        let body = resp.ok().filter(Reply::ok).and_then(|r| r.json);
        let names: Option<Vec<String>> = body
            .as_ref()
            .and_then(|j| j.get("items"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|i| i.get("name").and_then(Value::as_str))
                    .map(String::from)
                    .collect()
            });
        let msg = match names {
            Some(n) if n.is_empty() => {
                "Esta cuenta no tiene Minecraft Java (no se encontró ninguna licencia)."
            }
            Some(n) if n.iter().any(|x| x == "game_minecraft" || x == "product_minecraft") => {
                "La cuenta tiene licencia de Minecraft pero aún no tiene perfil de Java; crea el perfil en minecraft.net."
            }
            Some(_) => "Esta cuenta no tiene Minecraft Java (no hay licencia de Minecraft en la cuenta).",
            None => "Esta cuenta no tiene Minecraft Java (no se pudo comprobar la lista de licencias).",
        };
        KpError::new(ErrorCode::Auth, msg)
    }

    /// Envía la petición; red caída / 5xx / 429 -> Network. Lee el cuerpo como JSON si se puede.
    async fn send(&self, step: &str, req: reqwest::RequestBuilder) -> KpResult<Reply> {
        let resp = req.send().await.map_err(|e| net_err(step, &e))?;
        let status = resp.status().as_u16();
        if status >= 500 || status == 429 {
            return Err(KpError::new(
                ErrorCode::Network,
                format!("El servidor no está disponible en el paso «{step}» (HTTP {status})."),
            ));
        }
        let text = resp.text().await.map_err(|e| net_err(step, &e))?;
        Ok(Reply { status, json: serde_json::from_str(&text).ok() })
    }
}

/// Cuenta guardada con un client ID distinto del actual: no se puede renovar.
fn check_client_id(account: &MinecraftAccount) -> KpResult<()> {
    if account.client_id == client_id() {
        Ok(())
    } else {
        Err(KpError::new(ErrorCode::Auth, MSG_RELOGIN))
    }
}

fn form(pairs: &[(&str, &str)]) -> String {
    let mut s = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        s.append_pair(k, v);
    }
    s.finish()
}

fn ms_error(j: &Value) -> KpError {
    match j.get("error").and_then(Value::as_str) {
        Some("invalid_grant") => {
            KpError::new(ErrorCode::Auth, "La sesión caducó; inicia sesión de nuevo.")
        }
        Some(e) => KpError::new(
            ErrorCode::Auth,
            format!("Microsoft rechazó la autenticación ({}).", sanitize(e)),
        ),
        None => KpError::new(ErrorCode::Auth, "Microsoft rechazó la autenticación."),
    }
}

fn xerr_error(code: u64) -> KpError {
    let msg = match code {
        2148916233 => "La cuenta de Microsoft no tiene perfil de Xbox; crea uno en xbox.com e inténtalo de nuevo.".to_string(),
        2148916235 => "Xbox Live no está disponible en tu país o región.".to_string(),
        2148916236 | 2148916237 => "La cuenta requiere verificación de edad de un adulto en Xbox.".to_string(),
        2148916238 => "Es una cuenta de menor de edad; un adulto debe añadirla a una familia de Microsoft para poder jugar.".to_string(),
        n => format!("Xbox rechazó la sesión (código {n})."),
    };
    KpError::new(ErrorCode::Auth, msg)
}

/// El `xuid` es una reclamación del JWT del token de acceso de Minecraft.
fn xuid_from_jwt(token: &str) -> KpResult<String> {
    let step = "inicio de sesión de Minecraft";
    let payload = token.split('.').nth(1).ok_or_else(|| invalid(step))?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|_| invalid(step))?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| invalid(step))?;
    Ok(v.get("xuid").and_then(Value::as_str).unwrap_or_default().to_string())
}
