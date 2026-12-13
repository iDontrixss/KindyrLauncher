//! Qué mods ya están en la instancia, venga de donde venga: instalados por Kindyr (Modrinth o
//! CurseForge), instalados como dependencia base al crear la instancia, puestos a mano en `mods\`
//! o desactivados (`.disabled`). Sirve para no descargar una segunda copia de una dependencia.
//!
//! Identidad de un mod: se compara por varias claves y basta con que una coincida:
//! - `mr:<id>` / `cf:<id>`: proyecto en Modrinth / CurseForge (del manifiesto).
//! - `sha1:<hash>`: hash del archivo (manifiesto o jar en disco).
//! - `mid:<modId>`: id del mod dentro del jar (`fabric.mod.json`, `quilt.mod.json`, `mods.toml`).
//! Como un mismo mod tiene ids distintos en cada plataforma, `KNOWN` enlaza los ids conocidos.

use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use kp_types::KpResult;
use sha1::{Digest, Sha1};

use crate::{list_installed, InstalledMod};

/// Mods muy usados cuyos ids en cada plataforma (y el id interno del jar) son conocidos.
/// Solo se listan ids verificados; lo que no esté aquí se empareja por hash o por `modId` del jar.
pub struct Known {
    pub modrinth: &'static str,
    pub curseforge: u64,
    pub mod_id: &'static str,
}

pub const KNOWN: &[Known] = &[
    Known { modrinth: "P7dR8mSH", curseforge: 306612, mod_id: "fabric-api" },
    Known { modrinth: "AANobbMI", curseforge: 394468, mod_id: "sodium" },
    Known { modrinth: "mOgUt4GM", curseforge: 308702, mod_id: "modmenu" },
    Known { modrinth: "9s6osm5g", curseforge: 319709, mod_id: "cloth-config" },
];

const DISABLED_SUFFIX: &str = ".disabled";

/// Metadatos de un jar que importan para dependencias.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JarMeta {
    pub mod_id: Option<String>,
    pub version: Option<String>,
    /// (modId requerido, rango). `toml` indica sintaxis de `mods.toml` (Forge/NeoForge) en vez de semver de Fabric.
    pub depends: Vec<(String, String)>,
    /// (modId, rango) que este mod declara incompatibles (`breaks` de Fabric/Quilt): si el mod indicado está
    /// instalado en una versión dentro del rango, el loader se niega a arrancar. Vacío en Forge/NeoForge.
    pub breaks: Vec<(String, String)>,
    pub toml: bool,
}

/// Mod presente en la instancia.
#[derive(Debug, Clone)]
pub struct Found {
    /// Nombre base sin `.disabled` (el que usa el manifiesto).
    pub filename: String,
    /// Nombre real en disco si está desactivado.
    pub disabled_name: Option<String>,
    pub enabled: bool,
    pub mod_id: Option<String>,
    pub version: Option<String>,
    pub meta: Option<JarMeta>,
    keys: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Presence {
    pub found: Vec<Found>,
}

/// Qué hacer con un mod que ya está presente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Activo: no hace falta nada.
    Present,
    /// Desactivado y es dependencia obligatoria: reactivarlo (renombrar, sin descargar).
    Reactivate,
    /// Desactivado y lo pidió el usuario: avisar, no tocar.
    DisabledRoot,
}

impl Presence {
    /// Mejor coincidencia para cualquiera de las claves (prefiere un mod activo).
    pub fn find(&self, keys: &[String]) -> Option<&Found> {
        let mut best: Option<&Found> = None;
        for f in &self.found {
            if keys.iter().any(|k| f.keys.contains(k)) {
                if f.enabled {
                    return Some(f);
                }
                best.get_or_insert(f);
            }
        }
        best
    }

    /// Coincidencia por hash del archivo (sha1, sin distinguir mayúsculas).
    pub fn find_sha1(&self, sha1: &str) -> Option<&Found> {
        let s = sha1.trim();
        if s.is_empty() {
            return None;
        }
        self.find(&[format!("sha1:{}", s.to_ascii_lowercase())])
    }
}

pub fn outcome(found: &Found, required: bool) -> Outcome {
    match (found.enabled, required) {
        (true, _) => Outcome::Present,
        (false, true) => Outcome::Reactivate,
        (false, false) => Outcome::DisabledRoot,
    }
}

/// Claves de un proyecto de Modrinth (su id, y los ids conocidos de otras plataformas).
pub fn keys_modrinth(project_id: &str) -> Vec<String> {
    let mut keys = vec![format!("mr:{project_id}")];
    if let Some(k) = KNOWN.iter().find(|k| k.modrinth == project_id) {
        keys.push(format!("cf:{}", k.curseforge));
        keys.push(format!("mid:{}", k.mod_id));
    }
    keys
}

/// Como `keys_modrinth`, y además el slug del proyecto como id de mod (`mid:`). El slug casi siempre coincide con el
/// id del mod dentro del jar (`fabric-language-kotlin`, `sodium-extra`), así que reconoce un mod que ya está puesto
/// desde otra plataforma (CurseForge, a mano) y que no se podría emparejar por id de proyecto. No hace falta que
/// coincidan siempre: lo que no se reconoce se instala como antes y el aviso de duplicados lo señala.
pub fn keys_modrinth_slug(project_id: &str, slug: &str) -> Vec<String> {
    let mut keys = keys_modrinth(project_id);
    keys.extend(slug_mid_keys(slug));
    keys
}

