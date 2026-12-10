//! Con qué GPU se abre Minecraft: `auto` (decide el sistema), `high` (dedicada) o `low` (integrada).
//!
//! * Windows: la preferencia de gráficos por programa del propio sistema
//!   (`HKCU\Software\Microsoft\DirectX\UserGpuPreferences`, la de Configuración > Pantalla > Gráficos), escrita
//!   para el ejecutable de Java justo antes de lanzar. Lo que hubiera antes se anota en `gpu-preferences.json` y
//!   se devuelve al volver a `auto`. Con `auto` y sin nada anotado no se toca el registro.
//! * Linux: variables de entorno del proceso del juego (PRIME).

use std::path::Path;

/// Valores admitidos en los ajustes y en cada instancia.
pub const GPU_PREFERENCES: &[&str] = &["auto", "high", "low"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GpuPreference {
    #[default]
    Auto,
    High,
    Low,
}

impl GpuPreference {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "high" => Some(Self::High),
            "low" => Some(Self::Low),
            _ => None,
        }
    }

    /// La de la instancia manda; sin valor propio (o no reconocido), la general; sin ninguna, `Auto`.
    pub fn effective(instance: Option<&str>, global: Option<&str>) -> Self {
        instance.and_then(Self::parse).or_else(|| global.and_then(Self::parse)).unwrap_or_default()
    }
}

/// Cambios de entorno del proceso del juego en Linux (`None` = quitar la variable).
#[cfg_attr(not(unix), allow(dead_code))]
fn linux_env(pref: GpuPreference, nvidia: bool) -> Vec<(&'static str, Option<&'static str>)> {
    const NVIDIA: [&str; 3] = ["__NV_PRIME_RENDER_OFFLOAD", "__GLX_VENDOR_LIBRARY_NAME", "__VK_LAYER_NV_optimus"];
    match pref {
        GpuPreference::Auto => Vec::new(),
        GpuPreference::High if nvidia => {
            vec![(NVIDIA[0], Some("1")), (NVIDIA[1], Some("nvidia")), (NVIDIA[2], Some("NVIDIA_only"))]
        }
        GpuPreference::High => vec![("DRI_PRIME", Some("1"))],
        GpuPreference::Low => {
            let mut v = vec![("DRI_PRIME", Some("0"))];
            v.extend(NVIDIA.map(|k| (k, None)));
            v
        }
    }
}

const TOKEN: &str = "GpuPreference=";

/// Valor de `GpuPreference` dentro del dato del registro (`GpuPreference=2;AutoHDREnable=1;`).
#[cfg_attr(not(windows), allow(dead_code))]
fn preference_token(data: &str) -> Option<&str> {
    data.split(';').find_map(|part| part.strip_prefix(TOKEN))
}

/// El dato con `GpuPreference` puesto a `value` (o quitado con `None`), sin tocar el resto de opciones que
/// Windows guarda en el mismo valor. Cadena vacía = no queda nada y el valor se puede borrar.
#[cfg_attr(not(windows), allow(dead_code))]
fn with_preference(data: &str, value: Option<&str>) -> String {
    let mut parts: Vec<String> =
        data.split(';').filter(|p| !p.is_empty() && !p.starts_with(TOKEN)).map(str::to_string).collect();
    if let Some(v) = value {
        parts.push(format!("{TOKEN}{v}"));
    }
    parts.iter().map(|p| format!("{p};")).collect()
}

#[cfg(windows)]
mod windows_backend {
    use std::collections::BTreeMap;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::Mutex;

