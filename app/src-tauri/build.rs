// H2 del pentest de 2026-11-14: sin `AppManifest`, Tauri no genera ACL para los comandos propios de la
// app (`#[tauri::command]` que no son de un plugin), y `webview/mod.rs` del runtime nunca los rechaza
// cuando el origen es local — cualquier ventana (incluida `splash`, que declara `"permissions": []`)
// podía invocar toda la API. Esta lista tiene que coincidir con los comandos registrados en
// `tauri::generate_handler![...]` de `main.rs` (nombre tal cual, sin el prefijo de módulo); cada uno
// obtiene permisos `allow-<comando-en-kebab>` / `deny-<comando-en-kebab>` autogenerados, que
// `capabilities/default.json` concede a la ventana `main`. `capabilities/splash.json` sigue sin ninguno:
// así vuelve a quedar inerte como anuncia su propia descripción.
// Clave de CurseForge embebida (ofuscada, igual que la versión Electron): se lee el campo `k` de
// `curseforge-embedded.json` (ruta en KINDYR_CF_EMBEDDED_JSON o, si no, junto a este Cargo.toml) y se expone
// como `KINDYR_CF_EMBEDDED_K`. Nunca se imprime el valor ni se descifra aquí. Si falta el archivo, queda vacío.
fn embed_curseforge_key() {
    println!("cargo:rerun-if-env-changed=KINDYR_CF_EMBEDDED_JSON");
    let local = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("curseforge-embedded.json");
    let from_env = std::env::var("KINDYR_CF_EMBEDDED_JSON").ok().map(std::path::PathBuf::from);
    let path = match from_env {
        Some(p) if p.is_file() => p,
        _ => local,
    };
    println!("cargo:rerun-if-changed={}", path.display());
    let k = std::fs::read_to_string(&path).ok().and_then(|t| extract_k(&t)).unwrap_or_default();
    println!("cargo:rustc-env=KINDYR_CF_EMBEDDED_K={k}");
}

// Extrae el valor de `"k"` (base64, sin escapes) de `{"k":"..."}`. Devuelve None si no encaja.
fn extract_k(json: &str) -> Option<String> {
    let i = json.find("\"k\"")?;
    let rest = json[i + 3..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let value = &rest[..rest.find('"')?];
    let valid = !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=');
    valid.then(|| value.to_string())
}

fn main() {
    embed_curseforge_key();
    let attributes = tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
        "ui_mark", "java_list", "update_check", "update_enqueue",
        "pack_install", "cf_available", "cf_install", "cf_pack_install",
        "mods_check_updates", "mods_apply_updates", "accounts_list", "account_remove",
        "account_set_active", "account_login",
        "k_skin_save_local", "k_skin_lookup_profile", "k_skin_apply_online", "k_java_detect", "k_java_install",
        "k_java_browse", "k_java_set_path", "k_settings_get", "k_settings_save", "k_gpu_list",
        "k_app_version", "k_open_external", "k_open_data_root", "k_storage_info",
        "k_background_get", "k_background_pick", "k_background_clear", "k_downloads_dir",
        "k_cache_purge", "k_background_data", "k_background_bytes", "k_content_list", "k_content_toggle",
        "k_content_delete", "k_content_upload", "k_modrinth_discover", "k_modrinth_project",
        "k_modrinth_versions", "k_modrinth_version", "k_modrinth_install", "k_cf_discover",
        "k_cf_details", "k_cf_files", "k_cf_categories", "k_cf_set_key",
        "k_cf_restore_key", "k_cf_find_twin", "k_content_import_pack", "k_content_export_mrpack",
        "k_content_set_version", "k_content_identify", "k_modrinth_download", "k_cf_install_content",
        "k_cf_download", "k_content_upload_blob", "k_content_check_updates", "k_content_update",
        "k_instances_list", "k_versions_list", "k_loader_versions", "k_data_root",
        "k_instance_create", "k_instance_rename", "k_instance_duplicate", "k_instance_remove",
        "k_instance_set_icon", "k_instance_icon_bytes", "k_icon_preview_bytes", "k_instance_set_channel", "k_instance_set_launch_opts", "k_instance_change_version",
        "k_instance_repair", "k_instance_fix_mods", "k_instance_unlink_modpack", "k_instance_prepare", "k_prepare_status",
        "k_launcher_launch", "k_launcher_kill", "k_launcher_status", "k_instance_open_folder",
        "k_instance_open_target", "k_instance_read_console", "k_instance_read_minecraft_log", "k_instance_details",
        "k_orphan_status", "k_orphan_kill", "k_external_detect", "k_external_list",
        "k_external_check_dir", "k_external_import", "k_external_import_cancel", "k_updater_previous_versions",
        "k_recovery_notices", "k_discord_state",
        "k_discord_set_activity", "k_discord_clear",
    ]));
    tauri_build::try_build(attributes).expect("fallo tauri-build (ver AppManifest en build.rs)");
}
