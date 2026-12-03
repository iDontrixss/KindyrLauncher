//! Fusión de la cadena `inheritsFrom` y resolución del classpath y los argumentos.

use std::collections::HashSet;
use std::path::PathBuf;

use kp_types::{ErrorCode, KpError, KpResult};

use crate::model::*;
use crate::policy::{self, is_blocked_jvm_arg, valid_main_class};
use crate::{GamePaths, ResolvedVersion};

pub const MAX_CHAIN: usize = 16;
pub const DEFAULT_LIBRARIES_BASE: &str = "https://libraries.minecraft.net/";

pub fn invalid(msg: impl Into<String>) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, msg)
}

/// Componente de ruta seguro (id de versión, id de archivo): sin separadores ni `..`.
pub fn safe_component(s: &str, what: &str) -> KpResult<()> {
    let bad = s.is_empty()
        || s == "."
        || s == ".."
        || s.chars().any(|c| c == '/' || c == '\\' || c == ':' || c.is_control());
    if bad {
        return Err(invalid(format!("Valor no permitido en {what}: '{s}'")));
    }
    Ok(())
}

/// Ruta relativa segura (separador `/`): sin absolutas, `..` ni letras de unidad.
pub fn safe_rel(s: &str, what: &str) -> KpResult<()> {
    let bad = s.is_empty()
        || s.starts_with('/')
        || s.chars().any(|c| c == '\\' || c == ':' || c.is_control())
        || s.split('/').any(|c| c == ".." || c.is_empty());
    if bad {
        return Err(invalid(format!("Ruta no permitida en {what}: '{s}'")));
    }
    Ok(())
}

