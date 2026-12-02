// Kindyr Launcher - Copyright (C) 2026 iDontrixss
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
// SPDX-License-Identifier: GPL-3.0-or-later

// Discord Rich Presence (port de discord-rpc.js de Kindyr Electron) sin dependencias externas.
// Habla con el cliente de Discord por su IPC local: tuberia \\.\pipe\discord-ipc-0..9 en Windows; en Linux y
// otros Unix es un socket de dominio Unix `discord-ipc-N` (se abre con `UnixStream`, no como archivo) en
// $XDG_RUNTIME_DIR, en las subcarpetas de Flatpak (`app/com.discordapp.Discord`) y Snap (`snap.discord`) y, de
// respaldo, en $TMPDIR y /tmp. Trama: [u32 opcode LE][u32 longitud LE][JSON].
//
// Diseno:
// - Cada SET_ACTIVITY se contesta con una trama (mismo nonce). Se escribe y se lee en la misma llamada,
//   sin hilo lector: en Windows las E/S sincronas de una tuberia se serializan y un lector bloqueado
//   impediria escribir.
// - Todo el I/O corre en spawn_blocking (los comandos son async), nunca en el hilo de la interfaz.
// - Cada intercambio con la tuberia (handshake, SET_ACTIVITY, cierre) corre ademas en un hilo propio con plazo
//   (`run_with_timeout`): si Discord no contesta, el hilo se abandona y la conexion se descarta, asi que ni el
//   candado `LINK` ni el cierre del launcher dependen de que Discord responda.
// - Sin Discord abierto o sin Client ID valido no hace nada (fail-soft). Reintento perezoso: solo al
//   pedir una actualizacion, como mucho cada RETRY_DELAY.
// - Un Client ID rechazado (ERROR 4000) no se reintenta, igual que en Electron.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kp_core::kp_types::{ErrorCode, KpError};
use kp_core::Core;
use serde_json::{json, Value};
use tauri::State;

use crate::AppState;

/// Mismo Client ID que la aplicacion Electron; se puede cambiar con la variable DISCORD_CLIENT_ID.
const DEFAULT_CLIENT_ID: &str = "1546707426550616125";
const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;
const RETRY_DELAY: Duration = Duration::from_secs(15);
/// Tope de una trama entrante; el cliente de Discord nunca manda nada tan grande en este canal.
const MAX_FRAME: u32 = 1 << 20;
/// Plazo de cada intercambio con Discord (handshake o SET_ACTIVITY).
const IO_TIMEOUT: Duration = Duration::from_secs(3);
/// Plazo del cierre: solo se escribe y no se espera respuesta.
const CLOSE_TIMEOUT: Duration = Duration::from_millis(500);
/// Espera maxima por el candado `LINK` al salir del launcher.
const SHUTDOWN_LOCK_WAIT: Duration = Duration::from_millis(1500);
/// Tramas ajenas (otro nonce, eventos) que se descartan antes de dar el intercambio por fallido.
const MAX_SKIPPED_FRAMES: usize = 64;
/// Hilos de E/S abandonados (plazo vencido) a partir de los cuales se deja de intentar conectar.
const MAX_STUCK: usize = 3;
/// Hilos de E/S abandonados que siguen bloqueados en la tuberia.
static STUCK: AtomicUsize = AtomicUsize::new(0);

/// Conexion con Discord: tuberia con nombre (un `File`) en Windows, socket de dominio Unix en el resto.
#[cfg(windows)]
type Conn = std::fs::File;
#[cfg(unix)]
type Conn = std::os::unix::net::UnixStream;

struct Link {
    /// Tuberia abierta y con handshake hecho; `None` si no hay conexion.
    pipe: Option<Conn>,
    /// El Client ID fue rechazado: no volver a intentarlo en esta sesion.
    rejected: bool,
    last_attempt: Option<Instant>,
    /// Ultima actividad enviada con exito (para no repetir la misma).
    last_key: String,
    /// Inicio de la partida para el temporizador de Discord (ms desde epoch).
    play_start: Option<u64>,
    /// Inicio de la aplicacion para el temporizador de la actividad en reposo.
    app_start: Option<u64>,
}

