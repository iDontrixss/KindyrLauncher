//! Construcción de la línea de comandos (cuenta offline) y ejecución del proceso del juego.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult};
use md5::{Digest, Md5};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::time::Instant;

use crate::{GameExit, GamePaths, LaunchCommand, LaunchOptions, ResolvedVersion};

pub const LAUNCHER_NAME: &str = "KindyrPrototype";

/// Mitigaciones de Log4Shell y JNDI activas por defecto. Adaptado de HMCL
/// (`launch/DefaultLauncher.java`, líneas 137-144; proyecto HMCL, licencia GPL-3.0).
/// Van antes de los argumentos de la versión: un `-D...=false` posterior del usuario prevalece.
/// Nota: `formatMsgNoLookups` solo protege log4j >= 2.10; las versiones 1.7-1.11 necesitan otra medida.
pub const SECURITY_DEFAULT_JVM_ARGS: [&str; 4] = [
    "-Djava.rmi.server.useCodebaseOnly=true",
    "-Dcom.sun.jndi.rmi.object.trustURLCodebase=false",
    "-Dcom.sun.jndi.cosnaming.object.trustURLCodebase=false",
    "-Dlog4j2.formatMsgNoLookups=true",
];

/// Inicio de la línea JVM: memoria y mitigaciones por defecto, antes de los argumentos de la versión.
fn jvm_header<T: std::fmt::Display>(min_mb: T, max_mb: T) -> Vec<String> {
    let mut args = vec![format!("-Xms{min_mb}M"), format!("-Xmx{max_mb}M")];
    args.extend(SECURITY_DEFAULT_JVM_ARGS.iter().map(|a| a.to_string()));
    args
}

