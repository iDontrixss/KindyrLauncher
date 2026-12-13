//! Adopción de las instancias del launcher Electron en el `InstanceStore` nuevo.
//!
//! Por defecto la adopción es EN SITIO: la instancia nueva solo guarda un `instance.json` y
//! apunta (`external_game_dir`) a la carpeta de juego existente, sin copiar nada. En Electron,
//! `versions/`, `libraries/` y `assets/` viven dentro de la carpeta de juego de cada instancia
//! (`launch/engine.js`: `minecraftRoot` es la raíz de XMCL), así que no hay directorios
//! compartidos que adoptar. Los datos de origen nunca se borran ni se modifican; en modo
//! `Move` solo se renombra la carpeta de juego (el Electron antiguo dejaría de verla).

use std::fs;
use std::path::{Path, PathBuf};

use kp_types::{KpError, KpResult};
use serde::Serialize;

use crate::instance::{derive_store_id, now_ms, Instance, InstanceStore, Loader};
use crate::is_safe_component;
use crate::legacy::{scan_legacy, LegacyInstance};

const GAME_DIR: &str = "minecraft";
const DEFAULT_MEMORY_MB: u32 = 2048;
const MIN_MEMORY_MB: u32 = 512;
const MAX_MEMORY_MB: u32 = 32768;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AdoptMode {
    /// Referencia la carpeta de juego existente (sin copiar).
    #[default]
    InPlace,
    /// Copia la carpeta de juego al store nuevo; el origen queda intacto.
    Copy,
    /// Renombra la carpeta de juego al store nuevo (mismo volumen). El origen deja de tenerla.
    Move,
}

#[derive(Debug, Clone)]
pub struct AdoptOptions {
    pub mode: AdoptMode,
    /// Solo estos ids de origen; `None` = todas.
    pub only_ids: Option<Vec<String>>,
    /// Memoria para instancias sin `memoryMaxMb` (Electron usa el ajuste global, que no se lee aquí).
    pub default_memory_mb: u32,
}