impl Link {
    const fn new() -> Self {
        Self { pipe: None, rejected: false, last_attempt: None, last_key: String::new(), play_start: None, app_start: None }
    }
}

static LINK: Mutex<Link> = Mutex::new(Link::new());

static NONCE: AtomicU64 = AtomicU64::new(1);

fn lock() -> std::sync::MutexGuard<'static, Link> {
    LINK.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn next_nonce() -> String {
    format!("kp-{}-{}", std::process::id(), NONCE.fetch_add(1, Ordering::Relaxed))
}

/// Client ID efectivo: DISCORD_CLIENT_ID o el de por defecto (como en Electron).
fn client_id() -> String {
    let env = std::env::var("DISCORD_CLIENT_ID").unwrap_or_default();
    let trimmed = env.trim();
    if trimmed.is_empty() {
        DEFAULT_CLIENT_ID.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Mismo criterio que Electron: 16 a 21 digitos y no el placeholder de ceros.
fn is_configured(id: &str) -> bool {
    (16..=21).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()) && id != "000000000000000000"
}

fn discord_enabled(core: &Core) -> bool {
    core.settings_get().ok().and_then(|v| v.get("discordEnabled").and_then(Value::as_bool)).unwrap_or(true)
}

#[cfg(windows)]
fn pipe_paths() -> Vec<String> {
    (0..10).map(|i| format!(r"\\.\pipe\discord-ipc-{i}")).collect()
}

#[cfg(unix)]
fn pipe_paths() -> Vec<String> {
    let runtime = std::env::var("XDG_RUNTIME_DIR").ok();
    let tmp: Vec<String> = ["TMPDIR", "TMP", "TEMP"].iter().filter_map(|v| std::env::var(v).ok()).collect();
    let tmp: Vec<&str> = tmp.iter().map(String::as_str).collect();
    unix_pipe_paths(runtime.as_deref(), &tmp)
}

/// Rutas candidatas del socket de Discord en Unix, en orden de preferencia: la carpeta de ejecucion del usuario
/// (nativo, Flatpak y Snap) y luego las carpetas temporales. Sin duplicados.
#[cfg_attr(windows, allow(dead_code))]
fn unix_pipe_paths(runtime_dir: Option<&str>, tmp_dirs: &[&str]) -> Vec<String> {
    // (carpeta, subcarpetas donde puede vivir el socket)
    let mut bases: Vec<(String, &[&str])> = Vec::new();
    let clean = |d: &str| d.trim_end_matches(['/', '\\']).to_string();
    if let Some(d) = runtime_dir.map(clean).filter(|d| !d.is_empty()) {
        bases.push((d, &["", "app/com.discordapp.Discord", "snap.discord"]));
    }
    for d in tmp_dirs.iter().map(|d| clean(d)).chain(std::iter::once("/tmp".to_string())) {
        if !d.is_empty() && !bases.iter().any(|(b, _)| *b == d) {
            bases.push((d, &[""]));
        }
    }
    let mut out: Vec<String> = Vec::new();
    for (dir, subs) in &bases {
        for sub in *subs {
            for i in 0..10 {
                let path = if sub.is_empty() { format!("{dir}/discord-ipc-{i}") } else { format!("{dir}/{sub}/discord-ipc-{i}") };
                if !out.contains(&path) {
                    out.push(path);
                }
            }
        }
    }
    out
}

/// Abre la conexion con Discord en `path`.
#[cfg(windows)]
fn open_conn(path: &str) -> io::Result<Conn> {
    std::fs::OpenOptions::new().read(true).write(true).open(path)
}

/// Un socket de dominio Unix no se abre como archivo (`open` falla con ENXIO): se conecta. Los plazos del
/// socket (mayores que `IO_TIMEOUT`) hacen que un hilo de E/S abandonado termine solo en lugar de quedar
/// bloqueado para siempre.
#[cfg(unix)]
fn open_conn(path: &str) -> io::Result<Conn> {
    let stream = Conn::connect(path)?;
    stream.set_read_timeout(Some(IO_TIMEOUT * 2))?;
    stream.set_write_timeout(Some(IO_TIMEOUT * 2))?;
    Ok(stream)
}

const PENDING: u8 = 0;
const DELIVERED: u8 = 1;
const ABANDONED: u8 = 2;

/// Ejecuta `op` sobre `pipe` en un hilo propio y espera su resultado como mucho `timeout`. Devuelve la tuberia y el
/// resultado, o `None` si vencio el plazo (el hilo queda bloqueado en la tuberia, se abandona y cuenta en `STUCK`
/// hasta que termine solo) o si el hilo fallo. En Windows las E/S sincronas de una tuberia se serializan, asi que
/// no se puede leer en un hilo y escribir en otro sobre el mismo manejador: la tuberia entera viaja al hilo.
fn run_with_timeout<P, T, F>(mut pipe: P, timeout: Duration, op: F) -> Option<(P, T)>
where
    P: Send + 'static,
    T: Send + 'static,
    F: FnOnce(&mut P) -> T + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<(P, T)>();
    let state = Arc::new(AtomicU8::new(PENDING));
    let worker_state = state.clone();
    let spawned = std::thread::Builder::new().name("kindyr-discord-io".into()).spawn(move || {
        let out = op(&mut pipe);
        let _ = tx.send((pipe, out));
        // Si el plazo ya habia vencido, este hilo estaba contado como atascado: deja de estarlo.
        if worker_state.swap(DELIVERED, Ordering::SeqCst) == ABANDONED {
            STUCK.fetch_sub(1, Ordering::SeqCst);
        }
    });
    if spawned.is_err() {
        return None;
    }
    match rx.recv_timeout(timeout) {
        Ok(done) => Some(done),
        // El hilo termino sin resultado (panico): no esta atascado.
        Err(RecvTimeoutError::Disconnected) => None,
        Err(RecvTimeoutError::Timeout) => match state.swap(ABANDONED, Ordering::SeqCst) {
            PENDING => {
                STUCK.fetch_add(1, Ordering::SeqCst);
                None
            }
            // El resultado llego justo al vencer el plazo.
            _ => rx.try_recv().ok(),
        },
    }
}

