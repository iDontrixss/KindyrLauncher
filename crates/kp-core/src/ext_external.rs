//! Importación de instancias desde otros launchers para la interfaz de Kindyr (Electron:
//! `external-launchers/ipc.js`). La lógica de detección y copia vive en `kp_instance::external`;
//! aquí se valida lo que llega de la interfaz, igual que el original.

use std::path::{Path, PathBuf};

use kp_instance::external::{self, ExternalIcon, ExternalListing, ExternalProgress, ImportSelection, ImportSpec, LauncherInfo, LAUNCHER_IDS};
use kp_instance::Loader;
use kp_types::{CancelToken, ErrorCode, KpError, KpResult, NullSink};
use serde::Serialize;

use crate::Core;

/// Límites del original: nombre de hasta 96 caracteres, versión de Minecraft de hasta 32 y del loader de 64.
const MAX_IMPORT_NAME: usize = 96;
const MAX_MC_LEN: usize = 32;
const MAX_LOADER_VERSION_LEN: usize = 64;

/// Petición de importación ya tomada de la interfaz (sin validar).
#[derive(Debug, Clone)]
pub struct ExternalImportRequest {
    pub launcher_id: String,
    pub game_dir: String,
    pub name: String,
    pub minecraft_version: String,
    pub loader: String,
    pub loader_version: Option<String>,
    pub selection: ImportSelection,
    /// Icono que el listado ofreció para la instancia (`ExternalEntry::icon`). La interfaz lo devuelve tal cual.
    pub icon: Option<ExternalIcon>,
}

/// Resultado de una importación correcta (forma de `copyExternalInstance`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalImported {
    pub instance_id: String,
    pub name: String,
    pub dest_dir: String,
    pub minecraft_root: String,
    pub copied_bytes: u64,
    /// Entradas no copiadas (enlaces o uniones no seguidos, tipos no soportados): K-32.
    pub skipped: Vec<String>,
}

fn invalid(msg: &str) -> KpError {
    KpError::new(ErrorCode::InstanceInvalid, msg)
}