pub fn offline_uuid(username: &str) -> String {
    let mut h = Md5::new();
    h.update(format!("OfflinePlayer:{username}").as_bytes());
    let mut b: [u8; 16] = h.finalize().into();
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

fn valid_username(u: &str) -> bool {
    (3..=16).contains(&u.len()) && u.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// Sustituye `${nombre}` en una sola pasada (el valor insertado no se vuelve a evaluar). Un marcador que no
/// está en el mapa (p. ej. uno nuevo de Mojang) o sin `}` de cierre se deja como texto literal: no aborta el
/// lanzamiento.
fn substitute(arg: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = String::with_capacity(arg.len());
    let mut rest = arg;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                match vars.get(name) {
                    Some(v) => out.push_str(v),
                    None => {
                        out.push_str("${");
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn build_command(
    paths: &GamePaths,
    resolved: &ResolvedVersion,
    opts: &LaunchOptions,
) -> KpResult<LaunchCommand> {
    build_command_with_auth(paths, resolved, opts, None)
}

/// Igual que `build_command`, pero si se pasa `auth` usa esa cuenta en línea en lugar de una offline.
/// El token de acceso solo viaja en los argumentos del proceso del juego; no se registra en ningún log.
pub fn build_command_with_auth(
    paths: &GamePaths,
    resolved: &ResolvedVersion,
    opts: &LaunchOptions,
    auth: Option<&crate::OnlineAuth>,
) -> KpResult<LaunchCommand> {
    if !valid_username(&opts.username) {
        return Err(KpError::new(
            ErrorCode::InstanceInvalid,
            "Nombre de usuario inválido: use 3 a 16 caracteres entre letras, números y guion bajo",
        ));
    }
    if opts.max_memory_mb == 0 || opts.min_memory_mb > opts.max_memory_mb {
        return Err(KpError::new(
            ErrorCode::InstanceInvalid,
            "Memoria inválida: el mínimo no puede superar al máximo y el máximo debe ser mayor que 0",
        ));
    }
    let sep = if cfg!(windows) { ";" } else { ":" };
    let classpath = resolved
        .classpath
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(sep);
    let s = |p: &Path| p.to_string_lossy().into_owned();

    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("auth_player_name", opts.username.clone());
    vars.insert("version_name", resolved.id.clone());
    vars.insert("game_directory", s(&opts.game_dir));
    vars.insert("assets_root", s(&paths.assets_dir()));
    vars.insert("assets_index_name", resolved.asset_index.clone());
    match auth {
        Some(a) => {
            vars.insert("auth_uuid", a.uuid.clone());
            vars.insert("auth_access_token", a.access_token.clone());
            vars.insert("clientid", a.client_id.clone());
            vars.insert("auth_xuid", a.xuid.clone());
            vars.insert("user_type", "msa".into());
        }
        None => {
            vars.insert("auth_uuid", offline_uuid(&opts.username));
            vars.insert("auth_access_token", "0".into());
            vars.insert("clientid", String::new());
            vars.insert("auth_xuid", String::new());
            vars.insert("user_type", "legacy".into());
        }
    }
    vars.insert("version_type", resolved.version_type.clone());
    vars.insert("launcher_name", LAUNCHER_NAME.into());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").into());
    vars.insert("classpath", classpath);
    vars.insert("classpath_separator", sep.into());
    vars.insert("library_directory", s(&paths.libraries_dir()));
    vars.insert("user_properties", "{}".into());
    // Formato antiguo: `game_assets` es la carpeta virtual si el índice es `virtual`; si no, la raíz.
    // Con `map_to_resources` los assets se copian también a <game_dir>/resources.
    let mut game_assets = paths.assets_dir();
    if let Some(index) = crate::assets::read_index(paths, &resolved.asset_index)? {
        if index.is_virtual {
            crate::assets::materialize_virtual(paths, &resolved.asset_index, &index)?;
            game_assets = crate::assets::virtual_dir(paths, &resolved.asset_index);
        }
        crate::assets::materialize_resources(paths, &index, &opts.game_dir)?;
    }
    vars.insert("game_assets", s(&game_assets));
    // Natives antiguos: extracción idempotente (rápida si ya está completa).
    // Si faltan los jars no se falla aquí: `missing_files` ya los informa.
    // Si el directorio de la versión está en uso por otro juego abierto, los natives van a `natives/<id>-<huella>`
    // y es ese el que se pasa a la JVM.
    let mut natives_dir = paths.natives_dir(&resolved.id);
    if !resolved.natives.is_empty() && resolved.natives.iter().all(|n| n.jar.is_file()) {
        natives_dir = crate::natives::ensure_extracted_dir(&natives_dir, &resolved.natives)?.0;
    }
    vars.insert("natives_directory", s(&natives_dir));
    vars.insert("auth_session", "0".into());
    if let (Some(w), Some(h)) = (opts.width, opts.height) {
        vars.insert("resolution_width", w.to_string());
        vars.insert("resolution_height", h.to_string());
    }

    let sub = |a: &String| substitute(a, &vars);

    let mut args = jvm_header(opts.min_memory_mb, opts.max_memory_mb);
    for a in &resolved.jvm_args {
        args.push(sub(a));
    }
    if let Some((arg, file)) = &resolved.log_config {
        let mut v2 = vars.clone();
        v2.insert("path", s(file));
        args.push(substitute(arg, &v2));
    }
    args.push(resolved.main_class.clone());
    for a in &resolved.game_args {
        args.push(sub(a));
    }
    // Las features valen false, así que la resolución no llega por reglas: se añade a mano.
    if let (Some(w), Some(h)) = (opts.width, opts.height) {
        if !resolved.game_args.iter().any(|a| a.contains("${resolution_width}")) {
            args.extend(["--width".to_string(), w.to_string(), "--height".to_string(), h.to_string()]);
        }
    }
    Ok(LaunchCommand { program: opts.java.clone(), args, cwd: opts.game_dir.clone(), env: Vec::new() })
}

/// Archivos que faltan en disco (vacío = listo para lanzar).
pub fn missing_files(paths: &GamePaths, resolved: &ResolvedVersion) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let mut check = |p: PathBuf| {
        if !p.is_file() {
            v.push(p);
        }
    };
    check(paths.version_json(&resolved.id));
    check(paths.assets_dir().join("indexes").join(format!("{}.json", resolved.asset_index)));
    for p in &resolved.classpath {
        check(p.clone());
    }
    if !resolved.natives.is_empty() {
        for n in &resolved.natives {
            check(n.jar.clone());
        }
        let dir = paths.natives_dir(&resolved.id);
        if crate::natives::complete_dir(&dir, &resolved.natives).is_none() {
            v.push(crate::natives::marker_path(&dir));
        }
    }
    // Objetos de assets: existencia y tamaño (sin calcular hashes). Un objeto borrado o truncado dispara la
    // reparación en `prepare`; si el índice no se puede leer se marca el propio índice.
    let index_path = paths.assets_dir().join("indexes").join(format!("{}.json", resolved.asset_index));
    if index_path.is_file() {
        match crate::assets::read_index(paths, &resolved.asset_index) {
            Ok(Some(index)) => v.extend(crate::assets::missing_objects(paths, &index)),
            Ok(None) => {}
            Err(_) => v.push(index_path),
        }
    }
    v
}

// ------------------------------------------------------------------ ejecución

/// Tope por línea de la salida del juego; el resto hasta el siguiente salto de línea se descarta.
const MAX_LINE_BYTES: usize = 64 * 1024;
/// Cada cuánto se mira la cancelación mientras no llega salida (el plazo de `kill_at` es exacto).
const CANCEL_POLL: Duration = Duration::from_millis(250);

struct LineReader<R: AsyncRead + Unpin> {
    r: BufReader<R>,
    buf: Vec<u8>,
    open: bool,
    /// La línea en curso superó `MAX_LINE_BYTES`: se descartan los bytes hasta el próximo salto de línea.
    truncated: bool,
}

impl<R: AsyncRead + Unpin> LineReader<R> {
    fn new(r: R) -> Self {
        Self { r: BufReader::new(r), buf: Vec::new(), open: true, truncated: false }
    }
    /// Cancel-safe: los bytes leídos parcialmente se conservan en `buf` (`fill_buf` no pierde datos).
    async fn next(&mut self) -> Option<String> {
        loop {
            let chunk = match self.r.fill_buf().await {
                Ok(c) if !c.is_empty() => c,
                _ => {
                    self.open = false;
                    if self.buf.is_empty() {
                        return None;
                    }
                    break;
                }
            };
            let (take, found) = match chunk.iter().position(|b| *b == b'\n') {
                Some(i) => (i + 1, true),
                None => (chunk.len(), false),
            };
            let keep = take.min(MAX_LINE_BYTES.saturating_sub(self.buf.len()));
            if keep < take && !found {
                self.truncated = true;
            } else if keep < take && keep + 1 < take {
                self.truncated = true;
            }
            self.buf.extend_from_slice(&chunk[..keep]);
            self.r.consume(take);
            if found {
                break;
            }
        }
        let mut line = String::from_utf8_lossy(&self.buf).into_owned();
        self.buf.clear();
        while line.ends_with('\n') || line.ends_with('\r') {
            line.pop();
        }
        if std::mem::take(&mut self.truncated) {
            line.push_str(" [línea truncada]");
        }
        Some(line)
    }
}

pub async fn launch(
    cmd: &LaunchCommand,
    sink: &dyn EventSink,
    cancel: &CancelToken,
    stop_when: Option<&str>,
    grace: Duration,
) -> KpResult<GameExit> {
    launch_notify(cmd, sink, cancel, stop_when, grace, None).await
}

/// Como `launch`, pero avisa del PID del proceso en cuanto se crea (para registrar procesos huérfanos).
pub async fn launch_notify(
    cmd: &LaunchCommand,
    sink: &dyn EventSink,
    cancel: &CancelToken,
    stop_when: Option<&str>,
    grace: Duration,
    on_spawn: Option<&(dyn Fn(u32) + Send + Sync)>,
) -> KpResult<GameExit> {
    cancel.check()?;
    let _ = tokio::fs::create_dir_all(&cmd.cwd).await;
    let mut c = tokio::process::Command::new(&cmd.program);
    c.args(&cmd.args)
        .current_dir(&cmd.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    // Dentro de un AppImage, la JVM no hereda las variables del AppRun (LD_LIBRARY_PATH, GTK_*...): no-op
    // fuera de Linux o fuera de un AppImage.
    for (k, v) in kp_types::child_env::current_child_env_changes() {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    for (k, v) in &cmd.env {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    let mut child = c.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            KpError::new(ErrorCode::JavaMissing, "No se encontró el ejecutable de Java")
                .with_detail(format!("{}: {e}", cmd.program.display()))
        } else {
            KpError::from_io("No se pudo iniciar el proceso del juego", &e)
        }
    })?;
    if let (Some(notify), Some(pid)) = (on_spawn, child.id()) {
        notify(pid);
    }

    let mut out = LineReader::new(child.stdout.take().ok_or_else(|| KpError::new(ErrorCode::Io, "Sin stdout"))?);
    let mut err = LineReader::new(child.stderr.take().ok_or_else(|| KpError::new(ErrorCode::Io, "Sin stderr"))?);
    // `CancelToken` no tiene espera asíncrona: la cancelación se consulta cada `CANCEL_POLL`. El plazo de
    // `kill_at` (tras `stop_when`) tiene su propio `sleep_until`, así que no hace falta un temporizador rápido.
    let mut tick = tokio::time::interval(CANCEL_POLL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut lines, mut killed) = (0u64, false);
    let mut kill_at: Option<Instant> = None;

    while out.open || err.open {
        // Con la rama desactivada el futuro igualmente se construye: se le da un plazo lejano.
        let kill_deadline = kill_at.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600));
        let line = tokio::select! {
            l = out.next(), if out.open => l,
            l = err.next(), if err.open => l,
            _ = tick.tick() => {
                if cancel.is_cancelled() {
                    killed = true;
                    break;
                }
                None
            }
            _ = tokio::time::sleep_until(kill_deadline), if kill_at.is_some() => {
                killed = true;
                break;
            }
        };
        if let Some(line) = line {
            lines += 1;
            if kill_at.is_none() && stop_when.is_some_and(|t| line.contains(t)) {
                kill_at = Some(Instant::now() + grace);
            }
            sink.emit(Event::GameOutput { line });
        }
    }

    if killed {
        // No se espera a que se cierren las tuberías: un proceso hijo huérfano podría retenerlas.
        let _ = child.start_kill();
    }
    let status = child
        .wait()
        .await
        .map_err(|e| KpError::from_io("Error al esperar al proceso del juego", &e))?;
    let code = status.code();
    sink.emit(Event::GameExited { code });
    Ok(GameExit { code, lines, killed })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> HashMap<&'static str, String> {
        HashMap::from([("a", "1".to_string()), ("b", "${a}".to_string())])
    }

    #[test]
    fn substitute_reemplaza_conocidos_y_deja_literales_los_desconocidos() {
        let v = vars();
        assert_eq!(substitute("x${a}y", &v), "x1y");
        assert_eq!(substitute("${a}${a}", &v), "11");
        // Marcador nuevo de Mojang: queda tal cual y no aborta.
        assert_eq!(substitute("--nuevo ${marcador_nuevo} z", &v), "--nuevo ${marcador_nuevo} z");
        assert_eq!(substitute("-D${desconocido}=${a}", &v), "-D${desconocido}=1");
        // Sin `}` de cierre: texto literal.
        assert_eq!(substitute("abc${a", &v), "abc${a");
        assert_eq!(substitute("${", &v), "${");
        assert_eq!(substitute("sin marcadores", &v), "sin marcadores");
    }

    #[test]
    fn substitute_no_reevalua_el_valor_insertado() {
        let v = vars();
        assert_eq!(substitute("${b}", &v), "${a}");
    }

    #[tokio::test]
    async fn linea_larga_se_trunca_y_se_descarta_hasta_el_salto() {
        let mut data = vec![b'x'; MAX_LINE_BYTES * 3 + 7];
        data.push(b'\n');
        data.extend_from_slice(b"siguiente\r\n");
        data.extend_from_slice(b"ultima sin salto");
        let mut r = LineReader::new(&data[..]);
        let first = r.next().await.unwrap();
        assert!(first.ends_with(" [línea truncada]"));
        assert_eq!(first.len(), MAX_LINE_BYTES + " [línea truncada]".len());
        assert_eq!(r.next().await.as_deref(), Some("siguiente"));
        assert_eq!(r.next().await.as_deref(), Some("ultima sin salto"));
        assert_eq!(r.next().await, None);
        assert!(!r.open);
    }

    #[tokio::test]
    async fn linea_justo_en_el_tope_no_se_marca_truncada() {
        let mut data = vec![b'y'; MAX_LINE_BYTES];
        data.push(b'\n');
        let mut r = LineReader::new(&data[..]);
        let l = r.next().await.unwrap();
        assert_eq!(l.len(), MAX_LINE_BYTES);
        assert!(!l.contains("truncada"));
    }

    #[test]
    fn log4shell_defaults_come_right_after_memory_flags() {
        let h = jvm_header(512, 2048);
        assert_eq!(h[0], "-Xms512M");
        assert_eq!(h[1], "-Xmx2048M");
        for flag in SECURITY_DEFAULT_JVM_ARGS {
            assert!(h.iter().any(|a| a == flag), "falta {flag}");
        }
        assert!(h.contains(&"-Dlog4j2.formatMsgNoLookups=true".to_string()));
        assert_eq!(h.len(), 2 + SECURITY_DEFAULT_JVM_ARGS.len());
    }
}