fn encode(op: u32, payload: &Value) -> Vec<u8> {
    let body = payload.to_string().into_bytes();
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// Lee una trama completa. Responde a PING con PONG y la salta.
fn read_frame(pipe: &mut Conn) -> io::Result<(u32, Value)> {
    loop {
        let mut header = [0u8; 8];
        pipe.read_exact(&mut header)?;
        let op = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        if len > MAX_FRAME {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "trama de Discord demasiado grande"));
        }
        let mut body = vec![0u8; len as usize];
        pipe.read_exact(&mut body)?;
        let value: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        if op == OP_PING {
            pipe.write_all(&encode(OP_PONG, &value))?;
            continue;
        }
        return Ok((op, value));
    }
}

/// Envia un comando y espera su respuesta (la trama con el mismo nonce). Descarta como mucho `MAX_SKIPPED_FRAMES`
/// tramas ajenas. Bloqueante: se llama siempre desde `run_with_timeout`.
fn exchange(pipe: &mut Conn, payload: &Value, nonce: &str) -> io::Result<Value> {
    pipe.write_all(&encode(OP_FRAME, payload))?;
    for _ in 0..MAX_SKIPPED_FRAMES {
        let (op, message) = read_frame(pipe)?;
        if op == OP_CLOSE {
            return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "Discord cerro la conexion"));
        }
        if op == OP_FRAME && message.get("nonce").and_then(Value::as_str) == Some(nonce) {
            return Ok(message);
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "Discord no contesto al comando"))
}

enum Handshake {
    Ready,
    Rejected,
    Failed,
}