/// Como `keys_curseforge`, con el slug del mod como id de mod (ver `keys_modrinth_slug`).
pub fn keys_curseforge_slug(mod_id: u64, slug: &str) -> Vec<String> {
    let mut keys = keys_curseforge(mod_id);
    keys.extend(slug_mid_keys(slug));
    keys
}

/// `mid:<slug>` y su variante con guion bajo (los ids de mod de Fabric usan `_` donde los slugs usan `-`).
fn slug_mid_keys(slug: &str) -> Vec<String> {
    let slug = slug.trim().to_ascii_lowercase();
    if slug.is_empty() || !slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Vec::new();
    }
    let mut keys = vec![format!("mid:{slug}")];
    if slug.contains('-') {
        keys.push(format!("mid:{}", slug.replace('-', "_")));
    }
    keys
}

/// Claves de un mod de CurseForge (su id numérico, y los ids conocidos de otras plataformas).
pub fn keys_curseforge(mod_id: u64) -> Vec<String> {
    let mut keys = vec![format!("cf:{mod_id}")];
    if let Some(k) = KNOWN.iter().find(|k| k.curseforge == mod_id) {
        keys.push(format!("mr:{}", k.modrinth));
        keys.push(format!("mid:{}", k.mod_id));
    }
    keys
}

/// SHA-1 en hexadecimal de un lector, leído en bloques de 64 KiB (no carga el archivo en memoria).
fn sha1_stream(reader: &mut impl Read) -> std::io::Result<String> {
    let mut hasher = Sha1::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Lee `fabric.mod.json`, `quilt.mod.json` o `mods.toml` de un jar (bytes ya leídos).
pub fn read_jar_meta(bytes: &[u8]) -> Option<JarMeta> {
    read_jar_meta_from(Cursor::new(bytes))
}

/// Igual que `read_jar_meta`, sobre cualquier lector con `Seek` (p. ej. un `File`): solo lee el directorio
/// central del zip y los pocos descriptores que busca, sin cargar el jar entero (S7-06).
pub fn read_jar_meta_from<R: Read + Seek>(reader: R) -> Option<JarMeta> {
    let mut zip = zip::ZipArchive::new(reader).ok()?;
    fn read<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
        let mut entry = zip.by_name(name).ok()?;
        let mut text = String::new();
        entry.by_ref().take(2 * 1024 * 1024).read_to_string(&mut text).ok()?;
        Some(text)
    }
    if let Some(text) = read(&mut zip, "fabric.mod.json") {
        return fabric_meta(&text);
    }
    if let Some(text) = read(&mut zip, "quilt.mod.json") {
        return quilt_meta(&text);
    }
    for name in ["META-INF/mods.toml", "META-INF/neoforge.mods.toml"] {
        if let Some(text) = read(&mut zip, name) {
            return Some(toml_meta(&text));
        }
    }
    None
}

fn json_ranges(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(items) => items.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join("||"),
        _ => String::new(),
    }
}

fn fabric_meta(text: &str) -> Option<JarMeta> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let depends = v["depends"]
        .as_object()
        .map(|o| o.iter().map(|(id, r)| (id.clone(), json_ranges(r))).collect())
        .unwrap_or_default();
    // `breaks` no lo publica Modrinth ni CurseForge: solo está dentro del jar. Un rango vacío no se puede evaluar.
    let breaks = v["breaks"]
        .as_object()
        .map(|o| o.iter().map(|(id, r)| (id.clone(), json_ranges(r))).filter(|(_, r)| !r.is_empty()).collect())
        .unwrap_or_default();
    Some(JarMeta {
        mod_id: v["id"].as_str().map(str::to_string),
        version: v["version"].as_str().map(str::to_string),
        depends,
        breaks,
        toml: false,
    })
}