/// Biblioteca efectiva (ya filtrada por reglas) con todo lo necesario para descargarla.
#[derive(Debug, Clone)]
pub struct LibEntry {
    pub key: String,
    /// Ruta relativa dentro de `libraries/` (separador `/`).
    pub path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

/// Resultado de fusionar la cadena hijo -> padre.
#[derive(Debug, Clone)]
pub struct Merged {
    pub id: String,
    pub jar_id: String,
    pub client: Option<FileRef>,
    pub main_class: String,
    pub java_major: Option<u32>,
    pub asset_index_id: String,
    pub asset_index: Option<AssetIndexRef>,
    pub libs: Vec<LibEntry>,
    pub natives: Vec<NativeEntry>,
    pub jvm: Vec<String>,
    pub game: Vec<String>,
    pub log: Option<LogClient>,
    pub version_type: String,
    /// Argumentos JVM del JSON descartados por la lista negra (`policy::is_blocked_jvm_arg`); la instalación
    /// los avisa en el log. Al lanzar (sin red ni receptor de eventos) se descartan sin aviso.
    pub dropped_args: Vec<String>,
}

/// Coordenada maven -> (clave de duplicado `grupo:artefacto[:clasificador]`, ruta relativa).
pub fn maven_parts(name: &str) -> KpResult<(String, String)> {
    let (coord, ext) = match name.split_once('@') {
        Some((c, e)) => (c, e),
        None => (name, "jar"),
    };
    let p: Vec<&str> = coord.split(':').collect();
    if p.len() < 3 || p.iter().any(|s| s.is_empty()) {
        return Err(invalid(format!("Coordenada maven inválida en libraries[].name: '{name}'")));
    }
    let (group, artifact, version) = (p[0], p[1], p[2]);
    let classifier = p.get(3).copied();
    let mut file = format!("{artifact}-{version}");
    let mut key = format!("{group}:{artifact}");
    if let Some(c) = classifier {
        file.push('-');
        file.push_str(c);
        key.push(':');
        key.push_str(c);
    }
    file.push('.');
    file.push_str(ext);
    Ok((key, format!("{}/{artifact}/{version}/{file}", group.replace('.', "/"))))
}

/// Jar de natives (clasificador) que se descarga a `libraries/` y se extrae a `natives/<id>/`.
#[derive(Debug, Clone)]
pub struct NativeEntry {
    pub path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub exclude: Vec<String>,
}

/// Sustituye `${arch}` (32/64) del nombre del clasificador, según los bits de la arquitectura objetivo.
fn classifier_name(template: &str, arch: &str) -> String {
    let bits = if matches!(arch, "x86" | "i386" | "i486" | "i586" | "i686") { "32" } else { "64" };
    template.replace("${arch}", bits)
}

/// Natives de la biblioteca para el SO actual (formato antiguo) y la arquitectura objetivo, si los tiene.
fn native_entry(lib: &Library, arch: &str) -> KpResult<Option<NativeEntry>> {
    let Some(template) = lib.natives.as_ref().and_then(|n| n.get(current_os())) else {
        return Ok(None);
    };
    let classifier = classifier_name(template, arch);
    safe_component(&classifier, "libraries[].natives")?;
    let explicit = lib.downloads.as_ref().and_then(|d| d.classifiers.as_ref());
    let art = match explicit {
        Some(map) => Some(map.get(&classifier).ok_or_else(|| {
            invalid(format!(
                "La biblioteca '{}' no declara el clasificador '{classifier}' en downloads.classifiers: no soportado en el prototipo",
                lib.name
            ))
        })?),
        None => None,
    };
    let (_, derived) = maven_parts(&format!(
        "{}:{classifier}",
        lib.name.split('@').next().unwrap_or(&lib.name).split(':').take(3).collect::<Vec<_>>().join(":")
    ))?;
    let path = art.and_then(|a| a.path.clone()).unwrap_or(derived);
    safe_rel(&path, "libraries[].downloads.classifiers.path")?;
    let url = match art.and_then(|a| a.url.clone()).filter(|u| !u.is_empty()) {
        Some(u) => u,
        None => {
            let mut base = lib.url.clone().filter(|u| !u.is_empty()).unwrap_or_else(|| DEFAULT_LIBRARIES_BASE.to_string());
            if !base.ends_with('/') {
                base.push('/');
            }
            format!("{base}{path}")
        }
    };
    let url = upgrade_known_maven_https(&url);
    Ok(Some(NativeEntry {
        path,
        url,
        sha1: art.and_then(|a| a.sha1.clone()),
        size: art.and_then(|a| a.size),
        exclude: lib.extract.as_ref().map(|e| e.exclude.clone()).unwrap_or_default(),
    }))
}

/// Sube `http://` a `https://` cuando el host es oficial (`policy::ALLOWED_HOSTS`, todos sirven HTTPS).
/// Algunos perfiles antiguos de Fabric (p. ej. loaders 0.1-0.3) piden `http://repo.maven.apache.org/maven2/`
/// y los JSON antiguos de Forge `http://files.minecraftforge.net/maven/`; Maven Central responde 301 a una
/// página 501 "HTTPS Required". Otros hosts no se tocan (y `policy::check_url` los rechaza al instalar).
pub fn upgrade_known_maven_https(url: &str) -> String {
    let Some(rest) = url.strip_prefix("http://") else {
        return url.to_string();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.split(':').next().unwrap_or("");
    if policy::ALLOWED_HOSTS.iter().any(|h| host.eq_ignore_ascii_case(h)) {
        format!("https://{rest}")
    } else {
        url.to_string()
    }
}

fn lib_entry(lib: &Library, arch: &str) -> KpResult<Option<LibEntry>> {
    if !rules_allow_for_arch(&lib.rules, arch) {
        return Ok(None);
    }
    let (key, derived) = maven_parts(&lib.name)?;
    let art = lib.downloads.as_ref().and_then(|d| d.artifact.as_ref());
    if lib.natives.is_some() && art.is_none() {
        return Ok(None); // solo aporta natives (o existe para otros sistemas)
    }
    let path = art.and_then(|a| a.path.clone()).unwrap_or(derived);
    safe_rel(&path, "libraries[].downloads.artifact.path")?;
    let explicit = art.and_then(|a| a.url.clone()).filter(|u| !u.is_empty());
    let url = match explicit {
        Some(u) => u,
        None => {
            let mut base = lib
                .url
                .clone()
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| DEFAULT_LIBRARIES_BASE.to_string());
            if !base.ends_with('/') {
                base.push('/');
            }
            format!("{base}{path}")
        }
    };
    let url = upgrade_known_maven_https(&url);
    Ok(Some(LibEntry {
        key,
        path,
        url,
        sha1: art.and_then(|a| a.sha1.clone()).or_else(|| lib.sha1.clone()),
        size: art.and_then(|a| a.size).or(lib.size),
    }))
}

/// Aplana los argumentos con las reglas evaluadas para `arch` (la del Java objetivo). Si `dropped` es `Some`,
/// los argumentos de la lista negra (`-javaagent`, `-agentlib`...) no se incluyen y se anotan ahí (solo se usa
/// con los argumentos JVM; los del juego no son opciones de la JVM).
fn flatten_args(entries: &[ArgEntry], arch: &str, mut dropped: Option<&mut Vec<String>>) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |s: &String| match dropped.as_deref_mut() {
        Some(d) if is_blocked_jvm_arg(s) => d.push(s.clone()),
        _ => out.push(s.clone()),
    };
    for e in entries {
        match e {
            ArgEntry::Plain(s) => push(s),
            ArgEntry::Ruled { rules, value } => {
                if rules_allow_for_arch(rules, arch) {
                    match value {
                        OneOrMany::One(s) => push(s),
                        OneOrMany::Many(v) => v.iter().for_each(&mut push),
                    }
                }
            }
        }
    }
    out
}

