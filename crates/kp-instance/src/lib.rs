//! Gestión de instancias de Minecraft y perfiles de loader (Fabric, Quilt) para el prototipo.
//! Depende solo de `kp-types` y `kp-download`.

mod adopt;
pub mod external;
mod fabric;
mod instance;
mod legacy;
mod quilt;
#[cfg(test)]
mod test_support;

pub use fabric::{fabric_loader_versions, fabric_loader_versions_from, install_fabric_profile, install_fabric_profile_from, FabricLoader};
pub use quilt::{install_quilt_profile, install_quilt_profile_from, quilt_loader_versions, quilt_loader_versions_from, QuiltLoader};
pub use instance::{Instance, InstanceStore, Loader};
pub use adopt::{
    adopt, plan_adoption, AdoptMode, AdoptOptions, AdoptedInstance, AdoptionFailure, AdoptionPlan,
    AdoptionReport, PlanAction, PlannedAdoption,
};
pub use legacy::{scan_legacy, LegacyInstance, LegacyScan};

/// Nombre seguro para usarlo como componente de ruta y de URL: [A-Za-z0-9._+-], sin empezar
/// por '.', de 1 a 128 caracteres. Impide separadores de ruta y `..`.
pub(crate) fn is_safe_component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('.')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
}