fn quilt_meta(text: &str) -> Option<JarMeta> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let q = &v["quilt_loader"];
    let mut depends = Vec::new();
    for d in q["depends"].as_array().into_iter().flatten() {
        match d {
            serde_json::Value::String(id) => depends.push((id.clone(), String::new())),
            serde_json::Value::Object(_) => {
                if let Some(id) = d["id"].as_str() {
                    depends.push((id.to_string(), json_ranges(&d["versions"])));
                }
            }
            _ => {}
        }
    }
    // Quilt: `breaks` es una lista de ids (cualquier versión) o de objetos `{ id, versions }`.
    let mut breaks = Vec::new();
    for b in q["breaks"].as_array().into_iter().flatten() {
        match b {
            serde_json::Value::String(id) => breaks.push((id.clone(), "*".to_string())),
            serde_json::Value::Object(_) => {
                if let Some(id) = b["id"].as_str() {
                    // Sin `versions` = cualquier versión. Una forma que no se sabe leer (objeto `all`/`any`) se omite:
                    // mejor no avisar que avisar de un conflicto que no existe.
                    match &b["versions"] {
                        serde_json::Value::Null => breaks.push((id.to_string(), "*".to_string())),
                        v @ (serde_json::Value::String(_) | serde_json::Value::Array(_)) => {
                            let range = json_ranges(v);
                            if !range.is_empty() {
                                breaks.push((id.to_string(), range));
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Some(JarMeta {
        mod_id: q["id"].as_str().map(str::to_string),
        version: q["version"].as_str().map(str::to_string),
        depends,
        breaks,
        toml: false,
    })
}

/// Lectura mínima de `mods.toml`: `modId`/`version` del primer `[[mods]]` y `modId`/`versionRange`
/// de cada `[[dependencies.<x>]]`.
fn toml_meta(text: &str) -> JarMeta {
    let mut meta = JarMeta { toml: true, ..JarMeta::default() };
    #[derive(PartialEq)]
    enum Block {
        None,
        Mods,
        Dep,
    }
    let mut block = Block::None;
    let mut dep_id: Option<String> = None;
    let mut dep_range: Option<String> = None;
    let flush = |meta: &mut JarMeta, id: &mut Option<String>, range: &mut Option<String>| {
        if let Some(i) = id.take() {
            meta.depends.push((i, range.take().unwrap_or_default()));
        }
        range.take();
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("[[") {
            flush(&mut meta, &mut dep_id, &mut dep_range);
            block = if line == "[[mods]]" {
                Block::Mods
            } else if line.starts_with("[[dependencies.") {
                Block::Dep
            } else {
                Block::None
            };
            continue;
        }
        if line.starts_with('[') {
            flush(&mut meta, &mut dep_id, &mut dep_range);
            block = Block::None;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        let value = value.split('#').next().unwrap_or("").trim().trim_matches('"').to_string();
        match (&block, key) {
            (Block::Mods, "modId") if meta.mod_id.is_none() => meta.mod_id = Some(value),
            (Block::Mods, "version") if meta.version.is_none() => meta.version = Some(value),
            (Block::Dep, "modId") => dep_id = Some(value),
            (Block::Dep, "versionRange") => dep_range = Some(value),
            _ => {}
        }
    }
    flush(&mut meta, &mut dep_id, &mut dep_range);
    meta
}

// ------------------------------------------------------------------ rangos y versiones

/// Partes numéricas de una versión ("0.116.1+1.21.1" -> [0,116,1]). None si no empieza por un número.
fn version_parts(v: &str) -> Option<Vec<u64>> {
    let core: String = v.trim().trim_start_matches(['v', 'V']).chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let parts: Vec<u64> = core.trim_end_matches('.').split('.').filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    (!parts.is_empty()).then_some(parts)
}

fn cmp_versions(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    let n = a.len().max(b.len());
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x.cmp(&y);
        }
    }
    std::cmp::Ordering::Equal
}

fn bump(parts: &[u64], index: usize) -> Vec<u64> {
    let mut out: Vec<u64> = parts.iter().take(index + 1).copied().collect();
    out.resize(index + 1, 0);
    out[index] += 1;
    out
}

/// Comparador de semver de Fabric/Quilt (`>=`, `<`, `~`, `^`, `*`, `||`, exacto). `None` si no se puede evaluar.
fn fabric_accepts(range: &str, version: &str) -> Option<bool> {
    let v = version_parts(version)?;
    let alts: Vec<&str> = range.split("||").collect();
    let mut any_parsed = false;
    for alt in alts {
        let mut ok = true;
        for tok in alt.split_whitespace() {
            if let Some(sat) = comparator(tok, &v) {
                any_parsed = true;
                ok &= sat;
            }
        }
        if ok && !alt.trim().is_empty() {
            return Some(true);
        }
    }
    if any_parsed {
        Some(false)
    } else {
        None
    }
}

/// Evalúa un comparador. `None` = no entendido (se ignora).
fn comparator(tok: &str, v: &[u64]) -> Option<bool> {
    if tok == "*" || tok == "x" || tok == "X" {
        return Some(true);
    }
    let (op, rest) = if let Some(r) = tok.strip_prefix(">=") {
        (">=", r)
    } else if let Some(r) = tok.strip_prefix("<=") {
        ("<=", r)
    } else if let Some(r) = tok.strip_prefix('>') {
        (">", r)
    } else if let Some(r) = tok.strip_prefix('<') {
        ("<", r)
    } else if let Some(r) = tok.strip_prefix('=') {
        ("=", r)
    } else if let Some(r) = tok.strip_prefix('~') {
        ("~", r)
    } else if let Some(r) = tok.strip_prefix('^') {
        ("^", r)
    } else {
        ("=", tok)
    };
    // `0.8.x` / `1.21.*`: `version_parts` se queda con los números de delante; sin operador es un prefijo, no una igualdad.
    let wildcard = rest.split(['-', '+']).next().unwrap_or("").split('.').any(|s| matches!(s, "x" | "X" | "*"));
    let r = version_parts(rest)?;
    if wildcard && op == "=" {
        return Some(r.iter().enumerate().all(|(i, p)| v.get(i).copied().unwrap_or(0) == *p));
    }
    let ord = cmp_versions(v, &r);
    use std::cmp::Ordering::*;
    Some(match op {
        ">=" => ord != Less,
        "<=" => ord != Greater,
        ">" => ord == Greater,
        "<" => ord == Less,
        "=" => ord == Equal,
        "~" => {
            let upper = if r.len() >= 2 { bump(&r, 1) } else { bump(&r, 0) };
            ord != Less && cmp_versions(v, &upper) == Less
        }
        _ => {
            // "^": el primer número no nulo fija el límite superior.
            let idx = r.iter().position(|p| *p != 0).unwrap_or(r.len().saturating_sub(1));
            ord != Less && cmp_versions(v, &bump(&r, idx)) == Less
        }
    })
}

/// Rango de `mods.toml` (`[1.0,2.0)`, `[1.0]`, `1.0` = desde 1.0). `None` si no se puede evaluar.
fn toml_accepts(range: &str, version: &str) -> Option<bool> {
    let v = version_parts(version)?;
    let r = range.trim();
    if !(r.starts_with('[') || r.starts_with('(')) {
        let low = version_parts(r)?;
        return Some(cmp_versions(&v, &low) != std::cmp::Ordering::Less);
    }
    let lower_inclusive = r.starts_with('[');
    let upper_inclusive = r.ends_with(']');
    let inner = r.trim_start_matches(['[', '(']).trim_end_matches([']', ')']);
    match inner.split_once(',') {
        None => {
            let exact = version_parts(inner)?;
            Some(cmp_versions(&v, &exact) == std::cmp::Ordering::Equal)
        }
        Some((lo, hi)) => {
            if !lo.trim().is_empty() {
                let low = version_parts(lo)?;
                let ord = cmp_versions(&v, &low);
                if ord == std::cmp::Ordering::Less || (!lower_inclusive && ord == std::cmp::Ordering::Equal) {
                    return Some(false);
                }
            }
            if !hi.trim().is_empty() {
                let high = version_parts(hi)?;
                let ord = cmp_versions(&v, &high);
                if ord == std::cmp::Ordering::Greater || (!upper_inclusive && ord == std::cmp::Ordering::Equal) {
                    return Some(false);
                }
            }
            Some(true)
        }
    }
}

/// `Some(false)` si la versión instalada NO cumple el rango; `None` si no se puede comprobar.
pub fn range_rejects(range: &str, version: &str, toml: bool) -> Option<bool> {
    if range.trim().is_empty() {
        return None;
    }
    let ok = if toml { toml_accepts(range, version)? } else { fabric_accepts(range, version)? };
    Some(!ok)
}

// ------------------------------------------------------------------ loader de la instancia

/// Loader de la instancia y su versión: contra ellos se comprueba el loader que un jar dice necesitar.
#[derive(Debug, Clone, Copy)]
pub struct LoaderPin<'a> {
    /// `fabric` | `quilt` | `forge` | `neoforge`. Solo Fabric y Quilt se comprueban.
    pub loader: &'a str,
    pub version: &'a str,
}

/// Por qué un jar no puede cargar con el loader de la instancia (p. ej. "pide Fabric Loader >=0.19.0 y la
/// instancia usa 0.18.4"), o `None` si lo cumple o no se puede saber. Solo Fabric (`fabricloader`) y Quilt
/// (`quilt_loader`): declaran el rango en el descriptor y abortan el arranque con "Incompatible mods found!".
/// Un rango que no se sabe evaluar no da problema: mejor dejar pasar que bloquear por un conflicto inventado.
pub fn loader_requirement_problem(meta: &JarMeta, pin: LoaderPin) -> Option<String> {
    loader_requirement_issue(meta, pin).map(|issue| issue.message)
}

/// Un jar que no puede cargar con el loader de la instancia: el texto para el usuario y el rango que el jar pide
/// (p. ej. `>=0.19.0`), con el que se puede buscar un loader que sí lo cumpla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderIssue {
    /// "pide Fabric Loader >=0.19.0 y la instancia usa 0.18.4".
    pub message: String,
    /// Rango tal como lo declara el jar.
    pub range: String,
}

/// Como `loader_requirement_problem`, pero devuelve también el rango que el jar pide.
pub fn loader_requirement_issue(meta: &JarMeta, pin: LoaderPin) -> Option<LoaderIssue> {
    if meta.toml {
        return None;
    }
    let (dep, label) = match pin.loader.trim().to_ascii_lowercase().as_str() {
        "fabric" => ("fabricloader", "Fabric Loader"),
        "quilt" => ("quilt_loader", "Quilt Loader"),
        _ => return None,
    };
    let version = pin.version.trim();
    if version.is_empty() {
        return None;
    }
    let (_, range) = meta.depends.iter().find(|(id, _)| id == dep)?;
    range_rejects(range, version, false)?.then(|| LoaderIssue {
        message: format!("pide {label} {} y la instancia usa {version}", range.replace("||", " o ")),
        range: range.clone(),
    })
}

/// `loader_requirement_problem` sobre un jar en disco. Un archivo que no se puede leer, que no es un jar o que
/// no declara su loader no es un problema que se pueda afirmar.
pub fn jar_loader_problem(path: &Path, pin: LoaderPin) -> Option<String> {
    jar_loader_issue(path, pin).map(|issue| issue.message)
}

/// `loader_requirement_issue` sobre un jar en disco.
pub fn jar_loader_issue(path: &Path, pin: LoaderPin) -> Option<LoaderIssue> {
    let file = std::fs::File::open(path).ok()?;
    let meta = read_jar_meta_from(BufReader::new(file))?;
    loader_requirement_issue(&meta, pin)
}

/// Metadatos de los jars activos de `mods_dir` (los `.disabled` no cargan). Los que no son un mod de Fabric/Quilt/
/// Forge legibles se omiten. Usa la misma caché por ruta que el escaneo de la instancia.
pub fn installed_jar_metas(mods_dir: &Path) -> Vec<JarMeta> {
    scan_disk(mods_dir).into_iter().filter(|d| d.enabled).filter_map(|d| d.meta).collect()
}

/// La versión de loader más nueva a la que se puede subir una instancia para que cumpla lo que piden unos jars
/// sin romper lo que ya funciona.
///
/// - `available`: versiones del loader que se aceptan como destino (el llamador deja solo las estables), en
///   cualquier orden.
/// - `current`: la versión que usa la instancia. Solo se sube: el destino es estrictamente mayor.
/// - `needed`: rangos que el destino debe cumplir (los de los jars que hoy no cargan, ver `LoaderIssue::range`).
/// - `installed`: los jars ya instalados. Un destino que haría fallar a un jar que hoy carga bien se descarta
///   (algún mod declara un tope, p. ej. `fabricloader <0.19`); uno que ya fallaba con `current` no cuenta.
///
/// `None` si ninguna versión sirve: entonces la actualización debe buscar una versión del mod más antigua.
pub fn best_loader_upgrade(loader: &str, current: &str, available: &[String], needed: &[String], installed: &[JarMeta]) -> Option<String> {
    let current_parts = version_parts(current)?;
    let mut candidates: Vec<(Vec<u64>, &String)> = available
        .iter()
        .filter_map(|v| version_parts(v).map(|p| (p, v)))
        .filter(|(p, _)| cmp_versions(p, &current_parts) == std::cmp::Ordering::Greater)
        .collect();
    candidates.sort_by(|a, b| cmp_versions(&b.0, &a.0));
    let broken_now: Vec<bool> = installed.iter().map(|m| loader_requirement_issue(m, LoaderPin { loader, version: current }).is_some()).collect();
    candidates.into_iter().map(|(_, v)| v).find(|v| {
        let satisfies_needed = needed.iter().all(|range| range_rejects(range, v, false) == Some(false));
        let pin = LoaderPin { loader, version: v };
        let keeps_working = installed.iter().zip(&broken_now).all(|(m, broken)| *broken || loader_requirement_issue(m, pin).is_none());
        satisfies_needed && keeps_working
    })
    .cloned()
}

// ------------------------------------------------------------------ escaneo

/// Nombre sin el sufijo `.disabled` (mayúsculas indiferentes) y si estaba desactivado.
fn split_disabled(name: &str) -> (&str, bool) {
    if name.len() > DISABLED_SUFFIX.len() && name.is_char_boundary(name.len() - DISABLED_SUFFIX.len()) {
        let cut = name.len() - DISABLED_SUFFIX.len();
        if name[cut..].eq_ignore_ascii_case(DISABLED_SUFFIX) {
            return (&name[..cut], true);
        }
    }
    (name, false)
}

struct Disk {
    name: String,
    base: String,
    enabled: bool,
    sha1: String,
    meta: Option<JarMeta>,
}

/// Lo que se calcula de un jar (hash y metadatos): leerlo entero cuesta, así que se recuerda por ruta mientras
/// no cambien su tamaño ni su fecha de modificación.
#[derive(Clone)]
struct JarInfo {
    len: u64,
    modified: Option<SystemTime>,
    sha1: String,
    meta: Option<JarMeta>,
}

static JAR_CACHE: OnceLock<Mutex<HashMap<PathBuf, JarInfo>>> = OnceLock::new();
/// Tope de jars recordados; al llegar se vacía.
const JAR_CACHE_CAP: usize = 4096;
/// Hilos para leer jars aún no vistos (la lectura y el hash son de disco y CPU, no de red).
const SCAN_THREADS: usize = 4;

/// Por encima de este tamaño no se leen metadatos del zip (un jar real de mod pesa MB; un archivo enorme
/// renombrado a `.jar` solo se hashea, en streaming).
const MAX_META_JAR_BYTES: u64 = 512 * 1024 * 1024;

fn jar_info(path: &Path, len: u64, modified: Option<SystemTime>) -> Option<JarInfo> {
    // Hash y metadatos en streaming (S7-06): nunca se carga el jar entero en memoria, aunque se lean varios a la vez.
    let mut file = BufReader::with_capacity(64 * 1024, std::fs::File::open(path).ok()?);
    let sha1 = sha1_stream(&mut file).ok()?;
    let meta = if len <= MAX_META_JAR_BYTES && file.seek(SeekFrom::Start(0)).is_ok() { read_jar_meta_from(file) } else { None };
    Some(JarInfo { len, modified, sha1, meta })
}

fn scan_disk(mods_dir: &Path) -> Vec<Disk> {
    let Ok(entries) = std::fs::read_dir(mods_dir) else { return Vec::new() };
    // (nombre en disco, base sin .disabled, ¿activo?, ruta, tamaño, fecha)
    let mut files: Vec<(String, String, bool, PathBuf, u64, Option<SystemTime>)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let (base, disabled) = split_disabled(&name);
        if !base.to_ascii_lowercase().ends_with(".jar") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let base = base.to_string();
        files.push((name, base, !disabled, entry.path(), meta.len(), meta.modified().ok()));
    }

    let cache = JAR_CACHE.get_or_init(Default::default);
    let mut infos: Vec<Option<JarInfo>> = {
        let map = cache.lock().unwrap_or_else(|e| e.into_inner());
        files
            .iter()
            .map(|(_, _, _, path, len, modified)| {
                map.get(path).filter(|c| c.len == *len && c.modified == *modified && modified.is_some()).cloned()
            })
            .collect()
    };
    let todo: Vec<usize> = (0..files.len()).filter(|i| infos[*i].is_none()).collect();
    if !todo.is_empty() {
        let next = AtomicUsize::new(0);
        let computed: Mutex<Vec<(usize, Option<JarInfo>)>> = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..SCAN_THREADS.min(todo.len()) {
                scope.spawn(|| loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&i) = todo.get(n) else { break };
                    let (_, _, _, path, len, modified) = &files[i];
                    let info = jar_info(path, *len, *modified);
                    computed.lock().unwrap_or_else(|e| e.into_inner()).push((i, info));
                });
            }
        });
        let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() + todo.len() > JAR_CACHE_CAP {
            map.clear();
        }
        for (i, info) in computed.into_inner().unwrap_or_else(|e| e.into_inner()) {
            if let Some(info) = &info {
                map.insert(files[i].3.clone(), info.clone());
            }
            infos[i] = info;
        }
    }

    files
        .into_iter()
        .zip(infos)
        .filter_map(|((name, base, enabled, _, _, _), info)| {
            let info = info?;
            Some(Disk { name, base, enabled, sha1: info.sha1, meta: info.meta })
        })
        .collect()
}