    use kp_types::{ErrorCode, KpError, KpResult};
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    };

    use super::{preference_token, with_preference, GpuPreference};

    const KEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
    /// Ejecutables que Kindyr cambió -> `GpuPreference` que tenían antes (`null` = ninguno).
    const BACKUP_FILE: &str = "gpu-preferences.json";
    static LOCK: Mutex<()> = Mutex::new(());

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }

    fn registry_err(what: &str, code: u32) -> KpError {
        KpError::new(ErrorCode::Io, what).with_detail(format!("error {code} del registro de Windows"))
    }

    pub(super) fn read(exe: &str) -> KpResult<Option<String>> {
        let (key, name) = (wide(KEY.as_ref()), wide(exe.as_ref()));
        let mut buf = [0u16; 1024];
        let mut bytes = std::mem::size_of_val(&buf) as u32;
        // SAFETY: cadenas terminadas en NUL y `bytes` es el tamaño real de `buf`.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match code {
            ERROR_SUCCESS => {
                let len = (bytes as usize / 2).min(buf.len());
                Ok(Some(String::from_utf16_lossy(&buf[..len]).trim_end_matches('\0').to_string()))
            }
            ERROR_FILE_NOT_FOUND => Ok(None),
            other => Err(registry_err("No se pudo leer la preferencia de GPU", other)),
        }
    }

    /// Escribe el dato, o borra el valor si queda vacío.
    pub(super) fn write(exe: &str, data: &str) -> KpResult<()> {
        let (key, name) = (wide(KEY.as_ref()), wide(exe.as_ref()));
        let code = if data.is_empty() {
            // SAFETY: cadenas terminadas en NUL.
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
        } else {
            let value = wide(data.as_ref());
            // SAFETY: el tamaño en bytes incluye el NUL final de `value`.
            unsafe {
                RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32)
            }
        };
        match code {
            ERROR_SUCCESS => Ok(()),
            ERROR_FILE_NOT_FOUND if data.is_empty() => Ok(()),
            other => Err(registry_err("No se pudo guardar la preferencia de GPU", other)),
        }
    }

    pub(super) fn apply(root: &Path, exe: &Path, pref: GpuPreference) -> KpResult<()> {
        let exe = exe.to_string_lossy();
        let exe = exe.strip_prefix(r"\\?\").unwrap_or(&exe).replace('/', "\\");
        let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let file = root.join(BACKUP_FILE);
        let mut backup: BTreeMap<String, Option<String>> =
            std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let save = |backup: &BTreeMap<String, Option<String>>| -> KpResult<()> {
            let bytes = serde_json::to_vec_pretty(backup)
                .map_err(|e| KpError::new(ErrorCode::Unknown, "No se pudo serializar la preferencia de GPU.").with_detail(e.to_string()))?;
            kp_types::atomic::atomic_write(&file, &bytes).map_err(|e| KpError::from_io("No se pudo guardar la preferencia de GPU", &e))
        };
        let wanted = match pref {
            GpuPreference::High => "2",
            GpuPreference::Low => "1",
            GpuPreference::Auto => {
                let Some(previous) = backup.get(&exe).cloned() else {
                    return Ok(());
                };
                let current = read(&exe)?.unwrap_or_default();
                write(&exe, &with_preference(&current, previous.as_deref()))?;
                backup.remove(&exe);
                return save(&backup);
            }
        };
        let current = read(&exe)?.unwrap_or_default();
        // Se anota antes de escribir: si algo falla a medias, queda cómo deshacerlo.
        if !backup.contains_key(&exe) {
            backup.insert(exe.clone(), preference_token(&current).map(str::to_string));
            save(&backup)?;
        }
        write(&exe, &with_preference(&current, Some(wanted)))
    }
}

/// Aplica la preferencia al ejecutable de Java que se va a lanzar (solo Windows; ver el módulo). `root` es la
/// carpeta de datos del launcher. En Linux no hace nada: allí va en el entorno ([`child_env`]).
pub fn apply_to_executable(root: &Path, exe: &Path, pref: GpuPreference) -> kp_types::KpResult<()> {
    #[cfg(windows)]
    {
        windows_backend::apply(root, exe, pref)
    }
    #[cfg(not(windows))]
    {
        let _ = (root, exe, pref);
        Ok(())
    }
}

/// Cambios de entorno del proceso del juego. Vacío en Windows y con `Auto`.
pub fn child_env(pref: GpuPreference) -> Vec<(String, Option<String>)> {
    #[cfg(unix)]
    {
        let nvidia = Path::new("/proc/driver/nvidia/version").exists();
        linux_env(pref, nvidia).into_iter().map(|(k, v)| (k.to_string(), v.map(str::to_string))).collect()
    }
    #[cfg(not(unix))]
    {
        let _ = pref;
        Vec::new()
    }
}

