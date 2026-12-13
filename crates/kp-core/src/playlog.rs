//! Historial local de partidas.
//!
//! Cada partida que llega a arrancar se guarda como una línea JSON en `<root>/stats/sessions.jsonl`: cuenta, inicio y
//! fin, instancia, versión, loader, mods activos y los mundos y servidores en los que se estuvo. No sale de este
//! equipo: el launcher no envía estos datos a ningún sitio.
//!
//! Los mundos y servidores se sacan de la salida del propio Minecraft ([`SegmentTracker`]). Un servidor no escribe
//! nada al desconectarse, así que su tiempo cuenta hasta que se abre otro mundo o servidor, o se cierra el juego.

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use kp_types::{KpError, KpResult};

use crate::Core;

const WORLD: &str = "world";
const SERVER: &str = "server";
/// Tope de mods que se guardan por partida.
const MAX_MODS: usize = 500;
/// Tope de mundos y servidores distintos dentro de una partida.
const MAX_SEGMENTS: usize = 200;
/// Margen al buscar el mundo por la fecha de su `level.dat` (el guardado final llega al cerrar).
const SAVE_SLACK_MS: u64 = 60_000;
/// Bibliotecas que casi todo pack lleva: no son "tu mod del año".
const LIBRARY_MODS: [&str; 8] = [
    "fabric api",
    "fabric-api",
    "quilted fabric api",
    "fabric language kotlin",
    "fabric-language-kotlin",
    "cloth config api",
    "cloth-config",
    "architectury",
];

/// Un tramo dentro de una partida: un mundo o un servidor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaySegment {
    /// `world` o `server`.
    pub kind: String,
    /// Nombre del mundo o dirección del servidor. Vacío si no se pudo saber.
    pub name: String,
    pub start: u64,
    pub end: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlaySession {
    /// Clave de la cuenta, como la calcula la interfaz: `ms:<uuid>` u `offline:<nombre>`.
    pub account: String,
    pub start: u64,
    pub end: u64,
    pub instance_id: String,
    pub instance_name: String,
    pub version: String,
    pub loader: String,
    pub mods: Vec<String>,
    pub segments: Vec<PlaySegment>,
}

struct OpenSegment {
    segment: PlaySegment,
    /// El juego ya lo cerró; se sigue aceptando su nombre (los mundos se guardan después de "Stopping server").
    ended: bool,
}

/// Lee la salida de Minecraft y anota en qué mundos y servidores se estuvo.
#[derive(Default)]
pub struct SegmentTracker {
    done: Vec<PlaySegment>,
    current: Option<OpenSegment>,
}

impl SegmentTracker {
    pub fn line(&mut self, line: &str, now: u64) {
        // El chat lo escriben otras personas: nunca cuenta.
        if line.contains("[CHAT]") {
            return;
        }
        if let Some(address) = server_address(line) {
            self.open(SERVER, address, now);
        } else if line.contains("Starting integrated minecraft server version") {
            self.open(WORLD, String::new(), now);
        } else if let Some(name) = saved_level_name(line) {
            if let Some(open) = self.current.as_mut() {
                if open.segment.kind == WORLD && open.segment.name.is_empty() {
                    open.segment.name = name;
                }
            }
        } else if line.contains("]: Stopping server") || line.contains("CDATA[Stopping server") {
            if let Some(open) = self.current.as_mut() {
                if open.segment.kind == WORLD && !open.ended {
                    open.segment.end = now;
                    open.ended = true;
                }
            }
        } else if line.contains("Couldn't connect to server") && self.current.as_ref().is_some_and(|o| o.segment.kind == SERVER) {
            self.current = None;
        }
    }

    pub fn finish(mut self, now: u64) -> Vec<PlaySegment> {
        self.close(now);
        self.done
    }

    fn open(&mut self, kind: &str, name: String, now: u64) {
        self.close(now);
        if self.done.len() < MAX_SEGMENTS {
            self.current = Some(OpenSegment { segment: PlaySegment { kind: kind.to_string(), name, start: now, end: now }, ended: false });
        }
    }