/// Escanea `game_dir/mods` y el manifiesto (`tracked`, solo mods). Sin carpeta ni manifiesto, vacío.
pub fn scan(game_dir: &Path, tracked: &[InstalledMod]) -> Presence {
    let disk = scan_disk(&game_dir.join("mods"));
    let mut found: Vec<Found> = Vec::new();
    let mut used_disk: HashSet<usize> = HashSet::new();

    for m in tracked.iter().filter(|m| m.is_mod()) {
        let keys_base: Vec<String> = match m.source.as_deref() {
            Some("curseforge") => m.project_id.parse::<u64>().map(keys_curseforge).unwrap_or_default(),
            _ => keys_modrinth(&m.project_id),
        };
        let pos = disk.iter().position(|d| d.base == m.filename);
        let mut keys: HashSet<String> = keys_base.into_iter().collect();
        if !m.sha1.trim().is_empty() {
            keys.insert(format!("sha1:{}", m.sha1.to_ascii_lowercase()));
        }
        let (enabled, disabled_name, mod_id, version, meta) = match pos {
            Some(i) => {
                used_disk.insert(i);
                let d = &disk[i];
                keys.insert(format!("sha1:{}", d.sha1));
                if let Some(id) = d.meta.as_ref().and_then(|x| x.mod_id.clone()) {
                    keys.insert(format!("mid:{id}"));
                }
                (d.enabled, (!d.enabled).then(|| d.name.clone()), d.meta.as_ref().and_then(|x| x.mod_id.clone()), d.meta.as_ref().and_then(|x| x.version.clone()), d.meta.clone())
            }
            // Entrada del manifiesto sin archivo: se cuenta como presente (como antes), sin versión de jar.
            None => (true, None, None, Some(m.version_number.clone()), None),
        };
        if let Some(id) = mod_id.clone() {
            keys.insert(format!("mid:{id}"));
        }
        found.push(Found { filename: m.filename.clone(), disabled_name, enabled, mod_id, version, meta, keys });
    }

    for (i, d) in disk.iter().enumerate() {
        if used_disk.contains(&i) {
            continue;
        }
        let mut keys: HashSet<String> = HashSet::new();
        keys.insert(format!("sha1:{}", d.sha1));
        let mod_id = d.meta.as_ref().and_then(|x| x.mod_id.clone());
        if let Some(id) = &mod_id {
            keys.insert(format!("mid:{id}"));
        }
        found.push(Found {
            filename: d.base.clone(),
            disabled_name: (!d.enabled).then(|| d.name.clone()),
            enabled: d.enabled,
            mod_id,
            version: d.meta.as_ref().and_then(|x| x.version.clone()),
            meta: d.meta.clone(),
            keys,
        });
    }
    Presence { found }
}

