//! Modelo tipado de los JSON de versión (formato de Mojang y perfiles de Fabric).
//! Todos los campos son opcionales a nivel serde: la validación con nombre de campo
//! se hace al fusionar la cadena de herencia.

use std::collections::HashMap;

use kp_types::{ErrorCode, KpError, KpResult};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct VersionJson {
    pub id: Option<String>,
    #[serde(rename = "inheritsFrom")]
    pub inherits_from: Option<String>,
    #[serde(rename = "mainClass")]
    pub main_class: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub arguments: Option<Arguments>,
    #[serde(rename = "minecraftArguments")]
    pub minecraft_arguments: Option<String>,
    pub libraries: Vec<Library>,
    #[serde(rename = "assetIndex")]
    pub asset_index: Option<AssetIndexRef>,
    pub assets: Option<String>,
    #[serde(rename = "javaVersion")]
    pub java_version: Option<JavaVersion>,
    pub downloads: Option<Downloads>,
    pub logging: Option<Logging>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Arguments {
    pub game: Vec<ArgEntry>,
    pub jvm: Vec<ArgEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ArgEntry {
    Plain(String),
    Ruled { rules: Vec<Rule>, value: OneOrMany },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rule {
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct OsRule {
    pub name: Option<String>,
    pub arch: Option<String>,
    #[allow(dead_code)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibDownloads>,
    /// Base del repositorio maven (perfiles de Fabric).
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub natives: Option<HashMap<String, String>>,
    #[serde(default)]
    pub extract: Option<Extract>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Extract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LibDownloads {
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: Option<HashMap<String, Artifact>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Artifact {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetIndexRef {
    pub id: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JavaVersion {
    #[serde(rename = "majorVersion")]
    pub major_version: u32,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Downloads {
    pub client: Option<FileRef>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FileRef {
    #[serde(default)]
    pub id: Option<String>,
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Logging {
    pub client: Option<LogClient>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LogClient {
    pub argument: String,
    pub file: FileRef,
}

pub fn parse_version_json(bytes: &[u8], what: &str) -> KpResult<VersionJson> {
    serde_json::from_slice::<VersionJson>(bytes).map_err(|e| {
        KpError::new(ErrorCode::InvalidMetadata, format!("JSON de versión inválido ({what})"))
            .with_detail(e.to_string())
    })
}

// ------------------------------------------------------------------ reglas

pub fn current_os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

/// Arquitectura de la que se eligen los natives por defecto: la del binario del launcher.
pub fn host_arch() -> &'static str {
    std::env::consts::ARCH
}

/// `arch` es la arquitectura objetivo (la del Java que se va a usar): `x86_64`, `aarch64` o `x86`; también
/// se aceptan los alias de `os.arch` (`amd64`, `arm64`, ...). La regla de Mojang `os.arch` se compara con ella.
fn arch_matches(rule_arch: &str, arch: &str) -> bool {
    match arch {
        "x86" => rule_arch == "x86",
        "x86_64" | "amd64" | "x64" => rule_arch == "x86_64" || rule_arch == "amd64",
        "aarch64" | "arm64" => rule_arch == "arm64" || rule_arch == "aarch64",
        other => rule_arch == other,
    }
}

fn rule_matches(r: &Rule, arch: &str) -> bool {
    if let Some(os) = &r.os {
        if let Some(n) = &os.name {
            if n != current_os() {
                return false;
            }
        }
        if let Some(a) = &os.arch {
            if !arch_matches(a, arch) {
                return false;
            }
        }
        // `os.version` (regex) no se evalúa en el prototipo: se considera cumplida.
    }
    if let Some(f) = &r.features {
        // Todas las features valen false: la regla solo casa si exige false.
        if f.values().any(|required| *required) {
            return false;
        }
    }
    true
}

/// Sin reglas -> se permite; si hay, gana la última que casa (por defecto denegado). Evalúa `os.arch` contra
/// la arquitectura objetivo `arch` (ver `arch_matches`).
pub fn rules_allow_for_arch(rules: &[Rule], arch: &str) -> bool {
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for r in rules {
        if rule_matches(r, arch) {
            allowed = r.action == "allow";
        }
    }
    allowed
}
