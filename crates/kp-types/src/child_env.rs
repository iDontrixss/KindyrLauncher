//! Saneado del entorno de los procesos hijos cuando el launcher corre dentro de un AppImage (Linux).
//!
//! El `AppRun` de un AppImage (el de Tauri / linuxdeploy y sus ganchos de GTK) fija variables como
//! `LD_LIBRARY_PATH`, `GDK_PIXBUF_MODULE_FILE`, `GIO_MODULE_DIR`, `GST_PLUGIN_*`, `GTK_*` y antepone rutas
//! del AppImage a `PATH` y `XDG_DATA_DIRS`. Heredadas por la JVM de Minecraft o por `xdg-open`, hacen que
//! carguen bibliotecas empaquetadas en lugar de las del sistema. Aquí se calculan los cambios necesarios
//! (función pura, comprobable en cualquier sistema) y se aplican a un `Command` solo en Linux y solo si
//! existe `APPIMAGE` o `APPDIR`. En el resto de casos no se toca nada.

use std::collections::HashMap;

/// Variables que fija el AppRun y no tienen valor útil fuera del AppImage: se restauran desde `<VAR>_ORIG`
/// si existe o se eliminan.
const APPRUN_VARS: &[&str] = &[
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "OWD",
    "GDK_PIXBUF_MODULE_FILE",
    "GDK_PIXBUF_MODULEDIR",
    "GIO_MODULE_DIR",
    "GIO_EXTRA_MODULES",
    "GSETTINGS_SCHEMA_DIR",
    "GST_PLUGIN_PATH",
    "GST_PLUGIN_PATH_1_0",
    "GST_PLUGIN_SYSTEM_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "GST_PLUGIN_SCANNER",
    "GST_PLUGIN_SCANNER_1_0",
    "GST_REGISTRY",
    "GST_REGISTRY_1_0",
    "GTK_PATH",
    "GTK_EXE_PREFIX",
    "GTK_DATA_PREFIX",
    "GTK_IM_MODULE_FILE",
    "WEBKIT_EXEC_PATH",
    "WEBKIT_INJECTED_BUNDLE_PATH",
];

/// Variables de lista de rutas (separador `:`): se restauran desde `_ORIG` o se les quitan las entradas
/// que cuelgan del AppImage.
const PATH_LIST_VARS: &[&str] = &["LD_LIBRARY_PATH", "LD_PRELOAD", "PATH", "XDG_DATA_DIRS", "XDG_CONFIG_DIRS"];

