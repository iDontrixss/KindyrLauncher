//! Identificación de archivos y tipo de modpack: lectura de `.mrpack`/`.zip` y registro de mods
//! reconocidos en Modrinth dentro del manifiesto de contenido.

use std::fs::File;
use std::path::Path;

use kp_types::{ErrorCode, KpError, KpResult};

use crate::{with_manifest, InstalledMod, MANIFEST_VERSION};

/// Tipo de paquete según sus entradas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackKind {
    Modrinth,
    CurseForge,
    Unknown,
}

/// Detecta si el archivo es un `.mrpack` (tiene `modrinth.index.json`) o un modpack de CurseForge (`manifest.json`).
pub fn pack_kind(path: &Path) -> KpResult<PackKind> {
    let file = File::open(path).map_err(|e| KpError::from_io("No se pudo leer el archivo", &e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| {
        KpError::new(ErrorCode::InvalidMetadata, "El archivo no es un .mrpack o .zip válido.").with_detail(e.to_string())
    })?;
    if zip.by_name("modrinth.index.json").is_ok() {
        return Ok(PackKind::Modrinth);
    }
    if zip.by_name("manifest.json").is_ok() {
        return Ok(PackKind::CurseForge);
    }
    Ok(PackKind::Unknown)
}

/// Resultado de clasificar un `.jar`/`.zip` por su contenido. `kind`: mod, modpack, resourcepack,
/// shader, datapack o unknown. `loader` solo en mods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sniffed {
    pub kind: &'static str,
    pub loader: Option<&'static str>,
}

/// Tope de lectura de `pack.mcmeta` (como Kindyr).
const PACK_MCMETA_MAX_BYTES: u64 = 64 * 1024;

/// Descriptores de mod por prioridad (un jar multi-loader trae varios): (entrada en minúsculas, loader).
const JAR_MARKERS: [(&str, &str); 6] = [
    ("meta-inf/neoforge.mods.toml", "neoforge"),
    ("meta-inf/mods.toml", "forge"),
    ("fabric.mod.json", "fabric"),
    ("quilt.mod.json", "quilt"),
    ("meta-inf/quilt.mod.json", "quilt"),
    ("mcmod.info", "forge-legacy"),
];

/// Clasifica por contenido como `classifyContentFile` de Kindyr: un `.jar` es mod si trae un descriptor
/// reconocido; un `.zip` es modpack, resource pack, datapack o shader según sus entradas. No extrae
/// nada: solo lista nombres y lee `pack.mcmeta`. Falla si el archivo no es un ZIP legible.
pub fn classify_content(path: &Path, is_jar: bool) -> KpResult<Sniffed> {
    use std::io::Read;
    let file = File::open(path).map_err(|e| KpError::from_io("No se pudo leer el archivo", &e))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| KpError::new(ErrorCode::InvalidMetadata, "El archivo no es un ZIP legible.").with_detail(e.to_string()))?;
    let names: Vec<String> = zip.file_names().filter_map(|n| n.ok()).map(|n| n.into_owned()).collect();
    let lowered: Vec<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
    let has = |entry: &str| lowered.iter().any(|n| n == entry);
    if is_jar {
        for (marker, loader) in JAR_MARKERS {
            if has(marker) {
                return Ok(Sniffed { kind: "mod", loader: Some(loader) });
            }
        }
        return Ok(Sniffed { kind: "unknown", loader: None });
    }
    // Un modpack completo nunca es contenido individual.
    if has("modrinth.index.json") || has("manifest.json") {
        return Ok(Sniffed { kind: "modpack", loader: None });
    }
    if let Some(idx) = lowered.iter().position(|n| n == "pack.mcmeta") {
        let mut raw: Vec<u8> = Vec::new();
        let read = zip.by_name(&names[idx]).ok().map(|entry| entry.take(PACK_MCMETA_MAX_BYTES).read_to_end(&mut raw));
        let format_ok = matches!(read, Some(Ok(_)))
            && serde_json::from_slice::<serde_json::Value>(&raw)
                .ok()
                .map(|meta| meta["pack"]["pack_format"].is_number() || meta["pack"]["pack_format"].is_string())
                .unwrap_or(false);
        if !format_ok {
            return Ok(Sniffed { kind: "unknown", loader: None });
        }
        // `pack.mcmeta` lo comparten resource packs y datapacks: decide el árbol.
        let has_assets = lowered.iter().any(|n| n.starts_with("assets/"));
        let has_data = lowered.iter().any(|n| n.starts_with("data/"));
        let kind = if !has_assets && has_data { "datapack" } else { "resourcepack" };
        return Ok(Sniffed { kind, loader: None });
    }
    if lowered.iter().any(|n| n.starts_with("shaders/") && n.len() > "shaders/".len()) {
        return Ok(Sniffed { kind: "shader", loader: None });
    }
    Ok(Sniffed { kind: "unknown", loader: None })
}

/// Registra un contenido reconocido en Modrinth (su archivo ya está en su carpeta). Si ya hay una
/// entrada de ese tipo con ese archivo, no hace nada.
pub fn adopt_mod(game_dir: &Path, entry: InstalledMod) -> KpResult<()> {
    with_manifest(game_dir, |manifest| {
        if manifest.mods.iter().any(|m| m.filename == entry.filename && m.kind_key() == entry.kind_key()) {
            return Ok(());
        }
        manifest.version = MANIFEST_VERSION;
        manifest.mods.push(entry);
        Ok(())
    })
}
