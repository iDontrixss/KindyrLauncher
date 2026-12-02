//! Assets del formato antiguo: índices `virtual` (assets/virtual/<índice>/<ruta lógica>) y
//! `map_to_resources` (<game_dir>/resources/<ruta lógica>). Todo es idempotente.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use kp_types::{ErrorCode, KpError, KpResult};
use serde::Deserialize;

use crate::resolve::{invalid, safe_component, safe_rel};
use crate::GamePaths;

#[derive(Debug, Deserialize)]
pub struct IndexFile {
    #[serde(default)]
    pub objects: HashMap<String, Object>,
    #[serde(default, rename = "virtual")]
    pub is_virtual: bool,
    #[serde(default)]
    pub map_to_resources: bool,
}

#[derive(Debug, Deserialize)]
pub struct Object {
    pub hash: String,
    #[serde(default)]
    pub size: Option<u64>,
}

pub fn parse_index(bytes: &[u8]) -> KpResult<IndexFile> {
    serde_json::from_slice(bytes).map_err(|e| {
        KpError::new(ErrorCode::InvalidMetadata, "Índice de assets inválido (campo 'objects')").with_detail(e.to_string())
    })
}

/// Lee `assets/indexes/<id>.json`; `None` si no existe.
pub fn read_index(paths: &GamePaths, id: &str) -> KpResult<Option<IndexFile>> {
    safe_component(id, "assetIndex.id")?;
    let p = paths.assets_dir().join("indexes").join(format!("{id}.json"));
    match std::fs::read(&p) {
        Ok(b) => parse_index(&b).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(KpError::from_io("No se pudo leer el índice de assets", &e)),
    }
}

pub fn virtual_dir(paths: &GamePaths, id: &str) -> PathBuf {
    paths.assets_dir().join("virtual").join(id)
}

fn object_path(paths: &GamePaths, hash: &str) -> KpResult<PathBuf> {
    if hash.len() < 2 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid(format!("Hash de asset inválido en el índice: '{hash}'")));
    }
    let h = hash.to_ascii_lowercase();
    Ok(paths.assets_dir().join("objects").join(&h[..2]).join(h))
}

/// Objetos del índice que faltan en `assets/objects` o cuyo tamaño no coincide con el del índice (no se
/// calculan hashes: solo existencia y tamaño). Un hash con formato inválido se ignora aquí; la instalación lo
/// informa con un error claro.
pub fn missing_objects(paths: &GamePaths, index: &IndexFile) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for obj in index.objects.values() {
        if !seen.insert(obj.hash.as_str()) {
            continue;
        }
        let Ok(p) = object_path(paths, &obj.hash) else { continue };
        if !already_there(&p, obj.size) {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn already_there(dst: &Path, size: Option<u64>) -> bool {
    match std::fs::metadata(dst) {
        Ok(m) if m.is_file() => size.is_none_or(|s| s == m.len()),
        _ => false,
    }
}

fn link_or_copy(src: &Path, dst: &Path) -> KpResult<()> {
    if let Some(p) = dst.parent() {
        std::fs::create_dir_all(p).map_err(|e| KpError::from_io("No se pudo crear una carpeta de assets", &e))?;
    }
    let _ = std::fs::remove_file(dst);
    if std::fs::hard_link(src, dst).is_err() {
        std::fs::copy(src, dst).map_err(|e| KpError::from_io("No se pudo copiar un asset", &e))?;
    }
    Ok(())
}

/// Copia/enlaza todos los objetos del índice bajo `base/<ruta lógica>`. Devuelve cuántos materializó.
fn materialize_into(paths: &GamePaths, index: &IndexFile, base: &Path) -> KpResult<usize> {
    let mut done = 0;
    for (name, obj) in &index.objects {
        safe_rel(name, "assets.objects")?;
        let dst = base.join(name);
        if already_there(&dst, obj.size) {
            continue;
        }
        let src = object_path(paths, &obj.hash)?;
        if !src.is_file() {
            return Err(invalid(format!("Falta el asset '{name}' ({}) en assets/objects", obj.hash)));
        }
        link_or_copy(&src, &dst)?;
        done += 1;
    }
    Ok(done)
}

/// Índice `virtual: true` -> `assets/virtual/<id>/`.
pub fn materialize_virtual(paths: &GamePaths, id: &str, index: &IndexFile) -> KpResult<usize> {
    if !index.is_virtual {
        return Ok(0);
    }
    safe_component(id, "assetIndex.id")?;
    materialize_into(paths, index, &virtual_dir(paths, id))
}

/// Índice `map_to_resources: true` -> `<game_dir>/resources/`.
pub fn materialize_resources(paths: &GamePaths, index: &IndexFile, game_dir: &Path) -> KpResult<usize> {
    if !index.map_to_resources {
        return Ok(0);
    }
    materialize_into(paths, index, &game_dir.join("resources"))
}