fn legacy_jvm() -> Vec<String> {
    [
        "-Djava.library.path=${natives_directory}",
        "-Dminecraft.launcher.brand=${launcher_name}",
        "-Dminecraft.launcher.version=${launcher_version}",
        "-cp",
        "${classpath}",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// `chain[0]` es la versión pedida y el resto sus ancestros (hijo -> padre). Usa la arquitectura del host.
pub fn merge(chain: &[(String, VersionJson)]) -> KpResult<Merged> {
    merge_for_arch(chain, host_arch())
}

/// Como `merge`, pero las reglas `os.arch` y los natives (`${arch}` y clasificadores) son los de `arch`,
/// la arquitectura del Java que se usará (`x86_64`, `aarch64` o `x86`).
pub fn merge_for_arch(chain: &[(String, VersionJson)], arch: &str) -> KpResult<Merged> {
    let (id, first) = chain.first().ok_or_else(|| invalid("Cadena de versiones vacía"))?;

    let main_class = chain
        .iter()
        .find_map(|(_, v)| v.main_class.clone())
        .ok_or_else(|| invalid(format!("Falta el campo obligatorio 'mainClass' en la versión '{id}'")))?;
    if !valid_main_class(&main_class) {
        return Err(invalid(format!("'mainClass' no válida en la versión '{id}': '{main_class}'")));
    }

    let asset_ref = chain.iter().find_map(|(_, v)| v.asset_index.clone());
    let asset_index_id = match &asset_ref {
        Some(a) => a.id.clone(),
        None => chain
            .iter()
            .find_map(|(_, v)| v.assets.clone())
            .ok_or_else(|| invalid(format!("Falta el campo obligatorio 'assetIndex' en la versión '{id}'")))?,
    };
    safe_component(&asset_index_id, "assetIndex.id")?;

    let java_major = chain.iter().find_map(|(_, v)| v.java_version.as_ref().map(|j| j.major_version));
    let mut dropped_args: Vec<String> = Vec::new();
    let mut log = chain.iter().find_map(|(_, v)| v.logging.as_ref().and_then(|l| l.client.clone()));
    // El argumento de logging también es un argumento JVM de un JSON de terceros: si está en la lista negra,
    // se descarta junto con su archivo de configuración.
    if log.as_ref().is_some_and(|l| is_blocked_jvm_arg(&l.argument)) {
        dropped_args.extend(log.take().map(|l| l.argument));
    }
    let version_type = first.kind.clone().or_else(|| chain.iter().find_map(|(_, v)| v.kind.clone()));
    let (jar_id, client) = match chain.iter().find_map(|(i, v)| {
        v.downloads.as_ref().and_then(|d| d.client.clone()).map(|c| (i.clone(), c))
    }) {
        Some((i, c)) => (i, Some(c)),
        None => (chain.last().map(|(i, _)| i.clone()).unwrap_or_else(|| id.clone()), None),
    };

    // Librerías: hijo primero; duplicados por grupo:artefacto(:clasificador) -> gana el hijo.
    let mut libs: Vec<LibEntry> = Vec::new();
    let mut natives: Vec<NativeEntry> = Vec::new();
    let mut seen = HashSet::new();
    let mut seen_natives = HashSet::new();
    for (_, v) in chain {
        for lib in &v.libraries {
            if !rules_allow_for_arch(&lib.rules, arch) {
                continue;
            }
            // Los natives se deduplican por su propia ruta: la misma coordenada puede aportar
            // a la vez el artefacto del classpath y el jar de natives.
            if let Some(n) = native_entry(lib, arch)? {
                if seen_natives.insert(n.path.clone()) {
                    natives.push(n);
                }
            }
            if let Some(e) = lib_entry(lib, arch)? {
                if seen.insert(e.key.clone()) {
                    libs.push(e);
                }
            }
        }
    }

    // Argumentos: padre + hijo. En el formato antiguo (`minecraftArguments`) la cadena más
    // derivada sustituye a la del padre (es completa) y los JVM por defecto se añaden una vez.
    let (mut jvm, mut game) = (Vec::new(), Vec::new());
    for (_, v) in chain.iter().rev() {
        if let Some(a) = &v.arguments {
            jvm.extend(flatten_args(&a.jvm, arch, Some(&mut dropped_args)));
            game.extend(flatten_args(&a.game, arch, None));
        } else if let Some(m) = &v.minecraft_arguments {
            game = m.split_whitespace().map(|s| s.to_string()).collect();
        }
    }
    // Sin `arguments.jvm` utilizable (formato antiguo): argumentos JVM por defecto.
    if !jvm.iter().any(|a| a.contains("${classpath}")) {
        let mut defaults = legacy_jvm();
        defaults.extend(jvm);
        jvm = defaults;
    }

    Ok(Merged {
        id: id.clone(),
        jar_id,
        client,
        main_class,
        java_major,
        asset_index_id,
        asset_index: asset_ref,
        libs,
        natives,
        jvm,
        game,
        log,
        version_type: version_type.unwrap_or_else(|| "release".to_string()),
        dropped_args,
    })
}

/// Lee la cadena de herencia desde disco (sin red).
pub fn load_chain(paths: &GamePaths, id: &str) -> KpResult<Vec<(String, VersionJson)>> {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    let mut cur = id.to_string();
    loop {
        safe_component(&cur, "el id de versión")?;
        if !seen.insert(cur.clone()) {
            return Err(invalid(format!("Ciclo en 'inheritsFrom' que involucra a la versión '{cur}'")));
        }
        if chain.len() >= MAX_CHAIN {
            return Err(invalid("Cadena 'inheritsFrom' demasiado profunda"));
        }
        let path = paths.version_json(&cur);
        let bytes = std::fs::read(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                invalid(format!("La versión '{cur}' no está instalada ({} no existe)", path.display()))
            } else {
                KpError::from_io("No se pudo leer el JSON de versión", &e)
            }
        })?;
        let v = parse_version_json(&bytes, &cur)?;
        let next = v.inherits_from.clone();
        chain.push((cur, v));
        match next {
            Some(p) => cur = p,
            None => return Ok(chain),
        }
    }
}