    fn close(&mut self, now: u64) {
        if let Some(mut open) = self.current.take() {
            if !open.ended {
                open.segment.end = now;
            }
            self.done.push(open.segment);
        }
    }
}

/// Dirección de la línea `Connecting to <host>, <puerto>` que escribe Minecraft al entrar a un servidor.
fn server_address(line: &str) -> Option<String> {
    let rest = ["]: Connecting to ", "CDATA[Connecting to "].iter().find_map(|mark| line.split_once(mark).map(|(_, r)| r))?;
    let rest = rest.split("]]>").next().unwrap_or(rest).trim_end();
    let (host, port) = rest.rsplit_once(", ")?;
    let port: u16 = port.parse().ok()?;
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']')) {
        return None;
    }
    Some(if port == 25565 { host } else { format!("{host}:{port}") })
}

/// Nombre del mundo en la línea `Saving chunks for level 'ServerLevel[Nombre]'/minecraft:overworld`.
fn saved_level_name(line: &str) -> Option<String> {
    let (_, rest) = line.split_once("Saving chunks for level '")?;
    let (name, _) = rest.rsplit_once("'/")?;
    let name = name.strip_prefix("ServerLevel[").and_then(|n| n.strip_suffix(']')).unwrap_or(name);
    let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
    (!name.trim().is_empty()).then_some(name)
}

/// Pone nombre a los mundos que se quedaron sin él (juego cerrado a la fuerza) mirando qué `level.dat` de `saves`
/// se escribió durante ese tramo.
pub fn name_worlds(segments: &mut [PlaySegment], saves: &Path) {
    if !segments.iter().any(|s| s.kind == WORLD && s.name.is_empty()) {
        return;
    }
    let Ok(entries) = fs::read_dir(saves) else {
        return;
    };
    let worlds: Vec<(String, u64)> = entries
        .flatten()
        .filter_map(|entry| {
            let modified = fs::metadata(entry.path().join("level.dat")).ok()?.modified().ok()?;
            let ms = modified.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
            Some((entry.file_name().to_string_lossy().into_owned(), ms))
        })
        .collect();
    for segment in segments.iter_mut().filter(|s| s.kind == WORLD && s.name.is_empty()) {
        let during = worlds.iter().filter(|(_, ms)| *ms >= segment.start && *ms <= segment.end.saturating_add(SAVE_SLACK_MS));
        if let Some((name, _)) = during.max_by_key(|(_, ms)| *ms) {
            segment.name = name.clone();
        }
    }
}

/// Nombre legible de un mod a partir de su archivo: `sodium-fabric-0.5.8+mc1.20.4.jar` -> `sodium`.
pub fn mod_name_from_file(file: &str) -> String {
    let stem = file.strip_suffix(".jar").unwrap_or(file);
    let bytes = stem.as_bytes();
    let starts_version = |i: usize| {
        let rest = &stem[i..];
        let rest = rest.strip_prefix("mc").or_else(|| rest.strip_prefix('v')).unwrap_or(rest);
        rest.starts_with(|c: char| c.is_ascii_digit())
    };
    let cut = (1..bytes.len()).find(|&i| matches!(bytes[i - 1], b'-' | b'_' | b'+' | b' ') && starts_version(i)).map(|i| i - 1).unwrap_or(stem.len());
    let mut name = &stem[..cut];
    for loader in ["-fabric", "-forge", "-neoforge", "-quilt", "_fabric", "_forge", "_neoforge", "_quilt"] {
        if let Some(short) = name.len().checked_sub(loader.len()).filter(|&at| at > 0 && name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(loader)) {
            name = &name[..short];
            break;
        }
    }
    name.to_string()
}

