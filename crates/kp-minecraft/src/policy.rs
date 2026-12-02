//! Política de seguridad de lo que viene en los JSON de versión: hosts de descarga, formato de los hashes,
//! `mainClass` y argumentos JVM que no se aceptan de un JSON de terceros (Mojang, Fabric, Quilt, Forge).

use kp_download::Checksum;
use kp_types::KpResult;

use crate::resolve::invalid;

/// Hosts desde los que se descargan librerías, natives, índice de assets, configuración de logging y
/// client.jar. Cualquier otro host (aunque sea HTTPS) se rechaza.
pub const ALLOWED_HOSTS: &[&str] = &[
    "libraries.minecraft.net",
    "piston-meta.mojang.com",
    "piston-data.mojang.com",
    "launcher.mojang.com",
    "resources.download.minecraft.net",
    "maven.fabricmc.net",
    "meta.fabricmc.net",
    "maven.quiltmc.org",
    "meta.quiltmc.org",
    "maven.minecraftforge.net",
    "files.minecraftforge.net",
    "maven.neoforged.net",
    "repo1.maven.org",
    "repo.maven.apache.org",
];

/// Hosts de Mojang cuyo JSON siempre declara `sha1`: sin él la descarga se rechaza.
const SHA1_REQUIRED_HOSTS: &[&str] = &[
    "piston-meta.mojang.com",
    "piston-data.mojang.com",
    "launcher.mojang.com",
    "resources.download.minecraft.net",
];

/// Único host al que se le tolera una librería sin checksum verificable (solo HTTPS): es el origen por defecto
/// de las librerías de Mojang y algunos JSON antiguos de Forge no traen `sha1`. Para el resto de Maven (Fabric,
/// Quilt, Forge...) no hay descarga sin checksum.
pub const UNHASHED_TOLERATED_HOST: &str = "libraries.minecraft.net";

/// Esquema (`true` = https) y host en minúsculas de una URL absoluta `http(s)://`; `None` si no es una URL
/// válida (otro esquema, sin host, con usuario o con barras invertidas).
pub fn split_url(url: &str) -> Option<(bool, String, Option<String>)> {
    let (https, rest) = match url.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("http://")?),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains(['@', '\\']) || authority.chars().any(|c| c.is_control() || c == ' ') {
        return None;
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => {
            let (h, after) = v6.split_once(']')?;
            (format!("[{h}]"), after.strip_prefix(':').map(str::to_string))
        }
        None => match authority.split_once(':') {
            Some((h, p)) => (h.to_string(), Some(p.to_string())),
            None => (authority.to_string(), None),
        },
    };
    if host.is_empty() || port.as_deref().is_some_and(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    Some((https, host.to_ascii_lowercase(), port))
}