fn handshake(pipe: &mut Conn, id: &str) -> Handshake {
    if pipe.write_all(&encode(OP_HANDSHAKE, &json!({ "v": 1, "client_id": id }))).is_err() {
        return Handshake::Failed;
    }
    // La primera trama de respuesta es READY (o un ERROR si el Client ID no sirve).
    for _ in 0..MAX_SKIPPED_FRAMES {
        match read_frame(pipe) {
            Ok((OP_FRAME, message)) => {
                if message.get("evt").and_then(Value::as_str) == Some("READY") {
                    return Handshake::Ready;
                }
                if message.get("evt").and_then(Value::as_str) == Some("ERROR") {
                    let code = message.get("data").and_then(|d| d.get("code")).and_then(Value::as_i64);
                    return if code == Some(4000) { Handshake::Rejected } else { Handshake::Failed };
                }
            }
            Ok(_) => continue,
            Err(_) => return Handshake::Failed,
        }
    }
    Handshake::Failed
}

/// Intenta conectar si hace falta. Devuelve `true` si hay conexion lista.
fn connect(link: &mut Link, id: &str) -> bool {
    if link.pipe.is_some() {
        return true;
    }
    if link.rejected {
        return false;
    }
    if let Some(at) = link.last_attempt {
        if at.elapsed() < RETRY_DELAY {
            return false;
        }
    }
    link.last_attempt = Some(Instant::now());
    for path in pipe_paths() {
        // Con varios hilos de E/S ya atascados no se abren mas tuberias: cada intento fallido deja uno colgado.
        if STUCK.load(Ordering::SeqCst) >= MAX_STUCK {
            return false;
        }
        let Ok(pipe) = open_conn(&path) else {
            continue;
        };
        let client_id = id.to_string();
        match run_with_timeout(pipe, IO_TIMEOUT, move |p| handshake(p, &client_id)) {
            Some((pipe, Handshake::Ready)) => {
                link.pipe = Some(pipe);
                link.last_key.clear();
                return true;
            }
            Some((_, Handshake::Rejected)) => {
                link.rejected = true;
                return false;
            }
            Some((_, Handshake::Failed)) => continue,
            // Sin respuesta a tiempo: no se prueban mas tuberias en esta llamada (se reintenta pasado RETRY_DELAY).
            None => return false,
        }
    }
    false
}

/// Actividad igual que buildActivity() de Electron.
fn build_activity(link: &mut Link, state: &str, info: &Value) -> Value {
    let app_start = *link.app_start.get_or_insert_with(now_ms);
    let text = |key: &str, max: usize| -> String {
        info.get(key).and_then(Value::as_str).unwrap_or("").chars().take(max).collect()
    };
    let base = json!({
        "assets": { "large_image": "kindyr_logo", "large_text": "Kindyr Launcher" },
        "instance": false
    });
    let mut activity = base.as_object().cloned().unwrap_or_default();
    match state {
        "playing" => {
            let name = match text("instanceName", 128) {
                n if n.is_empty() => "Minecraft".to_string(),
                n => n,
            };
            let version = text("version", 32);
            let loader = match text("loader", 32) {
                l if l.is_empty() => "vanilla".to_string(),
                l => l,
            };
            let start = link.play_start.unwrap_or(app_start);
            let line = if version.is_empty() { "Minecraft".to_string() } else { format!("Minecraft {version}") };
            let line = if loader != "vanilla" { format!("{line} • {loader}") } else { line };
            activity.insert("details".into(), json!(format!("Jugando {name}").chars().take(128).collect::<String>()));
            activity.insert("state".into(), json!(line));
            activity.insert("timestamps".into(), json!({ "start": start }));
        }
        "starting" => {
            let name = text("instanceName", 128);
            let start = link.play_start.unwrap_or_else(now_ms);
            activity.insert("details".into(), json!("Iniciando Minecraft..."));
            activity.insert("state".into(), json!(if name.is_empty() { "Preparando juego".to_string() } else { name }));
            activity.insert("timestamps".into(), json!({ "start": start }));
        }
        _ => {
            activity.insert("details".into(), json!("En el launcher"));
            activity.insert("state".into(), json!("Explorando instancias"));
            activity.insert("timestamps".into(), json!({ "start": app_start }));
        }
    }
    Value::Object(activity)
}