/// Mods activos de una carpeta de juego, sin contar los que se instalaron solo como dependencia.
pub fn active_mods(game_dir: &Path) -> Vec<String> {
    let manifest = kp_content::list_installed(game_dir).unwrap_or_default();
    let Ok(entries) = fs::read_dir(game_dir.join("mods")) else {
        return Vec::new();
    };
    let mut names = BTreeSet::new();
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if !file.to_ascii_lowercase().ends_with(".jar") || !entry.path().is_file() {
            continue;
        }
        let owner = manifest.iter().find(|m| m.is_mod() && m.filename == file);
        if owner.is_some_and(|m| m.required_by.is_some()) {
            continue;
        }
        let name = match owner.map(|m| m.title.trim()).filter(|t| !t.is_empty()) {
            Some(title) => title.to_string(),
            None => mod_name_from_file(&file),
        };
        if !LIBRARY_MODS.iter().any(|lib| name.eq_ignore_ascii_case(lib)) {
            names.insert(name);
        }
    }
    names.into_iter().take(MAX_MODS).collect()
}

impl Core {
    fn play_log_path(&self) -> std::path::PathBuf {
        self.root.join("stats").join("sessions.jsonl")
    }

    /// Añade una partida al historial local.
    pub fn play_record(&self, session: &PlaySession) -> KpResult<()> {
        let path = self.play_log_path();
        let fail = |e: std::io::Error| KpError::from_io("No se pudo guardar el historial de juego", &e);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(fail)?;
        }
        let mut line = serde_json::to_string(session).unwrap_or_default();
        line.push('\n');
        // Si el archivo quedó a medias (corte de luz), la partida nueva empieza en su propia línea.
        let torn = fs::read(&path).ok().is_some_and(|data| data.last().is_some_and(|&b| b != b'\n'));
        if torn {
            line.insert(0, '\n');
        }
        let mut file = fs::OpenOptions::new().create(true).append(true).open(&path).map_err(fail)?;
        file.write_all(line.as_bytes()).map_err(fail)
    }

    /// Partidas guardadas de una cuenta, de la más antigua a la más nueva. Las líneas dañadas se saltan.
    pub fn play_sessions(&self, account: &str) -> KpResult<Vec<PlaySession>> {
        let file = match fs::File::open(self.play_log_path()) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(KpError::from_io("No se pudo leer el historial de juego", &e)),
        };
        Ok(BufReader::new(file)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| serde_json::from_str::<PlaySession>(&line).ok())
            .filter(|s| s.account == account && s.end > s.start)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(lines: &[(&str, u64)], end: u64) -> Vec<(String, String, u64, u64)> {
        let mut tracker = SegmentTracker::default();
        for (line, at) in lines {
            tracker.line(line, *at);
        }
        tracker.finish(end).into_iter().map(|s| (s.kind, s.name, s.start, s.end)).collect()
    }

    fn seg(kind: &str, name: &str, start: u64, end: u64) -> (String, String, u64, u64) {
        (kind.into(), name.into(), start, end)
    }

    #[test]
    fn a_world_is_named_by_the_save_that_follows_the_stop() {
        let got = track(
            &[
                ("[12:00:00] [Server thread/INFO]: Starting integrated minecraft server version 1.21.1", 10),
                ("[12:30:00] [Server thread/INFO]: Stopping server", 50),
                ("[12:30:00] [Server thread/INFO]: Saving chunks for level 'ServerLevel[Mi mundo]'/minecraft:overworld", 55),
            ],
            90,
        );
        assert_eq!(got, vec![seg("world", "Mi mundo", 10, 50)]);
    }

    #[test]
    fn servers_end_when_something_else_opens_or_the_game_closes() {
        let got = track(
            &[
                ("[12:00:00] [Render thread/INFO]: Connecting to Mc.Hypixel.net., 25565", 10),
                ("[12:10:00] [Render thread/INFO] [minecraft/ConnectScreen]: Connecting to play.example.org, 25577", 40),
                ("[12:20:00] [Server thread/INFO]: Starting integrated minecraft server version 1.12.2", 70),
                ("[12:25:00] [Server thread/INFO]: Saving chunks for level 'Base'/Overworld", 80),
            ],
            100,
        );
        assert_eq!(got, vec![seg("server", "mc.hypixel.net", 10, 40), seg("server", "play.example.org:25577", 40, 70), seg("world", "Base", 70, 100)]);
    }

    #[test]
    fn chat_and_failed_connections_do_not_count() {
        let got = track(
            &[
                ("[12:00:00] [Render thread/INFO]: [CHAT] <x> ]: Connecting to fake.server, 25565", 1),
                ("[12:00:01] [Server Connector #1/INFO]: Connecting to database, please wait", 2),
                ("[12:00:02] [Render thread/INFO]: Connecting to down.example.org, 25565", 3),
                ("[12:00:03] [Server Connector #1/ERROR]: Couldn't connect to server", 4),
            ],
            9,
        );
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn the_xml_log_format_that_kindyr_receives_is_understood() {
        let got = track(
            &[
                ("    <log4j:Message><![CDATA[Connecting to mc.example.org, 25565]]></log4j:Message>", 1),
                ("    <log4j:Message><![CDATA[Starting integrated minecraft server version 1.20.1]]></log4j:Message>", 5),
                ("    <log4j:Message><![CDATA[Stopping server]]></log4j:Message>", 8),
                ("    <log4j:Message><![CDATA[Saving chunks for level 'ServerLevel[Base]'/minecraft:overworld]]></log4j:Message>", 9),
                ("    <log4j:Message><![CDATA[[CHAT] <x> CDATA[Connecting to fake.server, 25565]]></log4j:Message>", 9),
            ],
            12,
        );
        assert_eq!(got, vec![seg("server", "mc.example.org", 1, 5), seg("world", "Base", 5, 8)]);
    }

    #[test]
    fn mod_names_drop_versions_and_loader() {
        for (file, name) in [
            ("sodium-fabric-0.5.8+mc1.20.4.jar", "sodium"),
            ("jei-1.20.1-forge-15.2.0.27.jar", "jei"),
            ("lithium-mc1.21-0.12.7.jar", "lithium"),
            ("Create-0.5.1.jar", "Create"),
            ("OptiFine_1.8.9_HD_U_M5.jar", "OptiFine"),
            ("minimap.jar", "minimap"),
        ] {
            assert_eq!(mod_name_from_file(file), name, "{file}");
        }
    }

    #[test]
    fn active_mods_skip_disabled_and_libraries() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        for file in ["sodium-0.5.jar", "fabric-api-0.92.0+1.20.4.jar", "iris-1.7.jar.disabled", "notes.txt"] {
            fs::write(mods.join(file), b"x").unwrap();
        }
        assert_eq!(active_mods(dir.path()), vec!["sodium".to_string()]);
    }

    #[test]
    fn unnamed_worlds_take_the_save_written_during_the_segment() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Survival")).unwrap();
        fs::write(dir.path().join("Survival").join("level.dat"), b"x").unwrap();
        let now = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        let mut segments = vec![PlaySegment { kind: "world".into(), name: String::new(), start: now - 10_000, end: now + 10_000 }];
        name_worlds(&mut segments, dir.path());
        assert_eq!(segments[0].name, "Survival");
    }

    #[test]
    fn history_is_per_account_and_survives_a_torn_line() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::new(dir.path(), None, 1).unwrap();
        let session = |account: &str, start: u64| PlaySession { account: account.into(), start, end: start + 5, ..Default::default() };
        core.play_record(&session("offline:ana", 1)).unwrap();
        core.play_record(&session("offline:otro", 2)).unwrap();
        let path = dir.path().join("stats").join("sessions.jsonl");
        fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"account\":\"offl").unwrap();
        core.play_record(&session("offline:ana", 3)).unwrap();
        let starts: Vec<u64> = core.play_sessions("offline:ana").unwrap().iter().map(|s| s.start).collect();
        assert_eq!(starts, vec![1, 3]);
    }
}