/// Escanea el estado real de `game_dir` leyendo el manifiesto. Error solo si el manifiesto no se puede leer.
pub fn scan_instance(game_dir: &Path) -> KpResult<Presence> {
    let tracked = list_installed(game_dir)?;
    Ok(scan(game_dir, &tracked))
}

/// `scan` fuera del hilo del ejecutor async: leer y hashear jars bloquea, y varias instalaciones a la vez no
/// deben frenarse unas a otras.
pub async fn scan_async(game_dir: &Path, tracked: &[InstalledMod]) -> Presence {
    let (dir, tracked) = (game_dir.to_path_buf(), tracked.to_vec());
    tokio::task::spawn_blocking(move || scan(&dir, &tracked)).await.unwrap_or_default()
}

/// `scan_instance` fuera del hilo del ejecutor async.
pub async fn scan_instance_async(game_dir: &Path) -> KpResult<Presence> {
    let dir = game_dir.to_path_buf();
    match tokio::task::spawn_blocking(move || scan_instance(&dir)).await {
        Ok(r) => r,
        Err(_) => Ok(Presence::default()),
    }
}

/// `range_warnings` fuera del hilo del ejecutor async.
pub async fn range_warnings_async(game_dir: &Path, new_files: &[String]) -> KpResult<Vec<String>> {
    let (dir, files) = (game_dir.to_path_buf(), new_files.to_vec());
    match tokio::task::spawn_blocking(move || range_warnings(&dir, &files)).await {
        Ok(r) => r,
        Err(_) => Ok(Vec::new()),
    }
}