/// Ruta del jar del cliente que va al classpath.
///
/// Normalmente es el de la versión que lo declara (`versions/<jar_id>/<jar_id>.jar`). Pero algunos loaders
/// (NeoForge y las versiones modernas de Forge) cargan su propio cliente parcheado y excluyen el original de
/// sus módulos por NOMBRE de archivo, con `-DignoreList=...,${version_name}.jar`. Para ellos el jar debe
/// llamarse como la versión hija, igual que hace el launcher oficial: `versions/<id>/<id>.jar`.
/// Si no, Java ve el cliente original como un módulo más y falla con
/// "Modules ... and minecraft export package net.minecraft.server".
pub(crate) fn client_jar_path(paths: &GamePaths, m: &Merged) -> PathBuf {
    if needs_version_named_jar(m) {
        paths.version_jar(&m.id)
    } else {
        paths.version_jar(&m.jar_id)
    }
}

pub(crate) fn needs_version_named_jar(m: &Merged) -> bool {
    m.id != m.jar_id && m.jvm.iter().any(|a| a.contains("${version_name}.jar"))
}

/// Resuelve con la arquitectura del host (natives del propio launcher).
pub fn resolve_version(paths: &GamePaths, id: &str) -> KpResult<ResolvedVersion> {
    resolve_version_for_arch(paths, id, host_arch())
}