fn is_loopback(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

/// Host de la URL si es HTTPS de la lista de permitidos (o `127.0.0.1`/`localhost`, que usan los tests).
pub fn host_if_allowed(url: &str) -> Option<String> {
    let (https, host, port) = split_url(url)?;
    if is_loopback(&host) {
        return Some(host);
    }
    let known = ALLOWED_HOSTS.iter().any(|h| host == *h);
    // Puerto distinto del 443 no es un origen oficial.
    (https && known && port.as_deref().is_none_or(|p| p == "443")).then_some(host)
}

/// Rechaza una URL de descarga que no sea HTTPS de un host permitido. `what` nombra el origen en el error.
pub fn check_url(url: &str, what: &str) -> KpResult<()> {
    match host_if_allowed(url) {
        Some(_) => Ok(()),
        None => Err(invalid(format!(
            "URL de descarga no permitida en {what}: solo se aceptan hosts oficiales por HTTPS"
        ))
        .with_detail(url.to_string())),
    }
}

/// ¿El host de la URL es de Mojang (piston/launcher/resources), donde el `sha1` es obligatorio?
pub fn requires_sha1(url: &str) -> bool {
    split_url(url).is_some_and(|(_, host, _)| SHA1_REQUIRED_HOSTS.iter().any(|h| host == *h))
}

/// ¿La URL es del host al que se le tolera una librería sin checksum?
pub fn is_unhashed_tolerated(url: &str) -> bool {
    split_url(url).is_some_and(|(https, host, _)| https && host == UNHASHED_TOLERATED_HOST)
}

/// Hexadecimal de una longitud admitida (40 = SHA-1, 64 = SHA-256, 128 = SHA-512).
pub fn is_hex_hash(h: &str) -> bool {
    matches!(h.len(), 40 | 64 | 128) && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Convierte el campo `sha1` de un JSON: ausente o vacío = `None`; con valor debe ser 40 hex (si no, error).
pub fn parse_sha1(raw: &Option<String>, what: &str) -> KpResult<Option<Checksum>> {
    let Some(h) = raw.as_deref().map(str::trim).filter(|h| !h.is_empty()) else {
        return Ok(None);
    };
    if h.len() != 40 || !is_hex_hash(h) {
        return Err(invalid(format!("Hash sha1 con formato inválido en {what}: '{h}'")));
    }
    Ok(Some(Checksum::Sha1(h.to_ascii_lowercase())))
}

/// `mainClass` válida: `^[A-Za-z_$][A-Za-z0-9_$.]*$` (un valor que empiece por `-` sería una opción de la JVM).
pub fn valid_main_class(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$' || c == '.')
}

/// Prefijos de argumentos JVM que ningún JSON de terceros puede añadir (carga de código o ganchos de
/// ejecución); se comparan sin distinguir mayúsculas.
const BLOCKED_JVM_PREFIXES: &[&str] = &[
    "-javaagent",
    "-agentlib",
    "-agentpath",
    "-xx:onerror",
    "-xx:onoutofmemoryerror",
    "-xbootclasspath",
    "-djava.system.class.loader",
];

/// ¿Es un argumento JVM de la lista negra? Aplica a `arguments.jvm` y a `logging.client.argument`.
pub fn is_blocked_jvm_arg(arg: &str) -> bool {
    let a = arg.trim_start().to_ascii_lowercase();
    BLOCKED_JVM_PREFIXES.iter().any(|p| a.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_https_de_hosts_oficiales_o_localhost() {
        for ok in [
            "https://libraries.minecraft.net/a/b.jar",
            "https://piston-data.mojang.com/v1/objects/x/client.jar",
            "https://maven.fabricmc.net/x.jar",
            "https://repo.maven.apache.org/maven2/x.jar",
            "https://REPO1.MAVEN.ORG/maven2/x.jar",
            "https://maven.quiltmc.org:443/repository/release/x.jar",
            "http://127.0.0.1:8080/x.jar",
            "http://localhost/x.jar",
            "http://[::1]:9/x.jar",
        ] {
            assert!(check_url(ok, "test").is_ok(), "debe aceptar {ok}");
        }
        for bad in [
            "http://libraries.minecraft.net/x.jar",
            "http://maven.fabricmc.net/x.jar",
            "https://evil.example/x.jar",
            "https://libraries.minecraft.net.evil.example/x.jar",
            "https://user@libraries.minecraft.net/x.jar",
            "https://libraries.minecraft.net@evil.example/x.jar",
            "https://libraries.minecraft.net:8443/x.jar",
            "https://libraries.minecraft.net\\@evil.example/x.jar",
            "ftp://libraries.minecraft.net/x.jar",
            "file:///C:/x.jar",
            "//libraries.minecraft.net/x.jar",
            "https://",
            "",
        ] {
            assert!(check_url(bad, "test").is_err(), "debe rechazar {bad:?}");
        }
    }

    #[test]
    fn sha1_obligatorio_solo_en_hosts_de_mojang() {
        assert!(requires_sha1("https://piston-meta.mojang.com/v1/packages/x/1.21.json"));
        assert!(requires_sha1("https://resources.download.minecraft.net/ab/abcd"));
        assert!(!requires_sha1("https://maven.fabricmc.net/x.jar"));
        assert!(!requires_sha1("http://127.0.0.1:1/x.jar"));
    }

    #[test]
    fn formato_de_hash() {
        let h40 = "a".repeat(40);
        assert!(is_hex_hash(&h40) && is_hex_hash(&"B".repeat(64)) && is_hex_hash(&"0".repeat(128)));
        assert!(!is_hex_hash("") && !is_hex_hash(&"a".repeat(41)) && !is_hex_hash(&"g".repeat(40)));
        assert_eq!(parse_sha1(&None, "t").unwrap(), None);
        assert_eq!(parse_sha1(&Some(String::new()), "t").unwrap(), None);
        assert_eq!(parse_sha1(&Some("A".repeat(40)), "t").unwrap(), Some(Checksum::Sha1("a".repeat(40))));
        assert!(parse_sha1(&Some("00".into()), "t").is_err());
        assert!(parse_sha1(&Some("z".repeat(40)), "t").is_err());
        assert!(parse_sha1(&Some("a".repeat(64)), "t").is_err(), "un sha1 de 64 hex no es válido");
    }

    #[test]
    fn main_class() {
        for ok in ["net.minecraft.client.main.Main", "net.fabricmc.loader.impl.launch.knot.KnotClient", "Main", "$a._b1"] {
            assert!(valid_main_class(ok), "{ok}");
        }
        for bad in ["", "-javaagent:x.jar", "--add-opens", "1abc", ".a", "a b", "a;b", "a/b", "a\n", "a-b"] {
            assert!(!valid_main_class(bad), "{bad:?}");
        }
    }

    #[test]
    fn lista_negra_de_argumentos_jvm() {
        for bad in [
            "-javaagent:evil.jar",
            "-agentlib:jdwp=transport=dt_socket",
            "-agentpath:C:\\x.dll",
            "-XX:OnError=calc.exe",
            "-XX:OnOutOfMemoryError=calc.exe",
            "-Xbootclasspath/a:evil.jar",
            "-Xbootclasspath:evil.jar",
            "-Djava.system.class.loader=Evil",
            "-JAVAAGENT:x.jar",
        ] {
            assert!(is_blocked_jvm_arg(bad), "debe bloquear {bad}");
        }
        for ok in [
            "-Djava.library.path=${natives_directory}",
            "-Dlog4j.configurationFile=${path}",
            "-cp",
            "${classpath}",
            "-XX:+UseG1GC",
            "-Xss1M",
            "--add-opens",
            "-DignoreList=a,b",
        ] {
            assert!(!is_blocked_jvm_arg(ok), "no debe bloquear {ok}");
        }
    }
}
