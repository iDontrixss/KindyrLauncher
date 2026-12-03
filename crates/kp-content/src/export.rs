//! Exportación a `.mrpack` (formato Modrinth) como la hace Kindyr: `modrinth.index.json` con los
//! archivos de Modrinth reconocidos por hash, y `overrides/` con el resto de las carpetas de la instancia.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use kp_types::{ErrorCode, KpError, KpResult};
use serde::Serialize;
use sha2::{Digest, Sha512};

/// Carpetas de la instancia que se exportan como overrides. Los mundos no se exportan (como en Kindyr).
pub const OVERRIDE_DIRS: [&str; 6] = ["mods", "plugins", "datapacks", "config", "resourcepacks", "shaderpacks"];
/// Tope por archivo y total de overrides (como Kindyr).
const MAX_OVERRIDE_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_OVERRIDE_TOTAL_BYTES: u64 = 500 * 1024 * 1024;

/// SHA-512 en hexadecimal de un archivo, leído en bloques.
pub fn sha512_file(path: &Path) -> KpResult<String> {
    let mut file = File::open(path).map_err(|e| KpError::from_io("No se pudo leer el archivo", &e))?;
    let mut hasher = Sha512::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| KpError::from_io("No se pudo leer el archivo", &e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn zip_err(e: impl std::fmt::Display) -> KpError {
    KpError::new(ErrorCode::Disk, "No se pudo escribir el modpack").with_detail(e.to_string())
}

fn io_err(e: io::Error) -> KpError {
    KpError::from_io("No se pudo escribir el modpack", &e)
}

/// Archivo que no entró en el `.mrpack`, con el motivo (para mostrarlo al usuario).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedFile {
    /// Ruta relativa a la carpeta del juego, con `/`.
    pub path: String,
    pub reason: String,
}

/// Resultado de la exportación: overrides escritos y lo que se omitió (nada se omite en silencio).
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReport {
    pub written: usize,
    pub skipped: Vec<SkippedFile>,
}

struct Budget {
    written: usize,
    total_bytes: u64,
    skipped: Vec<SkippedFile>,
}

impl Budget {
    fn skip(&mut self, path: &str, reason: impl Into<String>) {
        self.skipped.push(SkippedFile { path: path.to_string(), reason: reason.into() });
    }
}

/// ¿Es `config/...` un archivo que por su nombre suele guardar credenciales? Criterio: un `.mrpack` se
/// comparte (es el uso principal de exportar) y varios mods guardan en `config/` claves de API, contraseñas o
/// tokens de servicios de terceros. Se excluyen por nombre (sin distinguir mayúsculas): los que contienen
/// `token`, `secret`, `password`/`passwd`, `credential` o `apikey`/`api_key`/`api-key`, y los de extensión
/// `.key`/`.pem`/`.p12`/`.pfx`. Es heurístico (puede omitir un config legítimo, p. ej. de un mod llamado «secret…»):
/// por eso lo omitido se informa en `ExportReport::skipped`.
fn is_sensitive_config(rel: &str, name: &str) -> bool {
    if !rel.starts_with("config/") {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    const PARTS: [&str; 7] = ["token", "secret", "password", "passwd", "credential", "apikey", "api_key"];
    const EXTS: [&str; 4] = [".key", ".pem", ".p12", ".pfx"];
    PARTS.iter().any(|p| lower.contains(p)) || lower.contains("api-key") || EXTS.iter().any(|e| lower.ends_with(e))
}

/// Escribe el `.mrpack` en `dest`. `index` es `modrinth.index.json`. Se hacen overrides de los archivos
/// de `OVERRIDE_DIRS` cuya ruta relativa (con `/`) no esté en `verified`. Los enlaces simbólicos se omiten.
/// Devuelve cuántos overrides se escribieron. Si algo falla, borra el archivo a medias.
/// Para saber también qué se omitió usa `write_mrpack_report`.
pub fn write_mrpack(dest: &Path, index: &[u8], game_dir: &Path, verified: &HashSet<String>) -> KpResult<usize> {
    Ok(write_mrpack_report(dest, index, game_dir, verified)?.written)
}

/// Como `write_mrpack`, pero informa de los archivos omitidos (nombre no UTF-8, ilegible o en uso, mayor que el
/// tope, fuera del presupuesto total, enlace simbólico, nombre sensible en `config/`).
///
/// Se escribe a un temporal junto al destino y se renombra al final: si falla o se cancela, un `.mrpack`
/// anterior en `dest` queda intacto. El propio `dest` y su temporal nunca se incluyen en el pack aunque estén
/// dentro de la carpeta exportada.
pub fn write_mrpack_report(dest: &Path, index: &[u8], game_dir: &Path, verified: &HashSet<String>) -> KpResult<ExportReport> {
    let tmp = temp_path(dest);
    let file = File::create(&tmp).map_err(|e| KpError::from_io("No se pudo crear el modpack", &e))?;
    // Rutas (canónicas) que no deben entrar en el pack: el destino y su temporal.
    let exclude: Vec<PathBuf> = [dest, tmp.as_path()].iter().filter_map(|p| canonical(p)).collect();
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut budget = Budget { written: 0, total_bytes: 0, skipped: Vec::new() };
    let result = write_entries(&mut zip, options, index, game_dir, verified, &exclude, &mut budget)
        .and_then(|()| zip.finish().map(|_| ()).map_err(zip_err));
    let result = result.and_then(|()| fs::rename(&tmp, dest).map_err(|e| KpError::from_io("No se pudo guardar el modpack", &e)));
    match result {
        Ok(()) => Ok(ExportReport { written: budget.written, skipped: budget.skipped }),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Temporal junto al destino (`<dest>.part`), en la misma carpeta para que el `rename` sea atómico.
fn temp_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    dest.with_file_name(name)
}

/// Ruta canónica de un archivo, exista o no (canónica de la carpeta + nombre), para compararla con la del recorrido.
fn canonical(path: &Path) -> Option<PathBuf> {
    if let Ok(c) = fs::canonicalize(path) {
        return Some(c);
    }
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    Some(fs::canonicalize(parent).ok()?.join(path.file_name()?))
}

fn write_entries(
    zip: &mut zip::ZipWriter<File>,
    options: zip::write::SimpleFileOptions,
    index: &[u8],
    game_dir: &Path,
    verified: &HashSet<String>,
    exclude: &[PathBuf],
    budget: &mut Budget,
) -> KpResult<()> {
    zip.start_file("modrinth.index.json", options).map_err(zip_err)?;
    zip.write_all(index).map_err(io_err)?;
    for dir in OVERRIDE_DIRS {
        let root = game_dir.join(dir);
        if root.is_dir() {
            walk(zip, options, &root, dir, verified, exclude, budget)?;
        }
    }
    Ok(())
}

/// Recorre `path` (ruta relativa `rel`, con `/`) y añade sus archivos como `overrides/<rel>`.
fn walk(
    zip: &mut zip::ZipWriter<File>,
    options: zip::write::SimpleFileOptions,
    path: &Path,
    rel: &str,
    verified: &HashSet<String>,
    exclude: &[PathBuf],
    budget: &mut Budget,
) -> KpResult<()> {
    let entries = match fs::read_dir(path) {
        Ok(e) => e,
        Err(e) => {
            budget.skip(rel, format!("carpeta ilegible: {e}"));
            return Ok(());
        }
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            budget.skip(&format!("{rel}/{}", entry.file_name().to_string_lossy()), "nombre que no es UTF-8");
            continue;
        };
        let full = entry.path();
        let child_rel = format!("{rel}/{name}");
        let Ok(meta) = fs::symlink_metadata(&full) else {
            budget.skip(&child_rel, "no se pudo leer su información");
            continue;
        };
        if meta.file_type().is_symlink() {
            budget.skip(&child_rel, "enlace simbólico");
            continue;
        }
        if meta.is_dir() {
            walk(zip, options, &full, &child_rel, verified, exclude, budget)?;
            continue;
        }
        if !meta.is_file() || verified.contains(&child_rel) {
            continue;
        }
        // El destino del pack (y su temporal) pueden estar dentro de la carpeta exportada: no se copian a sí mismos.
        // Solo se canonicaliza si el nombre puede coincidir (barato).
        if exclude.iter().any(|e| e.file_name().is_some_and(|n| n == entry.file_name().as_os_str()))
            && canonical(&full).is_some_and(|c| exclude.contains(&c))
        {
            continue;
        }
        if is_sensitive_config(&child_rel, &name) {
            budget.skip(&child_rel, "nombre típico de credenciales (token, secret, password, key…)");
            continue;
        }
        let size = meta.len();
        if size > MAX_OVERRIDE_FILE_BYTES {
            budget.skip(&child_rel, "supera el tope por archivo (512 MB)");
            continue;
        }
        if budget.total_bytes + size > MAX_OVERRIDE_TOTAL_BYTES {
            budget.skip(&child_rel, "supera el tope total de overrides (500 MB)");
            continue;
        }
        let src = match File::open(&full) {
            Ok(f) => f,
            Err(e) => {
                budget.skip(&child_rel, format!("no se pudo abrir (¿en uso?): {e}"));
                continue;
            }
        };
        zip.start_file(format!("overrides/{child_rel}"), options).map_err(zip_err)?;
        // Se copia como mucho lo que medía al abrirlo: un archivo que crece mientras tanto no rompe el tope.
        let copied = io::copy(&mut src.take(size), zip).map_err(io_err)?;
        budget.total_bytes += copied;
        budget.written += 1;
    }
    Ok(())
}