impl Default for AdoptOptions {
    fn default() -> Self {
        Self { mode: AdoptMode::InPlace, only_ids: None, default_memory_mb: DEFAULT_MEMORY_MB }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PlanAction {
    /// Se adoptará (la carpeta de juego existe).
    Adopt,
    /// Se adoptará, pero la carpeta de juego no existe: se creará una vacía en el store nuevo.
    AdoptEmpty,
    /// Ya adoptada antes con ese id nuevo; no se hará nada.
    AlreadyAdopted { new_id: String },
    /// No se puede adoptar (p. ej. loader sin versión resuelta).
    Unadoptable { reason: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedAdoption {
    pub legacy_id: String,
    pub name: String,
    /// Id preferido en el store nuevo (puede llevar sufijo `-N` si hay colisión al adoptar).
    pub target_id: String,
    pub action: PlanAction,
    pub game_dir: PathBuf,
    pub game_dir_exists: bool,
    pub version_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionPlan {
    pub items: Vec<PlannedAdoption>,
    /// Entradas ilegibles de instances.json (informadas, no abortan).
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptedInstance {
    pub legacy_id: String,
    pub new_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionFailure {
    pub legacy_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionReport {
    pub adopted: Vec<AdoptedInstance>,
    pub already_adopted: Vec<AdoptedInstance>,
    pub failed: Vec<AdoptionFailure>,
    pub skipped: Vec<String>,
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Id de perfil a lanzar. Prefiere el perfil que XMCL ya instaló (carpeta real en `versions/`).
fn resolve_version_id(li: &LegacyInstance) -> Result<String, String> {
    if li.loader == Loader::Vanilla {
        return Ok(li.mc_version.clone());
    }
    if let Some(id) = &li.xmcl_version_id {
        return Ok(id.clone());
    }
    let Some(lv) = li.loader_version.as_deref() else {
        return Err("loader sin versión resuelta (Electron la completa al primer uso)".into());
    };
    if !is_safe_component(&li.mc_version) || !is_safe_component(lv) {
        return Err("versión de Minecraft o de loader con caracteres no válidos".into());
    }
    let mc = &li.mc_version;
    Ok(match li.loader {
        Loader::Fabric => format!("fabric-loader-{lv}-{mc}"),
        Loader::Quilt => format!("quilt-loader-{lv}-{mc}"),
        Loader::Forge => format!("{mc}-forge-{lv}"),
        Loader::Neoforge => format!("neoforge-{lv}"),
        Loader::Vanilla => mc.clone(),
    })
}

fn find_adopted(existing: &[Instance], legacy_root: &Path, legacy_id: &str) -> Option<String> {
    existing
        .iter()
        .find(|i| {
            i.legacy_id.as_deref() == Some(legacy_id)
                && i.legacy_root.as_deref().is_some_and(|r| same_path(r, legacy_root))
        })
        .map(|i| i.id.clone())
}

/// Calcula qué se haría con cada instancia de `<legacy_root>/instances.json`. Solo lee.
/// `store` sirve para detectar las ya adoptadas (idempotencia).
pub fn plan_adoption(legacy_root: &Path, store: &InstanceStore) -> KpResult<AdoptionPlan> {
    let scan = scan_legacy(legacy_root)?;
    let existing = store.list()?;
    let mut plan = AdoptionPlan { items: Vec::new(), skipped: scan.skipped };
    for li in &scan.instances {
        let version = resolve_version_id(li);
        let action = if let Some(new_id) = find_adopted(&existing, legacy_root, &li.id) {
            PlanAction::AlreadyAdopted { new_id }
        } else if let Err(reason) = &version {
            PlanAction::Unadoptable { reason: reason.clone() }
        } else if li.game_dir_exists {
            PlanAction::Adopt
        } else {
            PlanAction::AdoptEmpty
        };
        plan.items.push(PlannedAdoption {
            legacy_id: li.id.clone(),
            name: li.name.clone(),
            target_id: derive_store_id(&li.id),
            action,
            game_dir: li.game_dir.clone(),
            game_dir_exists: li.game_dir_exists,
            version_id: version.ok(),
        });
    }
    Ok(plan)
}

/// Adopta las instancias de Electron en `store`. Idempotente; nunca borra datos de origen; una
/// instancia que falla se informa en `failed` sin abortar el resto.
pub fn adopt(legacy_root: &Path, store: &InstanceStore, opts: &AdoptOptions) -> KpResult<AdoptionReport> {
    let scan = scan_legacy(legacy_root)?;
    let plan = plan_adoption(legacy_root, store)?;
    let legacy_root_abs = std::path::absolute(legacy_root).unwrap_or_else(|_| legacy_root.to_path_buf());
    let mut report = AdoptionReport { skipped: plan.skipped.clone(), ..Default::default() };

    for item in &plan.items {
        if let Some(only) = &opts.only_ids {
            if !only.iter().any(|id| id == &item.legacy_id) {
                continue;
            }
        }
        let legacy_id = item.legacy_id.clone();
        match &item.action {
            PlanAction::AlreadyAdopted { new_id } => {
                report.already_adopted.push(AdoptedInstance { legacy_id, new_id: new_id.clone() });
            }
            PlanAction::Unadoptable { reason } => {
                report.failed.push(AdoptionFailure { legacy_id, reason: reason.clone() });
            }
            PlanAction::Adopt | PlanAction::AdoptEmpty => {
                let Some(li) = scan.instances.iter().find(|i| i.id == item.legacy_id) else { continue };
                let version_id = item.version_id.clone().unwrap_or_default();
                match adopt_one(store, &legacy_root_abs, li, &version_id, opts) {
                    Ok(instance) => report.adopted.push(AdoptedInstance { legacy_id, new_id: instance.id }),
                    Err(e) => report.failed.push(AdoptionFailure { legacy_id, reason: e.to_string() }),
                }
            }
        }
    }
    Ok(report)
}

fn adopt_one(
    store: &InstanceStore,
    legacy_root: &Path,
    li: &LegacyInstance,
    version_id: &str,
    opts: &AdoptOptions,
) -> KpResult<Instance> {
    let source = std::path::absolute(&li.game_dir).unwrap_or_else(|_| li.game_dir.clone());
    let in_place = opts.mode == AdoptMode::InPlace && li.game_dir_exists;
    let memory_mb = li
        .memory_mb
        .unwrap_or(opts.default_memory_mb)
        .clamp(MIN_MEMORY_MB, MAX_MEMORY_MB);

    let build = |id: &str| Instance {
        id: id.to_string(),
        name: li.name.clone(),
        mc_version: li.mc_version.clone(),
        loader: li.loader,
        loader_version: li.loader_version.clone(),
        version_id: version_id.to_string(),
        created_at: li.created_at_ms.unwrap_or_else(now_ms),
        memory_mb,
        external_game_dir: in_place.then(|| source.clone()),
        memory_min_mb: li.memory_min_mb,
        java_home: li.java_home.clone(),
        java_args: li.java_args.clone(),
        gpu_preference: None,
        icon: li.icon.clone(),
        icon_color: li.icon_color.clone(),
        version_type: li.version_type.clone(),
        kind: li.kind.clone(),
        modpack_source: li.source.clone(),
        modpack_project_id: li.modpack_project.clone(),
        modpack_slug: li.modpack_slug.clone(),
        modpack_version_id: li.modpack_version_id.clone(),
        updated_at: li.updated_at_ms,
        last_played_ms: None,
        play_time_ms: None,
        legacy_id: Some(li.id.clone()),
        legacy_root: Some(legacy_root.to_path_buf()),
        source: None,
        damaged: None,
        repaired: false,
    };

    let finish = |dir: &Path| -> KpResult<()> {
        let target = dir.join(GAME_DIR);
        if !li.game_dir_exists {
            return InstanceStore::create_game_skeleton(dir);
        }
        match opts.mode {
            AdoptMode::InPlace => Ok(()),
            AdoptMode::Copy => {
                if target.starts_with(&source) {
                    return Err(KpError::new(
                        kp_types::ErrorCode::InstanceInvalid,
                        "El destino queda dentro de la carpeta de origen; no se puede copiar",
                    ));
                }
                copy_dir_all(&source, &target)
            }
            AdoptMode::Move => fs::rename(&source, &target)
                .map_err(|e| KpError::from_io("No se pudo mover la carpeta de juego", &e)),
        }
    };

    store.adopt_with(&derive_store_id(&li.id), build, finish)
}

/// Copia recursiva sin seguir enlaces simbólicos (se omiten).
fn copy_dir_all(from: &Path, to: &Path) -> KpResult<()> {
    fs::create_dir_all(to).map_err(|e| KpError::from_io("No se pudo crear la carpeta de destino", &e))?;
    let rd = fs::read_dir(from).map_err(|e| KpError::from_io("No se pudo leer la carpeta de origen", &e))?;
    for entry in rd {
        let entry = entry.map_err(|e| KpError::from_io("No se pudo leer la carpeta de origen", &e))?;
        let kind = entry.file_type().map_err(|e| KpError::from_io("No se pudo leer la carpeta de origen", &e))?;
        let dest = to.join(entry.file_name());
        if kind.is_dir() {
            copy_dir_all(&entry.path(), &dest)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &dest).map_err(|e| KpError::from_io("No se pudo copiar un archivo", &e))?;
        }
    }
    Ok(())
}