/// `^\d+\.\d+(\.\d+)?$` sin regex.
fn is_mc_version(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    (parts.len() == 2 || parts.len() == 3) && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

impl Core {
    /// Launchers soportados con sus raíces candidatas (`external-detect`).
    pub fn external_detect(&self) -> Vec<LauncherInfo> {
        external::detect_all()
    }

    /// Lista las instancias de un launcher. Sin `root_override` se usa la primera raíz que exista.
    pub fn external_scan(&self, launcher_id: &str, root_override: Option<&str>) -> ExternalListing {
        if !LAUNCHER_IDS.contains(&launcher_id) {
            return ExternalListing::failed(None, "Launcher no válido.");
        }
        let root: PathBuf = match root_override.map(str::trim).filter(|s| !s.is_empty()) {
            Some(text) => match external::valid_dir(text) {
                Some(p) => p,
                None => return ExternalListing::failed(None, "Carpeta no válida."),
            },
            None => match external::detect_roots(launcher_id).into_iter().find(|r| r.exists) {
                Some(found) => PathBuf::from(found.root),
                None => {
                    let label = external::label(launcher_id).unwrap_or(launcher_id);
                    return ExternalListing::failed(None, format!("{label} no encontrado. Elige la carpeta manualmente."));
                }
            },
        };
        external::list_instances(launcher_id, &root)
    }

    /// Memoria máxima global (`maxRamMb` de settings.json), si es válida. Sin ella, el llamador usa 4096.
    fn global_import_memory_mb(&self) -> Option<u32> {
        self.settings_get()
            .ok()?
            .get("maxRamMb")
            .and_then(|v| v.as_u64())
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| (external::MIN_MEMORY_MB..=external::MAX_MEMORY_MB).contains(v))
    }

    /// Instala Forge o NeoForge como `create_instance`: juego base, Java adecuado y el instalador oficial.
    /// Sin versión pedida usa la más nueva. Devuelve `(id de versión, versión del loader)`.
    async fn install_forge_for_import(&self, loader: Loader, mc: &str, requested: Option<&str>, cancel: &CancelToken) -> KpResult<(String, String)> {
        let kind = if loader == Loader::Forge { kp_forge::ForgeKind::Forge } else { kp_forge::ForgeKind::NeoForge };
        kp_minecraft::install_version(&self.dl, &self.paths, mc, &NullSink, cancel).await?;
        cancel.check()?;
        let vanilla = kp_minecraft::resolve_version(&self.paths, mc)?;
        let java = self.ensure_java(&vanilla, &NullSink, cancel).await?;
        let version = match requested {
            Some(v) => v.to_string(),
            None => kp_forge::loader_versions(&self.dl, &self.paths.root, kind, mc)
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| KpError::new(ErrorCode::InvalidMetadata, format!("No hay versiones de {kind:?} para Minecraft {mc}.")))?,
        };
        let id = kp_forge::install(&self.dl, &self.paths.root, &java.executable, kind, mc, Some(&version), &NullSink, cancel).await?;
        cancel.check()?;
        kp_minecraft::install_version(&self.dl, &self.paths, &id, &NullSink, cancel).await?;
        Ok((id, version))
    }

    /// Importa la carpeta de juego de otro launcher como instancia nueva. Nunca toca el origen.
    /// Forge y NeoForge se instalan igual que en `create_instance` (instalador oficial con Java adecuado).
    pub async fn external_import(
        &self,
        req: &ExternalImportRequest,
        progress: &(dyn Fn(ExternalProgress) + Sync),
        cancel: &CancelToken,
    ) -> KpResult<ExternalImported> {
        let bad = || invalid("Datos de importación no válidos.");
        if !LAUNCHER_IDS.contains(&req.launcher_id.as_str()) {
            return Err(bad());
        }
        let name = req.name.trim();
        if name.is_empty() || name.chars().count() > MAX_IMPORT_NAME {
            return Err(bad());
        }
        let mc = req.minecraft_version.trim();
        if mc.is_empty() || mc.len() > MAX_MC_LEN || !is_mc_version(mc) {
            return Err(invalid("Versión de Minecraft no válida."));
        }
        let loader = match req.loader.as_str() {
            "vanilla" => Loader::Vanilla,
            "fabric" => Loader::Fabric,
            "quilt" => Loader::Quilt,
            "forge" => Loader::Forge,
            "neoforge" => Loader::Neoforge,
            _ => return Err(invalid("Loader no válido.")),
        };
        let loader_version = match req.loader_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            _ if loader == Loader::Vanilla => None,
            Some(v) if v.len() <= MAX_LOADER_VERSION_LEN => Some(v.to_string()),
            Some(_) => return Err(invalid("Loader no válido.")),
            None => None,
        };

        // Perfil del loader: se instala de la misma forma que al crear una instancia; vanilla usa la versión de MC.
        let (version_id, resolved_loader_version) = match loader {
            Loader::Vanilla => (mc.to_string(), None),
            Loader::Fabric => {
                let id = kp_instance::install_fabric_profile(
                    &self.dl,
                    &self.paths.versions_dir(),
                    &self.paths.meta_dir(),
                    mc,
                    loader_version.as_deref(),
                )
                .await?;
                (id, loader_version.clone())
            }
            Loader::Quilt => {
                let id = kp_instance::install_quilt_profile(
                    &self.dl,
                    &self.paths.versions_dir(),
                    &self.paths.meta_dir(),
                    mc,
                    loader_version.as_deref(),
                )
                .await?;
                (id, loader_version.clone())
            }
            _ => {
                let (id, version) = self.install_forge_for_import(loader, mc, loader_version.as_deref(), cancel).await?;
                (id, Some(version))
            }
        };
        cancel.check()?;

        // Memoria: la que guarde el launcher de origen; si no, el ajuste global `maxRamMb`; si no, 4096.
        let game_dir = Path::new(req.game_dir.trim());
        let memory_mb = external::source_memory_mb(&req.launcher_id, game_dir)
            .or_else(|| self.global_import_memory_mb())
            .unwrap_or(external::DEFAULT_IMPORT_MEMORY_MB);

        let spec = ImportSpec {
            name: name.to_string(),
            mc_version: mc.to_string(),
            loader,
            loader_version: if loader == Loader::Vanilla { None } else { resolved_loader_version },
            version_id,
            source: Some(format!("external:{}", req.launcher_id)),
            memory_mb,
        };
        // La copia es E/S de disco pesada y va en un hilo bloqueante. `InstanceStore` no es `Clone` y solo guarda
        // la raíz: se abre de nuevo sobre la misma carpeta. Los avisos de progreso vuelven por un canal y se
        // entregan aquí, en la tarea async, al mismo callback que recibió este método.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ExternalProgress>();
        let root = self.instances.root().to_path_buf();
        let game_dir_job = game_dir.to_path_buf();
        let selection = req.selection;
        let cancel_job = cancel.clone();
        let job = tokio::task::spawn_blocking(move || {
            let store = kp_instance::InstanceStore::new(root);
            external::import_copy(&store, &spec, &game_dir_job, &selection, &|p| {
                let _ = tx.send(p);
            }, &cancel_job)
        });
        while let Some(p) = rx.recv().await {
            progress(p);
        }
        let done = job
            .await
            .map_err(|e| KpError::new(ErrorCode::Unknown, "La importación se interrumpió.").with_detail(e.to_string()))??;
        let dir = self.instances.instance_path(&done.instance.id)?;
        // La foto de la instancia en el launcher de origen. Es opcional: si no se puede, la importación vale igual y el
        // motivo se anota con lo demás que no se copió.
        let mut skipped = done.skipped.clone();
        if let Some(icon) = &req.icon {
            if let Err(reason) = self.apply_external_icon(&done.instance.id, icon) {
                skipped.push(format!("Icono no importado: {reason}"));
            }
        }
        Ok(ExternalImported {
            instance_id: done.instance.id.clone(),
            name: done.instance.name.clone(),
            dest_dir: dir.to_string_lossy().into_owned(),
            minecraft_root: dir.join("minecraft").to_string_lossy().into_owned(),
            copied_bytes: done.copied_bytes,
            skipped,
        })
    }
}