/// Envía SET_ACTIVITY (o `null` para borrarla). Si falla, la conexion se descarta.
fn send_activity(link: &mut Link, activity: Value) -> io::Result<()> {
    let nonce = next_nonce();
    let payload = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
        "nonce": nonce
    });
    let Some(pipe) = link.pipe.take() else {
        return Err(io::Error::new(io::ErrorKind::NotConnected, "sin conexion"));
    };
    // La tuberia viaja al hilo de E/S; si todo va bien vuelve, y si falla o vence el plazo la conexion se descarta.
    match run_with_timeout(pipe, IO_TIMEOUT, move |p| exchange(p, &payload, &nonce)) {
        Some((pipe, Ok(_))) => {
            link.pipe = Some(pipe);
            Ok(())
        }
        Some((_, Err(e))) => Err(e),
        None => Err(io::Error::new(io::ErrorKind::TimedOut, "Discord no contesto a tiempo")),
    }
}

/// Borra la actividad, cierra la tuberia y olvida el estado. No espera respuesta: se cierra enseguida.
fn disconnect(link: &mut Link) {
    if let Some(pipe) = link.pipe.take() {
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": Value::Null },
            "nonce": next_nonce()
        });
        let (clear, close) = (encode(OP_FRAME, &payload), encode(OP_CLOSE, &json!({})));
        // Solo escritura y con plazo corto: un cliente que no lee no debe retener el cierre. La tuberia se cierra
        // al soltarla (o al terminar el proceso si el hilo quedo bloqueado).
        let _ = run_with_timeout(pipe, CLOSE_TIMEOUT, move |p| {
            let _ = p.write_all(&clear);
            let _ = p.write_all(&close);
        });
    }
    link.last_key.clear();
    link.play_start = None;
}

fn set_activity_blocking(core: &Core, activity_state: &str, info: &Value) -> Value {
    if !discord_enabled(core) {
        return json!({ "ok": false, "reason": "disabled" });
    }
    let id = client_id();
    if !is_configured(&id) {
        return json!({ "ok": false, "reason": "unconfigured" });
    }
    let mut link = lock();
    if !connect(&mut link, &id) {
        return json!({ "ok": false, "reason": "not-connected" });
    }
    match activity_state {
        "starting" => link.play_start = Some(now_ms()),
        "playing" => {
            link.play_start.get_or_insert_with(now_ms);
        }
        _ => {
            link.play_start = None;
            link.last_key.clear();
        }
    }
    let activity = build_activity(&mut link, activity_state, info);
    let key = activity.to_string();
    if key == link.last_key {
        return json!({ "ok": true, "cached": true });
    }
    match send_activity(&mut link, activity) {
        Ok(()) => {
            link.last_key = key;
            json!({ "ok": true })
        }
        Err(_) => json!({ "ok": false, "reason": "set-activity-failed" }),
    }
}

fn internal<E: std::fmt::Display>(e: E) -> KpError {
    KpError::new(ErrorCode::Unknown, e.to_string())
}

/// Estado para la pantalla de ajustes: `{ ok, enabled, connected, configured }`. No conecta.
#[tauri::command]
pub(crate) async fn k_discord_state(state: State<'_, AppState>) -> Result<Value, KpError> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let connected = lock().pipe.is_some();
        json!({
            "ok": true,
            "enabled": discord_enabled(&core),
            "connected": connected,
            "configured": is_configured(&client_id())
        })
    })
    .await
    .map_err(internal)
}

/// Pone la actividad: `activity` = "starting" | "playing" | "idle" (cualquier otro valor = en el launcher).
#[tauri::command]
pub(crate) async fn k_discord_set_activity(state: State<'_, AppState>, activity: String, info: Option<Value>) -> Result<Value, KpError> {
    let core = state.core.clone();
    let info = info.unwrap_or(Value::Null);
    tauri::async_runtime::spawn_blocking(move || set_activity_blocking(&core, &activity, &info))
        .await
        .map_err(internal)
}