/// Un cambio de entorno: `Some(valor)` = fijar, `None` = eliminar.
pub type EnvChange = (&'static str, Option<String>);

fn is_inside(entry: &str, appdir: Option<&str>) -> bool {
    match appdir {
        Some(d) if !d.is_empty() => {
            let d = d.trim_end_matches('/');
            entry == d || entry.starts_with(&format!("{d}/"))
        }
        // Sin APPDIR conocido: los AppImage se montan en /tmp/.mount_XXXXXX.
        _ => entry.contains("/.mount_"),
    }
}

/// Calcula los cambios de entorno para un proceso hijo a partir de un lector de variables.
/// Devuelve un vector vacío si no se está dentro de un AppImage.
pub fn child_env_changes(get: &dyn Fn(&str) -> Option<String>) -> Vec<EnvChange> {
    let nonempty = |k: &str| get(k).filter(|v| !v.is_empty());
    if nonempty("APPIMAGE").is_none() && nonempty("APPDIR").is_none() {
        return Vec::new();
    }
    let appdir = nonempty("APPDIR");
    let mut out: Vec<EnvChange> = Vec::new();

    for &var in APPRUN_VARS {
        if get(var).is_none() && get(&format!("{var}_ORIG")).is_none() {
            continue;
        }
        match get(&format!("{var}_ORIG")) {
            Some(orig) if !orig.is_empty() && !matches!(var, "APPDIR" | "APPIMAGE" | "ARGV0" | "OWD") => {
                out.push((var, Some(orig)))
            }
            _ => out.push((var, None)),
        }
    }
    // El gancho de GTK de linuxdeploy fuerza `GDK_BACKEND=x11`: solo se quita si no es una elección previa
    // del usuario (si existe `GDK_BACKEND_ORIG` se restaura ese valor).
    if let Some(v) = get("GDK_BACKEND") {
        match get("GDK_BACKEND_ORIG") {
            Some(orig) if !orig.is_empty() => out.push(("GDK_BACKEND", Some(orig))),
            _ if v == "x11" => out.push(("GDK_BACKEND", None)),
            _ => {}
        }
    }
    for &var in PATH_LIST_VARS {
        let Some(cur) = get(var) else { continue };
        if let Some(orig) = get(&format!("{var}_ORIG")) {
            out.push((var, if orig.is_empty() { None } else { Some(orig) }));
            continue;
        }
        let kept: Vec<&str> = cur.split(':').filter(|e| !e.is_empty() && !is_inside(e, appdir.as_deref())).collect();
        let joined = kept.join(":");
        if joined != cur {
            out.push((var, if joined.is_empty() { None } else { Some(joined) }));
        }
    }
    out
}

/// Cambios de entorno a aplicar a un hijo según el entorno real del proceso (vacío fuera de un AppImage
/// y fuera de Linux).
pub fn current_child_env_changes() -> Vec<EnvChange> {
    #[cfg(target_os = "linux")]
    {
        child_env_changes(&|k| std::env::var(k).ok())
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

/// Aplica el saneado a un `std::process::Command`. No hace nada fuera de Linux o fuera de un AppImage.
pub fn sanitize_command(cmd: &mut std::process::Command) -> &mut std::process::Command {
    for (k, v) in current_child_env_changes() {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    cmd
}

/// Convierte la lista de cambios en un mapa (útil para tests o para aplicarla a un `tokio::process::Command`
/// con `current_child_env_changes()`, ya que este crate no depende de tokio).
pub fn changes_as_map(changes: &[EnvChange]) -> HashMap<&'static str, Option<String>> {
    changes.iter().cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k: &str| m.get(k).cloned()
    }

    #[test]
    fn fuera_de_appimage_no_cambia_nada() {
        let g = env(&[("LD_LIBRARY_PATH", "/usr/lib"), ("PATH", "/usr/bin")]);
        assert!(child_env_changes(&g).is_empty());
    }

    #[test]
    fn dentro_de_appimage_limpia_rutas_y_variables_del_apprun() {
        let g = env(&[
            ("APPIMAGE", "/home/a/K.AppImage"),
            ("APPDIR", "/tmp/.mount_KindyrAbC"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_KindyrAbC/usr/lib:/usr/lib/jvm"),
            ("PATH", "/tmp/.mount_KindyrAbC/usr/bin:/usr/bin:/bin"),
            ("XDG_DATA_DIRS", "/tmp/.mount_KindyrAbC/usr/share:/usr/share"),
            ("GDK_PIXBUF_MODULE_FILE", "/tmp/.mount_KindyrAbC/loaders.cache"),
            ("GTK_PATH", "/tmp/.mount_KindyrAbC/usr/lib/gtk-3.0"),
            ("GDK_BACKEND", "x11"),
        ]);
        let m = changes_as_map(&child_env_changes(&g));
        assert_eq!(m["LD_LIBRARY_PATH"].as_deref(), Some("/usr/lib/jvm"));
        assert_eq!(m["PATH"].as_deref(), Some("/usr/bin:/bin"));
        assert_eq!(m["XDG_DATA_DIRS"].as_deref(), Some("/usr/share"));
        assert_eq!(m["GDK_PIXBUF_MODULE_FILE"], None);
        assert_eq!(m["GTK_PATH"], None);
        assert_eq!(m["GDK_BACKEND"], None);
        assert_eq!(m["APPIMAGE"], None);
        assert_eq!(m["APPDIR"], None);
    }

    #[test]
    fn los_valores_orig_tienen_prioridad() {
        let g = env(&[
            ("APPIMAGE", "/x.AppImage"),
            ("APPDIR", "/tmp/.mount_X"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_X/lib"),
            ("LD_LIBRARY_PATH_ORIG", "/opt/lib"),
            ("GIO_MODULE_DIR", "/tmp/.mount_X/gio"),
            ("GIO_MODULE_DIR_ORIG", "/usr/lib/gio"),
            ("GDK_BACKEND", "x11"),
            ("GDK_BACKEND_ORIG", "wayland"),
        ]);
        let m = changes_as_map(&child_env_changes(&g));
        assert_eq!(m["LD_LIBRARY_PATH"].as_deref(), Some("/opt/lib"));
        assert_eq!(m["GIO_MODULE_DIR"].as_deref(), Some("/usr/lib/gio"));
        assert_eq!(m["GDK_BACKEND"].as_deref(), Some("wayland"));
    }

    #[test]
    fn variable_de_lista_que_queda_vacia_se_elimina() {
        let g = env(&[("APPDIR", "/tmp/.mount_X"), ("LD_LIBRARY_PATH", "/tmp/.mount_X/lib")]);
        let m = changes_as_map(&child_env_changes(&g));
        assert_eq!(m["LD_LIBRARY_PATH"], None);
    }

    #[test]
    fn gdk_backend_del_usuario_se_respeta() {
        let g = env(&[("APPIMAGE", "/x"), ("GDK_BACKEND", "wayland")]);
        let m = changes_as_map(&child_env_changes(&g));
        assert!(!m.contains_key("GDK_BACKEND"));
    }
}