/// Reactiva un mod desactivado (`x.jar.disabled` -> `x.jar`). Si ya existe el destino, no toca nada.
pub fn activate(game_dir: &Path, disabled_name: &str) -> std::io::Result<()> {
    let mods = game_dir.join("mods");
    let (base, was_disabled) = split_disabled(disabled_name);
    if !was_disabled {
        return Ok(());
    }
    let target = mods.join(base);
    if target.exists() {
        return Ok(());
    }
    std::fs::rename(mods.join(disabled_name), target)
}

/// `true` si la versión instalada cae DENTRO del rango que un mod declara incompatible (`breaks`). Un rango o
/// una versión que no se pueden evaluar no cuentan como conflicto.
fn breaks_hit(range: &str, version: &str) -> bool {
    // Fabric ordena las pre-release (`1.21-4.5`, `0.9.3-beta.1`) por debajo de la versión final y este comparador
    // las ignora. Con una de por medio (en la versión o en un límite del rango, p. ej. `<=3.4.0-fabric`) no se puede
    // asegurar el resultado, y es mejor no avisar que avisar de un conflicto que quizá no existe. El `-` final de
    // `<0.8.7-` no es una pre-release: es el límite "antes de cualquier pre-release de 0.8.7".
    let limit_has_prerelease = range
        .split(|c: char| c.is_whitespace() || c == '|')
        .any(|tok| has_prerelease(tok.trim_start_matches(['>', '<', '=', '~', '^'])));
    if has_prerelease(version) || limit_has_prerelease {
        return false;
    }
    range_rejects(range, version, false) == Some(false)
}