/// Quita la actividad y cierra la conexion (al desactivar Discord RPC).
#[tauri::command]
pub(crate) async fn k_discord_clear() -> Result<Value, KpError> {
    tauri::async_runtime::spawn_blocking(|| {
        disconnect(&mut lock());
        json!({ "ok": true })
    })
    .await
    .map_err(internal)
}

/// Al cerrar la aplicacion: borra la actividad y cierra la tuberia. Llamar desde el evento Exit.
pub(crate) fn shutdown() {
    shutdown_link(&LINK, SHUTDOWN_LOCK_WAIT);
}

/// Cierra la conexion de `link` esperando el candado como mucho `wait` (sin bloquear para siempre si otra llamada de
/// Discord lo retiene): el cierre del launcher y la instalacion de la actualizacion pendiente no pueden depender
/// de Discord. Devuelve `false` si no consiguio el candado a tiempo.
fn shutdown_link(link: &Mutex<Link>, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        match link.try_lock() {
            Ok(mut guard) => {
                disconnect(&mut guard);
                return true;
            }
            Err(TryLockError::Poisoned(e)) => {
                disconnect(&mut e.into_inner());
                return true;
            }
            Err(TryLockError::WouldBlock) => {
                if Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Las pruebas que miran `STUCK` (global) no pueden correr a la vez.
    static SERIE: Mutex<()> = Mutex::new(());

    #[test]
    fn un_intercambio_rapido_devuelve_la_tuberia_y_el_resultado() {
        let out = run_with_timeout(Vec::<u8>::new(), Duration::from_secs(5), |p| {
            p.push(7);
            42
        });
        let (pipe, value) = out.expect("termina a tiempo");
        assert_eq!((pipe, value), (vec![7], 42));
    }

    #[test]
    fn un_hilo_que_no_contesta_no_retiene_a_quien_espera() {
        let _serie = SERIE.lock().unwrap_or_else(|e| e.into_inner());
        let antes = STUCK.load(Ordering::SeqCst);
        let t0 = Instant::now();
        let out = run_with_timeout((), Duration::from_millis(40), |_| std::thread::sleep(Duration::from_millis(400)));
        assert!(out.is_none(), "vence el plazo");
        assert!(t0.elapsed() < Duration::from_millis(300), "la espera acaba con el plazo, no con el hilo: {:?}", t0.elapsed());
        assert!(STUCK.load(Ordering::SeqCst) > antes, "el hilo abandonado queda contado");
        // Al terminar por su cuenta deja de contar.
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(STUCK.load(Ordering::SeqCst), antes, "el hilo liberado se descuenta");
    }

    #[test]
    fn un_hilo_que_entra_en_panico_devuelve_none_sin_contar_como_atascado() {
        let _serie = SERIE.lock().unwrap_or_else(|e| e.into_inner());
        let antes = STUCK.load(Ordering::SeqCst);
        let out = run_with_timeout((), Duration::from_secs(5), |_| -> u8 { panic!("pánico simulado en la E/S") });
        assert!(out.is_none());
        assert_eq!(STUCK.load(Ordering::SeqCst), antes);
    }

    #[test]
    fn el_cierre_no_espera_para_siempre_el_candado() {
        let link = Mutex::new(Link::new());
        // Libre: cierra enseguida.
        assert!(shutdown_link(&link, Duration::from_millis(200)));
        // Retenido por otra llamada de Discord: vence el plazo y devuelve el control.
        let guard = link.lock().unwrap();
        let t0 = Instant::now();
        assert!(!shutdown_link(&link, Duration::from_millis(100)), "no consigue el candado");
        assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
        drop(guard);
        assert!(shutdown_link(&link, Duration::from_millis(200)));
    }

    #[test]
    fn el_cierre_funciona_con_el_candado_envenenado() {
        let link = Arc::new(Mutex::new(Link::new()));
        let interior = link.clone();
        let _ = std::thread::spawn(move || {
            let _g = interior.lock().unwrap();
            panic!("pánico con el candado de Discord tomado");
        })
        .join();
        assert!(shutdown_link(&link, Duration::from_millis(200)));
    }

    #[test]
    fn rutas_unix_cubren_nativo_flatpak_snap_y_temporales() {
        let rutas = unix_pipe_paths(Some("/run/user/1000/"), &["/var/tmp", "/tmp"]);
        let pos = |p: &str| rutas.iter().position(|r| r == p).unwrap_or_else(|| panic!("falta {p}"));
        assert_eq!(rutas[0], "/run/user/1000/discord-ipc-0");
        assert!(pos("/run/user/1000/discord-ipc-9") < pos("/run/user/1000/app/com.discordapp.Discord/discord-ipc-0"));
        assert!(pos("/run/user/1000/app/com.discordapp.Discord/discord-ipc-9") < pos("/run/user/1000/snap.discord/discord-ipc-0"));
        assert!(pos("/run/user/1000/snap.discord/discord-ipc-9") < pos("/var/tmp/discord-ipc-0"));
        assert!(pos("/var/tmp/discord-ipc-9") < pos("/tmp/discord-ipc-0"));
        // Sin duplicados aunque /tmp venga en TMPDIR, y /tmp siempre presente.
        assert_eq!(rutas.iter().filter(|r| r.as_str() == "/tmp/discord-ipc-3").count(), 1);
        assert_eq!(rutas.len(), 30 + 10 + 10);
        let sin_xdg = unix_pipe_paths(None, &[]);
        assert_eq!(sin_xdg.len(), 10);
        assert_eq!(sin_xdg[0], "/tmp/discord-ipc-0");
    }

    /// Servidor de Discord simulado sobre un par de sockets Unix: READY al handshake y respuesta con el nonce.
    #[cfg(unix)]
    #[test]
    fn handshake_e_intercambio_sobre_socket_unix() {
        let (mut cliente, mut servidor) = std::os::unix::net::UnixStream::pair().unwrap();
        cliente.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        servidor.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let hilo = std::thread::spawn(move || {
            let (op, hello) = read_frame(&mut servidor).unwrap();
            assert_eq!(op, OP_HANDSHAKE);
            assert_eq!(hello["client_id"], "1234567890123456");
            servidor.write_all(&encode(OP_FRAME, &json!({ "evt": "READY", "cmd": "DISPATCH" }))).unwrap();
            let (op, cmd) = read_frame(&mut servidor).unwrap();
            assert_eq!(op, OP_FRAME);
            assert_eq!(cmd["cmd"], "SET_ACTIVITY");
            let nonce = cmd["nonce"].clone();
            servidor.write_all(&encode(OP_FRAME, &json!({ "cmd": "SET_ACTIVITY", "nonce": nonce }))).unwrap();
        });
        assert!(matches!(handshake(&mut cliente, "1234567890123456"), Handshake::Ready));
        let payload = json!({ "cmd": "SET_ACTIVITY", "args": {}, "nonce": "n-1" });
        let resp = exchange(&mut cliente, &payload, "n-1");
        hilo.join().unwrap();
        assert_eq!(resp.unwrap()["cmd"], "SET_ACTIVITY");
    }

    /// Una ruta que no existe falla enseguida, sin colgarse.
    #[cfg(unix)]
    #[test]
    fn abrir_ruta_inexistente_falla_rapido() {
        let t0 = Instant::now();
        assert!(open_conn("/ruta/que/no/existe/discord-ipc-0").is_err());
        assert!(t0.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn las_tramas_se_codifican_con_opcode_y_longitud() {
        let bytes = encode(OP_FRAME, &json!({ "a": 1 }));
        assert_eq!(&bytes[..4], &OP_FRAME.to_le_bytes());
        let len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        assert_eq!(len, bytes.len() - 8);
    }
}
