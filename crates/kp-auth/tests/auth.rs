//! Tests con un servidor HTTP local simulado (127.0.0.1, puerto 0). Sin red externa.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use kp_auth::*;
use kp_types::{ErrorCode, KpError};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MS_ACCESS: &str = "MSACCESS-secret-111";
const MS_REFRESH_NEW: &str = "MSREFRESH-rotated-222";
const MS_REFRESH_OLD: &str = "MSREFRESH-old-333";
const XBL_TOKEN: &str = "XBLTOKEN-444";
const XSTS_TOKEN: &str = "XSTSTOKEN-555";
const UHS: &str = "uhs-9876";
const XUID: &str = "2535412345678901";

fn mc_jwt() -> String {
    let b = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    format!(
        "{}.{}.firma",
        b.encode(r#"{"alg":"HS256"}"#),
        b.encode(json!({"xuid": XUID, "sub": "x"}).to_string())
    )
}

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

type Replies = Arc<Mutex<HashMap<String, (u16, String)>>>;
type Log = Arc<Mutex<Vec<Req>>>;

struct Mock {
    addr: SocketAddr,
    replies: Replies,
    log: Log,
}

impl Mock {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let replies: Replies = Default::default();
        let log: Log = Default::default();
        let (r, l) = (replies.clone(), log.clone());
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let (r, l) = (r.clone(), l.clone());
                tokio::spawn(async move {
                    let _ = serve(sock, r, l).await;
                });
            }
        });
        let m = Mock { addr, replies, log };
        m.happy();
        m
    }

    fn set(&self, path: &str, status: u16, body: impl Into<String>) {
        self.replies.lock().unwrap().insert(path.into(), (status, body.into()));
    }

    fn happy(&self) {
        self.set(
            "/token",
            200,
            json!({"access_token": MS_ACCESS, "refresh_token": MS_REFRESH_NEW, "expires_in": 3600}).to_string(),
        );
        self.set("/xbox", 200, json!({"Token": XBL_TOKEN, "DisplayClaims": {"xui": [{"uhs": UHS}]}}).to_string());
        self.set("/xsts", 200, json!({"Token": XSTS_TOKEN, "DisplayClaims": {"xui": [{"uhs": UHS}]}}).to_string());
        self.set(
            "/mc/login",
            200,
            json!({"username": "u", "access_token": mc_jwt(), "expires_in": 86400}).to_string(),
        );
        self.set(
            "/mc/profile",
            200,
            json!({"id": "069a79f444e94726a5befca90e38aaf5", "name": "Notch"}).to_string(),
        );
        self.set("/mc/entitlements", 200, json!({"items": []}).to_string());
    }

    fn endpoints(&self) -> AuthEndpoints {
        let b = format!("http://{}", self.addr);
        AuthEndpoints {
            authorize: format!("{b}/authorize"),
            token: format!("{b}/token"),
            xbox_user: format!("{b}/xbox"),
            xsts: format!("{b}/xsts"),
            mc_login: format!("{b}/mc/login"),
            mc_profile: format!("{b}/mc/profile"),
            mc_entitlements: format!("{b}/mc/entitlements"),
        }
    }

    fn client(&self) -> AuthClient {
        AuthClient::new(self.endpoints()).unwrap()
    }

    fn reqs(&self) -> Vec<Req> {
        self.log.lock().unwrap().clone()
    }

    fn req(&self, path: &str) -> Req {
        self.reqs().into_iter().find(|r| r.path == path).unwrap_or_else(|| panic!("sin petición a {path}"))
    }
}