/// Nombres de las GPU del equipo, solo para mostrarlos junto al ajuste. Vacío si no se pueden consultar.
pub fn list_gpus() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    #[cfg(windows)]
    {
        let powershell = crate::ext_instances::system32(r"WindowsPowerShell\v1.0\powershell.exe");
        let script = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }";
        let out = crate::ext_instances::run_hidden(&powershell, &["-NoProfile", "-NonInteractive", "-Command", script], std::time::Duration::from_secs(10));
        // "Microsoft Basic Display Adapter", los remotos y los monitores virtuales no son GPU elegibles.
        names.extend(out.unwrap_or_default().lines().map(str::trim).filter(|n| !n.is_empty() && !n.starts_with("Microsoft ") && !n.contains("Virtual")).map(str::to_string));
    }
    #[cfg(target_os = "linux")]
    {
        let entries = std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten();
        for entry in entries {
            let card = entry.file_name().to_string_lossy().into_owned();
            if !card.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
                continue;
            }
            match std::fs::read_to_string(entry.path().join("device/vendor")).unwrap_or_default().trim() {
                "0x10de" => names.push("NVIDIA".into()),
                "0x1002" => names.push("AMD".into()),
                "0x8086" => names.push("Intel".into()),
                _ => {}
            }
        }
        names.sort();
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_instancia_manda_sobre_la_general() {
        use GpuPreference::{Auto, High, Low};
        assert_eq!(GpuPreference::effective(None, None), Auto);
        assert_eq!(GpuPreference::effective(None, Some("high")), High);
        assert_eq!(GpuPreference::effective(Some("low"), Some("high")), Low);
        assert_eq!(GpuPreference::effective(Some("auto"), Some("high")), Auto, "«automática» de la instancia también manda");
        assert_eq!(GpuPreference::effective(Some("rara"), Some("low")), Low);
    }

    #[test]
    fn cambiar_la_preferencia_conserva_las_demas_opciones() {
        assert_eq!(with_preference("", Some("2")), "GpuPreference=2;");
        assert_eq!(with_preference("GpuPreference=1;", Some("2")), "GpuPreference=2;");
        assert_eq!(with_preference("AutoHDREnable=1;GpuPreference=1;", Some("2")), "AutoHDREnable=1;GpuPreference=2;");
        assert_eq!(with_preference("AutoHDREnable=1;GpuPreference=2;", None), "AutoHDREnable=1;");
        assert_eq!(with_preference("GpuPreference=2;", None), "");
        assert_eq!(preference_token("AutoHDREnable=1;GpuPreference=2;"), Some("2"));
        assert_eq!(preference_token("AutoHDREnable=1;"), None);
    }

    #[test]
    fn entorno_de_linux_segun_el_controlador() {
        assert!(linux_env(GpuPreference::Auto, true).is_empty());
        assert_eq!(linux_env(GpuPreference::High, false), vec![("DRI_PRIME", Some("1"))]);
        assert!(linux_env(GpuPreference::High, true).contains(&("__GLX_VENDOR_LIBRARY_NAME", Some("nvidia"))));
        let low = linux_env(GpuPreference::Low, true);
        assert!(low.contains(&("DRI_PRIME", Some("0"))) && low.contains(&("__NV_PRIME_RENDER_OFFLOAD", None)));
    }

    /// Toca el registro real (`HKCU`) con un ejecutable inventado y lo limpia: `cargo test -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore = "escribe en el registro de Windows"]
    fn registro_real_aplica_y_devuelve_lo_anterior() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("javaw de prueba ñ.exe");
        let name = exe.to_string_lossy().into_owned();
        windows_backend::write(&name, "AutoHDREnable=1;GpuPreference=1;").unwrap();

        apply_to_executable(dir.path(), &exe, GpuPreference::High).unwrap();
        assert_eq!(windows_backend::read(&name).unwrap().as_deref(), Some("AutoHDREnable=1;GpuPreference=2;"));
        apply_to_executable(dir.path(), &exe, GpuPreference::Low).unwrap();
        apply_to_executable(dir.path(), &exe, GpuPreference::Auto).unwrap();
        assert_eq!(windows_backend::read(&name).unwrap().as_deref(), Some("AutoHDREnable=1;GpuPreference=1;"), "vuelve a lo de antes de Kindyr");

        windows_backend::write(&name, "").unwrap();
        assert_eq!(windows_backend::read(&name).unwrap(), None);
        apply_to_executable(dir.path(), &exe, GpuPreference::High).unwrap();
        apply_to_executable(dir.path(), &exe, GpuPreference::Auto).unwrap();
        assert_eq!(windows_backend::read(&name).unwrap(), None, "no deja rastro si antes no había nada");
    }
}