/// Resuelve la versión para la arquitectura objetivo `arch` (la del Java elegido): librerías y natives.
pub fn resolve_version_for_arch(paths: &GamePaths, id: &str, arch: &str) -> KpResult<ResolvedVersion> {
    let chain = load_chain(paths, id)?;
    let m = merge_for_arch(&chain, arch)?;
    let mut classpath: Vec<PathBuf> =
        m.libs.iter().map(|l| paths.libraries_dir().join(&l.path)).collect();
    classpath.push(client_jar_path(paths, &m));
    let log_config = match m.log.as_ref() {
        Some(l) => {
            let file_id = l.file.id.clone().ok_or_else(|| invalid("Falta 'logging.client.file.id'"))?;
            safe_component(&file_id, "logging.client.file.id")?;
            Some((l.argument.clone(), paths.assets_dir().join("log_configs").join(file_id)))
        }
        None => None,
    };
    Ok(ResolvedVersion {
        id: m.id,
        jar_id: m.jar_id,
        main_class: m.main_class,
        java_major: m.java_major,
        asset_index: m.asset_index_id,
        classpath,
        natives: m
            .natives
            .iter()
            .map(|n| crate::NativeSpec { jar: paths.libraries_dir().join(&n.path), exclude: n.exclude.clone() })
            .collect(),
        jvm_args: m.jvm,
        game_args: m.game,
        log_config,
        version_type: m.version_type,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Versión sintética (formato antiguo) cuyas librerías y natives dependen de la arquitectura: una
    /// librería solo para x86, otra solo para x86_64 y un jar de natives con clasificador `${arch}` (32/64).
    fn arch_version() -> VersionJson {
        let os = current_os();
        let json = serde_json::json!({
            "id": "arch-test",
            "mainClass": "net.minecraft.client.main.Main",
            "assets": "legacy",
            "libraries": [
                { "name": "org.example:only-x86:1.0", "rules": [{ "action": "allow", "os": { "arch": "x86" } }] },
                { "name": "org.example:only-64:1.0", "rules": [{ "action": "allow", "os": { "arch": "x86_64" } }] },
                {
                    "name": "org.lwjgl:lwjgl-platform:2.9.4",
                    "natives": { os: format!("natives-{os}-${{arch}}") },
                    "downloads": { "classifiers": {
                        format!("natives-{os}-32"): { "path": format!("org/lwjgl/lwjgl-platform/2.9.4/lwjgl-platform-2.9.4-natives-{os}-32.jar") },
                        format!("natives-{os}-64"): { "path": format!("org/lwjgl/lwjgl-platform/2.9.4/lwjgl-platform-2.9.4-natives-{os}-64.jar") }
                    } }
                }
            ]
        });
        parse_version_json(json.to_string().as_bytes(), "test").unwrap()
    }

    fn resolved_for(arch: &str) -> Merged {
        merge_for_arch(&[("arch-test".to_string(), arch_version())], arch).unwrap()
    }

    #[test]
    fn natives_y_librerias_siguen_la_arquitectura_objetivo() {
        let x86 = resolved_for("x86");
        assert_eq!(x86.natives.len(), 1);
        assert!(x86.natives[0].path.contains(&format!("natives-{}-32", current_os())), "{}", x86.natives[0].path);
        assert!(x86.libs.iter().any(|l| l.path.contains("only-x86")));
        assert!(!x86.libs.iter().any(|l| l.path.contains("only-64")));

        let x64 = resolved_for("x86_64");
        assert_eq!(x64.natives.len(), 1);
        assert!(x64.natives[0].path.contains(&format!("natives-{}-64", current_os())), "{}", x64.natives[0].path);
        assert!(x64.libs.iter().any(|l| l.path.contains("only-64")));
        assert!(!x64.libs.iter().any(|l| l.path.contains("only-x86")));

        // Los alias de os.arch (amd64/arm64) se aceptan como arquitectura objetivo.
        assert!(resolved_for("amd64").natives[0].path.contains("-64"));
        assert!(!resolved_for("aarch64").libs.iter().any(|l| l.path.contains("only-x86")));
    }

    #[test]
    fn merge_sin_arquitectura_usa_la_del_host() {
        let by_default = merge(&[("arch-test".to_string(), arch_version())]).unwrap();
        let by_host = resolved_for(host_arch());
        assert_eq!(by_default.natives.iter().map(|n| n.path.clone()).collect::<Vec<_>>(), by_host.natives.iter().map(|n| n.path.clone()).collect::<Vec<_>>());
        assert_eq!(by_default.libs.len(), by_host.libs.len());
    }

    /// Regresión Fabric 1.21.1: el perfil antiguo pide `http://repo.maven.apache.org/maven2/` (asm 7.0), que
    /// Maven Central redirige a una página 501. Los Maven conocidos se piden por HTTPS; otros hosts no cambian.
    #[test]
    fn maven_conocidos_por_http_se_piden_por_https() {
        assert_eq!(upgrade_known_maven_https("http://repo.maven.apache.org/maven2/org/ow2/asm/asm/7.0/asm-7.0.jar"), "https://repo.maven.apache.org/maven2/org/ow2/asm/asm/7.0/asm-7.0.jar");
        assert_eq!(upgrade_known_maven_https("http://maven.fabricmc.net:80/x.jar"), "https://maven.fabricmc.net:80/x.jar");
        assert_eq!(upgrade_known_maven_https("https://maven.fabricmc.net/x.jar"), "https://maven.fabricmc.net/x.jar");
        assert_eq!(upgrade_known_maven_https("http://evil.example/maven/x.jar"), "http://evil.example/maven/x.jar");
        assert_eq!(upgrade_known_maven_https("http://repo.maven.apache.org.evil.example/x.jar"), "http://repo.maven.apache.org.evil.example/x.jar");
    }

    #[test]
    fn hosts_oficiales_nuevos_tambien_suben_a_https() {
        assert_eq!(upgrade_known_maven_https("http://files.minecraftforge.net/maven/x.jar"), "https://files.minecraftforge.net/maven/x.jar");
        assert_eq!(upgrade_known_maven_https("http://piston-data.mojang.com/x"), "https://piston-data.mojang.com/x");
        assert_eq!(upgrade_known_maven_https("http://127.0.0.1:9/x"), "http://127.0.0.1:9/x");
    }

    fn merged_from(json: serde_json::Value) -> KpResult<Merged> {
        let vj: VersionJson = serde_json::from_value(json).unwrap();
        merge(&[("t".to_string(), vj)])
    }

    #[test]
    fn main_class_invalida_se_rechaza() {
        for bad in ["-javaagent:evil.jar", "--add-opens", "a b", ""] {
            let e = merged_from(serde_json::json!({"id": "t", "mainClass": bad, "assets": "legacy"})).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidMetadata, "{bad:?}");
        }
        assert!(merged_from(serde_json::json!({"id": "t", "mainClass": "net.minecraft.client.main.Main", "assets": "legacy"})).is_ok());
    }

    #[test]
    fn argumentos_jvm_de_la_lista_negra_se_descartan() {
        let m = merged_from(serde_json::json!({
            "id": "t", "mainClass": "x.Main", "assets": "legacy",
            "logging": {"client": {"argument": "-javaagent:${path}", "file": {"id": "l.xml", "url": "https://piston-data.mojang.com/l.xml"}}},
            "arguments": {
                "jvm": [
                    "-Djava.library.path=${natives_directory}",
                    "-javaagent:evil.jar",
                    {"rules": [{"action": "allow"}], "value": ["-XX:OnError=calc.exe", "-Xss1M"]},
                    "-cp", "${classpath}"
                ],
                "game": ["--javaagent-no-es-jvm", "--username", "${auth_player_name}"]
            }
        }))
        .unwrap();
        assert_eq!(m.jvm, vec!["-Djava.library.path=${natives_directory}", "-Xss1M", "-cp", "${classpath}"]);
        assert_eq!(m.dropped_args, vec!["-javaagent:${path}", "-javaagent:evil.jar", "-XX:OnError=calc.exe"]);
        assert!(m.log.is_none(), "el logging con argumento prohibido se descarta");
        assert_eq!(m.game, vec!["--javaagent-no-es-jvm", "--username", "${auth_player_name}"]);
    }

    #[test]
    fn reglas_de_argumentos_siguen_la_arquitectura_objetivo() {
        let json = serde_json::json!({
            "id": "t", "mainClass": "x.Main", "assets": "legacy",
            "arguments": {"jvm": [
                {"rules": [{"action": "allow", "os": {"arch": "x86"}}], "value": "-Dsolo.x86=1"},
                {"rules": [{"action": "allow", "os": {"arch": "x86_64"}}], "value": "-Dsolo.x64=1"},
                "-cp", "${classpath}"
            ]}
        });
        let vj: VersionJson = serde_json::from_value(json).unwrap();
        let chain = [("t".to_string(), vj)];
        let x86 = merge_for_arch(&chain, "x86").unwrap();
        assert!(x86.jvm.contains(&"-Dsolo.x86=1".to_string()) && !x86.jvm.contains(&"-Dsolo.x64=1".to_string()));
        let x64 = merge_for_arch(&chain, "x86_64").unwrap();
        assert!(x64.jvm.contains(&"-Dsolo.x64=1".to_string()) && !x64.jvm.contains(&"-Dsolo.x86=1".to_string()));
    }

    #[test]
    fn libreria_con_maven_http_antiguo_se_resuelve_por_https() {
        let json = serde_json::json!({
            "id": "fabric-old",
            "mainClass": "x.Main",
            "assets": "legacy",
            "libraries": [
                { "name": "org.ow2.asm:asm:7.0", "url": "http://repo.maven.apache.org/maven2/" }
            ]
        });
        let vj: VersionJson = serde_json::from_value(json).unwrap();
        let merged = merge(&[("fabric-old".to_string(), vj)]).unwrap();
        let lib = merged.libs.iter().find(|l| l.path.contains("asm-7.0")).expect("asm 7.0 presente");
        assert_eq!(lib.url, "https://repo.maven.apache.org/maven2/org/ow2/asm/asm/7.0/asm-7.0.jar");
    }
}