async fn serve(mut sock: TcpStream, replies: Replies, log: Log) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let head_end = loop {
        let n = sock.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("").to_string();
    let path = first.next().unwrap_or("").to_string();
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    while buf.len() < head_end + len {
        let n = sock.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body = String::from_utf8_lossy(&buf[head_end..]).to_string();
    log.lock().unwrap().push(Req { method, path: path.clone(), headers, body });
    let (status, body) = replies.lock().unwrap().get(&path).cloned().unwrap_or((404, "{}".into()));
    let resp = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    sock.write_all(resp.as_bytes()).await?;
    sock.shutdown().await
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

fn all_secrets() -> Vec<String> {
    vec![MS_ACCESS.into(), MS_REFRESH_NEW.into(), MS_REFRESH_OLD.into(), XBL_TOKEN.into(), XSTS_TOKEN.into(), mc_jwt()]
}

fn assert_no_secrets(e: &KpError) {
    let text = format!("{e} {e:?}");
    for s in all_secrets() {
        assert!(!text.contains(&s), "el error filtra un secreto: {text}");
    }
}

fn err_of(r: Result<MinecraftAccount, KpError>) -> KpError {
    let e = r.expect_err("se esperaba error");
    assert_no_secrets(&e);
    e
}

// ------------------------------------------------------------ URL y código

#[test]
fn perfil_propio_url_de_autorizacion() {
    assert_eq!(CLIENT_ID, "0277993b-d083-486d-98e3-a5928e6e90c5");
    assert_eq!(REDIRECT_URI, "https://login.microsoftonline.com/common/oauth2/nativeclient");
    assert_eq!(AuthEndpoints::default().token, "https://login.microsoftonline.com/consumers/oauth2/v2.0/token");
}

#[test]
fn authorize_url_nuevo_cliente_endpoint_y_redireccion() {
    let u = authorize_url(&AuthEndpoints::default(), "select_account");
    assert!(u.starts_with("https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?"));
    assert!(!u.contains(LEGACY_CLIENT_ID));
    assert!(u.contains("response_type=code"));
    assert!(u.contains("redirect_uri=https%3A%2F%2Flogin%2Emicrosoftonline%2Ecom%2Fcommon%2Foauth2%2Fnativeclient"));
    assert!(u.contains("scope=XboxLive%2Esignin%20offline%5Faccess"));
    assert!(u.contains("prompt=select%5Faccount"));
    // La URL se puede parsear y los valores decodificados son los esperados.
    let parsed = url::Url::parse(&u).unwrap();
    let q: HashMap<_, _> = parsed.query_pairs().into_owned().collect();
    assert_eq!(q["client_id"], client_id());
    assert_eq!(q["redirect_uri"], "https://login.microsoftonline.com/common/oauth2/nativeclient");
    assert_eq!(q["scope"], "XboxLive.signin offline_access");
    assert_eq!(q["prompt"], "select_account");
}

#[test]
fn client_id_por_defecto_y_sobrescritura() {
    assert_eq!(resolve_client_id(None), CLIENT_ID);
    assert_eq!(resolve_client_id(Some("")), CLIENT_ID);
    assert_eq!(resolve_client_id(Some("   ")), CLIENT_ID);
    assert_eq!(resolve_client_id(Some(" mi-id-de-prueba ")), "mi-id-de-prueba");
}

#[test]
fn client_id_por_defecto_no_es_el_oficial() {
    assert_eq!(resolve_client_id(None), "0277993b-d083-486d-98e3-a5928e6e90c5");
    assert_ne!(CLIENT_ID, LEGACY_CLIENT_ID);
    assert_ne!(resolve_client_id(None), LEGACY_CLIENT_ID);
}

#[test]
fn extract_code_casos() {
    let ep = AuthEndpoints::default();
    assert!(extract_code(&ep, "https://example.com/?code=abc").is_none());
    assert!(extract_code(&ep, "no es una url").is_none());
    assert!(extract_code(&ep, "https://login.live.com/oauth20_authorize.srf?code=abc").is_none());
    assert!(extract_code(&ep, "http://login.live.com/oauth20_desktop.srf?code=abc").is_none());
    assert!(extract_code(&ep, "https://login.live.com.evil.example/oauth20_desktop.srf?code=abc").is_none());
    assert!(extract_code(&ep, "https://login.live.com@evil.example/oauth20_desktop.srf?code=abc").is_none());
    assert!(extract_code(
        &ep,
        "https://evil.example/?x=https://login.microsoftonline.com/common/oauth2/nativeclient?code=abc"
    )
    .is_none());

    let ok = extract_code(&ep, &format!("{REDIRECT_URI}?code=M.C5_abc-1&lc=3082")).unwrap();
    assert_eq!(ok.unwrap(), "M.C5_abc-1");

    let denied = extract_code(&ep, &format!("{REDIRECT_URI}?error=access_denied&error_description=x")).unwrap();
    let e = denied.unwrap_err();
    assert_eq!(e.code, ErrorCode::Auth);

    let sin = extract_code(&ep, &format!("{REDIRECT_URI}?lc=3082")).unwrap().unwrap_err();
    assert_eq!(sin.code, ErrorCode::Auth);
    let vacio = extract_code(&ep, &format!("{REDIRECT_URI}?code=")).unwrap().unwrap_err();
    assert_eq!(vacio.code, ErrorCode::Auth);
}

// ------------------------------------------------------------ cuenta

fn sample_account() -> MinecraftAccount {
    MinecraftAccount {
        id: "069a79f444e94726a5befca90e38aaf5".into(),
        name: "Notch".into(),
        xuid: "1".into(),
        access_token: "ACC-SECRET".into(),
        refresh_token: "REF-SECRET".into(),
        expires_at: 1_000_000,
        client_id: client_id(),
    }
}

#[test]
fn cuenta_utilidades() {
    let a = sample_account();
    assert_eq!(a.uuid_dashed(), "069a79f4-44e9-4726-a5be-fca90e38aaf5");
    assert!(!a.is_expired(1_000_000 - 5 * 60 * 1000 - 1));
    assert!(a.is_expired(1_000_000 - 5 * 60 * 1000));
    assert!(a.is_expired(2_000_000));
    let p = a.public();
    assert_eq!(p, PublicAccount { id: a.id.clone(), name: "Notch".into(), xuid: "1".into(), expires_at: 1_000_000 });
    let pj = serde_json::to_string(&p).unwrap();
    assert!(pj.contains("expiresAt") && !pj.contains("SECRET"));
    let aj = serde_json::to_value(&a).unwrap();
    assert_eq!(aj["accessToken"], "ACC-SECRET");
    let back: MinecraftAccount = serde_json::from_value(aj).unwrap();
    assert_eq!(back.refresh_token, "REF-SECRET");
}

#[test]
fn debug_de_cuenta_no_filtra_tokens() {
    let a = sample_account();
    let d = format!("{a:?}");
    assert!(!d.contains("ACC-SECRET") && !d.contains("REF-SECRET"));
    assert!(d.contains("Notch"));
}

// ------------------------------------------------------------ cadena completa

#[tokio::test]
async fn login_completo_feliz() {
    let m = Mock::start().await;
    let before = now_ms();
    let acc = m.client().login_with_code("CODE-123").await.unwrap();
    let after = now_ms();

    assert_eq!(acc.id, "069a79f444e94726a5befca90e38aaf5");
    assert_eq!(acc.name, "Notch");
    assert_eq!(acc.xuid, XUID);
    assert_eq!(acc.access_token, mc_jwt());
    assert_eq!(acc.refresh_token, MS_REFRESH_NEW);
    assert_eq!(acc.client_id, client_id());
    assert!(acc.expires_at >= before + 86_400_000 && acc.expires_at <= after + 86_400_000);
    assert!(!acc.is_expired(after));

    // Token de Microsoft.
    let t = m.req("/token");
    assert_eq!(t.method, "POST");
    assert_eq!(t.headers["content-type"], "application/x-www-form-urlencoded");
    let form: HashMap<_, _> = url::form_urlencoded::parse(t.body.as_bytes()).into_owned().collect();
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "CODE-123");
    assert_eq!(form["client_id"], client_id());
    assert_eq!(form["redirect_uri"], REDIRECT_URI);

    // Xbox Live.
    let x = m.req("/xbox");
    assert!(x.headers["content-type"].starts_with("application/json"));
    let xb: Value = serde_json::from_str(&x.body).unwrap();
    assert_eq!(xb["Properties"]["AuthMethod"], "RPS");
    assert_eq!(xb["Properties"]["SiteName"], "user.auth.xboxlive.com");
    assert_eq!(xb["Properties"]["RpsTicket"], format!("d={MS_ACCESS}"));
    assert_eq!(xb["RelyingParty"], "http://auth.xboxlive.com");
    assert_eq!(xb["TokenType"], "JWT");

    // XSTS.
    let s: Value = serde_json::from_str(&m.req("/xsts").body).unwrap();
    assert_eq!(s["RelyingParty"], "rp://api.minecraftservices.com/");
    assert_eq!(s["Properties"]["SandboxId"], "RETAIL");
    assert_eq!(s["Properties"]["UserTokens"], json!([XBL_TOKEN]));
    assert_eq!(s["TokenType"], "JWT");

    // Login de Minecraft.
    let l: Value = serde_json::from_str(&m.req("/mc/login").body).unwrap();
    assert_eq!(l["identityToken"], format!("XBL3.0 x={UHS};{XSTS_TOKEN}"));

    // Perfil.
    let p = m.req("/mc/profile");
    assert_eq!(p.method, "GET");
    assert_eq!(p.headers["authorization"], format!("Bearer {}", mc_jwt()));

    // Orden de la cadena y sin consulta de entitlements en el caso feliz.
    let paths: Vec<_> = m.reqs().into_iter().map(|r| r.path).collect();
    assert_eq!(paths, ["/token", "/xbox", "/xsts", "/mc/login", "/mc/profile"]);
}

#[tokio::test]
async fn refresh_feliz_con_rotacion() {
    let m = Mock::start().await;
    let acc = m.client().refresh(MS_REFRESH_OLD).await.unwrap();
    assert_eq!(acc.refresh_token, MS_REFRESH_NEW);
    assert_ne!(acc.refresh_token, MS_REFRESH_OLD);
    let form: HashMap<_, _> =
        url::form_urlencoded::parse(m.req("/token").body.as_bytes()).into_owned().collect();
    assert_eq!(form["grant_type"], "refresh_token");
    assert_eq!(form["refresh_token"], MS_REFRESH_OLD);
    assert_eq!(form["client_id"], client_id());
    assert!(!form.contains_key("code"));
}

#[tokio::test]
async fn refresh_sin_rotacion_conserva_el_token() {
    let m = Mock::start().await;
    m.set("/token", 200, json!({"access_token": MS_ACCESS, "expires_in": 3600}).to_string());
    let acc = m.client().refresh(MS_REFRESH_OLD).await.unwrap();
    assert_eq!(acc.refresh_token, MS_REFRESH_OLD);
}

#[tokio::test]
async fn invalid_grant() {
    let m = Mock::start().await;
    m.set("/token", 400, json!({"error": "invalid_grant", "error_description": "caducado"}).to_string());
    let e = err_of(m.client().refresh(MS_REFRESH_OLD).await);
    assert_eq!(e.code, ErrorCode::Auth);
    assert!(!e.retryable);
    assert_eq!(e.message, "La sesión caducó; inicia sesión de nuevo.");
    // No debe seguir la cadena.
    assert_eq!(m.reqs().len(), 1);
}

#[tokio::test]
async fn errores_xerr() {
    let casos: [(u64, &str); 3] = [
        (2148916233, "perfil de Xbox"),
        (2148916235, "país"),
        (2148916238, "menor"),
    ];
    for (code, frag) in casos {
        let m = Mock::start().await;
        m.set("/xsts", 401, json!({"Identity": "0", "XErr": code, "Message": "", "Redirect": "https://x"}).to_string());
        let e = err_of(m.client().login_with_code("c").await);
        assert_eq!(e.code, ErrorCode::Auth, "XErr {code}");
        assert!(e.message.contains(frag), "XErr {code}: {}", e.message);
        assert!(m.reqs().iter().all(|r| r.path != "/mc/login"));
    }
    // XErr desconocido: Auth genérico con el código.
    let m = Mock::start().await;
    m.set("/xsts", 401, json!({"XErr": 2148916299u64}).to_string());
    let e = err_of(m.client().login_with_code("c").await);
    assert_eq!(e.code, ErrorCode::Auth);
    assert!(e.message.contains("2148916299"));
}

#[tokio::test]
async fn perfil_404_sin_entitlements() {
    let m = Mock::start().await;
    m.set("/mc/profile", 404, json!({"path": "/minecraft/profile", "errorType": "NOT_FOUND"}).to_string());
    let e = err_of(m.client().login_with_code("c").await);
    assert_eq!(e.code, ErrorCode::Auth);
    assert!(e.message.contains("no tiene Minecraft Java"));
    assert!(e.message.contains("ninguna licencia"));
    let ent = m.req("/mc/entitlements");
    assert_eq!(ent.headers["authorization"], format!("Bearer {}", mc_jwt()));
}

#[tokio::test]
async fn perfil_404_con_licencia() {
    let m = Mock::start().await;
    m.set("/mc/profile", 404, "{}");
    m.set("/mc/entitlements", 200, json!({"items": [{"name": "game_minecraft"}]}).to_string());
    let e = err_of(m.client().login_with_code("c").await);
    assert_eq!(e.code, ErrorCode::Auth);
    assert!(e.message.contains("crea el perfil"));
}

#[tokio::test]
async fn json_malformado_en_pasos_intermedios() {
    for (path, paso) in [
        ("/token", "token de Microsoft"),
        ("/xbox", "Xbox Live"),
        ("/xsts", "XSTS"),
        ("/mc/login", "inicio de sesión de Minecraft"),
        ("/mc/profile", "perfil de Minecraft"),
    ] {
        let m = Mock::start().await;
        m.set(path, 200, "{esto no es json");
        let e = err_of(m.client().login_with_code("c").await);
        assert_eq!(e.code, ErrorCode::InvalidMetadata, "{path}");
        assert!(e.message.contains(paso), "{path}: {}", e.message);
    }
}

#[tokio::test]
async fn campos_ausentes_son_invalid_metadata() {
    let m = Mock::start().await;
    m.set("/xsts", 200, json!({"Token": XSTS_TOKEN}).to_string());
    let e = err_of(m.client().login_with_code("c").await);
    assert_eq!(e.code, ErrorCode::InvalidMetadata);

    let m = Mock::start().await;
    m.set("/mc/login", 200, json!({"access_token": "no-es-un-jwt"}).to_string());
    let e = err_of(m.client().login_with_code("c").await);
    assert_eq!(e.code, ErrorCode::InvalidMetadata);
}

#[tokio::test]
async fn error_5xx_es_network() {
    let m = Mock::start().await;
    m.set("/xbox", 503, "{}");
    let e = err_of(m.client().login_with_code("c").await);
    assert_eq!(e.code, ErrorCode::Network);
    assert!(e.retryable);
}

#[tokio::test]
async fn servidor_apagado_es_network() {
    let m = Mock::start().await;
    let client = m.client();
    // Libera el puerto: nadie escucha ya.
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    drop(l);
    let mut ep = m.endpoints();
    ep.token = format!("http://{addr}/token");
    let c = AuthClient::new(ep).unwrap();
    let e = err_of(c.login_with_code("c").await);
    assert_eq!(e.code, ErrorCode::Network);
    assert!(e.retryable);
    drop(client);
}

#[tokio::test]
async fn debug_y_errores_no_filtran_tokens() {
    let m = Mock::start().await;
    let acc = m.client().login_with_code("c").await.unwrap();
    let d = format!("{acc:?}");
    for s in all_secrets() {
        assert!(!d.contains(&s), "Debug filtra {s}");
    }
    assert!(d.contains("Notch") && d.contains(XUID));
    // La serialización completa sí contiene los tokens (se guardará cifrada); la pública no.
    let publico = serde_json::to_string(&acc.public()).unwrap();
    for s in all_secrets() {
        assert!(!publico.contains(&s));
    }
}

// ------------------------------------------------------------ client ID nuevo, 403 y cuentas antiguas

#[tokio::test]
async fn minecraft_403_app_no_aprobada() {
    let m = Mock::start().await;
    // Cuerpo simulado: solo importa el código de estado.
    m.set("/mc/login", 403, json!({"errorMessage": "Invalid app registration"}).to_string());
    let e = err_of(m.client().login_with_code("c").await);
    assert_eq!(e.code, ErrorCode::Auth);
    assert!(!e.retryable);
    assert_eq!(e.message, MSG_APP_NOT_APPROVED);
    assert!(e.message.contains("Mojang rechazó"));
    assert!(m.reqs().iter().all(|r| r.path != "/mc/profile"));
}

#[tokio::test]
async fn cuenta_con_client_id_antiguo_pide_reautenticacion() {
    let m = Mock::start().await;
    let mut acc = sample_account();
    // Cuenta guardada con otro client ID (no es el del perfil activo).
    acc.client_id = "otro-cliente-antiguo".into();
    let e = err_of(m.client().refresh_account(&acc).await);
    assert_eq!(e.code, ErrorCode::Auth);
    assert_eq!(e.message, MSG_RELOGIN);
    assert!(m.reqs().is_empty(), "no debe enviar nada a Microsoft");
}

#[tokio::test]
async fn refresh_account_con_client_id_actual() {
    let m = Mock::start().await;
    let mut acc = sample_account();
    acc.client_id = client_id();
    acc.refresh_token = MS_REFRESH_OLD.into();
    let renewed = m.client().refresh_account(&acc).await.unwrap();
    assert_eq!(renewed.refresh_token, MS_REFRESH_NEW);
    let form: HashMap<_, _> =
        url::form_urlencoded::parse(m.req("/token").body.as_bytes()).into_owned().collect();
    assert_eq!(form["refresh_token"], MS_REFRESH_OLD);
    assert_eq!(form["client_id"], client_id());
}

#[tokio::test]
async fn user_agent_propio() {
    let m = Mock::start().await;
    m.client().login_with_code("c").await.unwrap();
    assert_eq!(
        m.req("/token").headers["user-agent"],
        "KindyrLauncher/0.3.1-beta.1 (github.com/iDontrixss/KindyrLauncher)"
    );
}