/// `true` si la versión lleva sufijo de pre-release (`1.0-beta`), sin contar los metadatos de compilación tras `+`.
fn has_prerelease(version: &str) -> bool {
    let core = version.split('+').next().unwrap_or(version);
    matches!(core.split_once('-'), Some((_, suffix)) if !suffix.is_empty())
}

/// `true` si se puede afirmar que la versión instalada no cumple el rango de una dependencia. El comparador solo mira
/// números: cuando un límite coincide en números con la versión y hay una pre-release de por medio, no se afirma.
fn depends_unmet(range: &str, version: &str) -> bool {
    if range_rejects(range, version, false) != Some(true) {
        return false;
    }
    let Some(v) = version_parts(version) else { return false };
    !range
        .split(|c: char| c.is_whitespace() || c == '|')
        .map(|tok| tok.trim_start_matches(['>', '<', '=', '~', '^']))
        .any(|bound| version_parts(bound).is_some_and(|b| cmp_versions(&b, &v).is_eq()) && (has_prerelease(version) || has_prerelease(bound)))
}

/// Lo que haría fallar el arranque entre lo YA instalado en una instancia de Fabric o Quilt, tenga o no
/// actualizaciones: un mod que pide otro loader, una versión de otro mod que no es la que hay (`depends`) o un mod
/// presente que declara incompatible (`breaks`). Solo mods activos y solo lo que se puede afirmar: una dependencia que
/// no está como jar suelto (puede venir dentro de otro) no se señala. Con otro loader (o sin su versión), vacío.
pub fn installed_problems(game_dir: &Path, pin: Option<LoaderPin>) -> KpResult<Vec<String>> {
    let Some(pin) = pin.filter(|p| matches!(p.loader, "fabric" | "quilt")) else { return Ok(Vec::new()) };
    let presence = scan_instance(game_dir)?;
    let mods: Vec<(&Found, &JarMeta)> =
        presence.found.iter().filter(|f| f.enabled).filter_map(|f| f.meta.as_ref().filter(|m| !m.toml).map(|m| (f, m))).collect();
    // Versiones instaladas del mod `id`, sin contar el propio jar que pregunta.
    let versions_of = |id: &str, asking: &str| -> Vec<&str> {
        mods.iter()
            .filter(|(f, _)| f.mod_id.as_deref() == Some(id) && f.filename != asking)
            .filter_map(|(f, _)| f.version.as_deref())
            .collect()
    };
    let readable = |range: &str| range.replace("||", " o ");
    let mut out = Vec::new();
    for (found, meta) in &mods {
        let name = &found.filename;
        if let Some(issue) = loader_requirement_issue(meta, pin) {
            out.push(format!("{name} {}.", issue.message));
        }
        for (dep, range) in &meta.depends {
            let versions = versions_of(dep, name);
            if !versions.is_empty() && versions.iter().all(|v| depends_unmet(range, v)) {
                out.push(format!("{name} pide {dep} {}, y tienes la versión {}.", readable(range), versions[0]));
            }
        }
        for (other, range) in &meta.breaks {
            if let Some(version) = versions_of(other, name).into_iter().find(|v| breaks_hit(range, v)) {
                out.push(format!("{name} no es compatible con {other} {}, y tienes la versión {version}.", readable(range)));
            }
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Avisos para los mods recién instalados, antes de que el juego falle al cargarlos. No instala nada ni cambia
/// el manifiesto. Cubre lo que Fabric comprueba al arrancar:
/// - su rango de dependencia (`depends`) no encaja con la versión instalada de esa dependencia;
/// - declara incompatible (`breaks`) un mod que ya está instalado en esa versión (p. ej. MaLiLib 0.27.21 con
///   Sodium anterior a 0.8.7: Modrinth no lo publica, solo está dentro del jar);
/// - lo ya instalado pide o rechaza la versión que acaba de entrar;
/// - el mismo mod quedó dos veces en `mods` (dos jars con el mismo id).
pub fn range_warnings(game_dir: &Path, new_files: &[String]) -> KpResult<Vec<String>> {
    let presence = scan_instance(game_dir)?;
    let active = |f: &&Found| f.enabled;
    let mut out = Vec::new();
    for new in presence.found.iter().filter(active).filter(|f| new_files.contains(&f.filename)) {
        if let Some(meta) = &new.meta {
            for (dep, range) in &meta.depends {
                let Some(dep_found) = presence.found.iter().filter(active).find(|f| f.mod_id.as_deref() == Some(dep.as_str())) else {
                    continue;
                };
                let Some(version) = dep_found.version.as_deref() else { continue };
                if range_rejects(range, version, meta.toml) == Some(true) {
                    out.push(format!(
                        "{} pide {dep} {range}, pero tienes instalada la versión {version}. Actualiza {dep} o quita {}.",
                        new.filename, new.filename
                    ));
                }
            }
            for (other, range) in &meta.breaks {
                let found = presence.found.iter().filter(active).find(|f| f.mod_id.as_deref() == Some(other.as_str()) && f.filename != new.filename);
                let Some(version) = found.and_then(|f| f.version.as_deref()) else { continue };
                if breaks_hit(range, version) {
                    out.push(format!(
                        "{} no es compatible con {other} {range}, y tienes instalada la versión {version}. Actualiza {other} o quita {}.",
                        new.filename, new.filename
                    ));
                }
            }
        }
        let Some(new_id) = new.mod_id.as_deref() else { continue };
        let new_version = new.version.as_deref();
        // Lo que ya estaba instalado y no admite el mod (o la versión) que acaba de entrar.
        for other in presence.found.iter().filter(active).filter(|f| f.filename != new.filename) {
            let (Some(meta), Some(version)) = (&other.meta, new_version) else { continue };
            for (dep, range) in meta.depends.iter().filter(|(d, _)| d == new_id) {
                if range_rejects(range, version, meta.toml) == Some(true) {
                    out.push(format!(
                        "{} pide {dep} {range}, pero acabas de instalar la versión {version}. Actualiza {} o quita {}.",
                        other.filename, other.filename, new.filename
                    ));
                }
            }
            for (broken, range) in meta.breaks.iter().filter(|(b, _)| b == new_id) {
                if breaks_hit(range, version) {
                    out.push(format!(
                        "{} no es compatible con {broken} {range}, y acabas de instalar la versión {version}. Actualiza {} o quita {}.",
                        other.filename, other.filename, new.filename
                    ));
                }
            }
        }
        let twins: Vec<&str> =
            presence.found.iter().filter(active).filter(|f| f.mod_id.as_deref() == Some(new_id) && f.filename != new.filename).map(|f| f.filename.as_str()).collect();
        if !twins.is_empty() {
            out.push(format!(
                "«{new_id}» está dos veces en mods ({} y {}): el juego no arranca con mods duplicados. Quita una de las copias.",
                new.filename,
                twins.join(", ")
            ));
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fabric_ranges() {
        assert_eq!(fabric_accepts(">=0.90.0", "0.92.0+1.21.1"), Some(true));
        assert_eq!(fabric_accepts(">=0.100.0", "0.92.0"), Some(false));
        assert_eq!(fabric_accepts("~0.92", "0.92.5"), Some(true));
        assert_eq!(fabric_accepts("~0.92", "0.93.0"), Some(false));
        assert_eq!(fabric_accepts("^1.2.3", "1.9.0"), Some(true));
        assert_eq!(fabric_accepts("^1.2.3", "2.0.0"), Some(false));
        assert_eq!(fabric_accepts(">=1.0 <2.0", "2.1"), Some(false));
        assert_eq!(fabric_accepts("*", "0.1"), Some(true));
        assert_eq!(fabric_accepts(">=5.0 || =0.1", "0.1"), Some(true));
        assert_eq!(fabric_accepts(">=1.0", "garbage"), None);
    }

    #[test]
    fn fabric_wildcards() {
        // `0.8.x` (lo que pide Iris de Sodium) es "cualquier 0.8", no "exactamente 0.8".
        assert_eq!(fabric_accepts("0.8.x", "0.8.15-beta.2+mc1.21.11"), Some(true));
        assert_eq!(fabric_accepts("0.8.x", "0.9.0"), Some(false));
        assert_eq!(fabric_accepts("=1.21.X", "1.21.11"), Some(true));
        assert_eq!(fabric_accepts("1.21.*", "1.20.1"), Some(false));
        assert_eq!(fabric_accepts("0.x", "0.19.3"), Some(true));
        assert_eq!(fabric_accepts("~0.8.x", "0.8.2"), Some(true));
        assert_eq!(fabric_accepts(">=0.8.x", "0.7.9"), Some(false));
    }

    #[test]
    fn toml_ranges() {
        assert_eq!(toml_accepts("[1.0,2.0)", "1.9"), Some(true));
        assert_eq!(toml_accepts("[1.0,2.0)", "2.0"), Some(false));
        assert_eq!(toml_accepts("[1.0,2.0]", "2.0"), Some(true));
        assert_eq!(toml_accepts("[5.0,)", "4.0"), Some(false));
        assert_eq!(toml_accepts("1.0", "0.9"), Some(false));
        assert_eq!(toml_accepts("[1.0]", "1.0.0"), Some(true));
    }

    #[test]
    fn toml_meta_reads_dependencies() {
        let text = "modLoader=\"javafml\"\n[[mods]]\nmodId=\"jei\" # id\nversion=\"1.2\"\n[[dependencies.jei]]\nmodId=\"forge\"\nversionRange=\"[47,)\"\n[[dependencies.jei]]\nmodId=\"cloth\"\nversionRange=\"[3.0,4.0)\"\n";
        let m = toml_meta(text);
        assert_eq!(m.mod_id.as_deref(), Some("jei"));
        assert_eq!(m.version.as_deref(), Some("1.2"));
        assert_eq!(m.depends, vec![("forge".to_string(), "[47,)".to_string()), ("cloth".to_string(), "[3.0,4.0)".to_string())]);
    }

    #[test]
    fn known_ids_cross_platforms() {
        assert!(keys_modrinth("P7dR8mSH").contains(&"cf:306612".to_string()));
        assert!(keys_curseforge(306612).contains(&"mr:P7dR8mSH".to_string()));
        assert!(keys_curseforge(306612).contains(&"mid:fabric-api".to_string()));
        assert_eq!(keys_modrinth("zzzzzzzz"), vec!["mr:zzzzzzzz".to_string()]);
    }
}
