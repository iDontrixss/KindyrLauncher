//! Contenido de las instancias (mods, packs de recursos, shaders y datapacks) y consultas de
//! búsqueda, proyecto y versiones de Modrinth y CurseForge para la interfaz.
//! Es un `impl Core` en un archivo propio; accede a los campos del núcleo porque es hijo del crate raíz.
//! Las formas de salida (camelCase, `hits`, `totalHits`…) son las que espera el renderer de Kindyr.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use kp_content::export;
use kp_content::identify::{self, PackKind};
use kp_content::replace::{self, NewFile};
use kp_content::single::{self, SingleEntry, SingleFile};
use kp_content::{InstallPlan, InstalledMod, PlanItem};
use kp_curseforge::{CfFile, CfFilter, CfMod, REQUIRED_DEPENDENCY};
use kp_instance::{Instance, Loader};
use kp_modrinth::Version;
use kp_types::{CancelToken, ErrorCode, Event, EventSink, KpError, KpResult};
use serde_json::{json, Value};

use crate::Core;

/// Resultado de revisar los mods instalados (`Core::instance_fix_mods`).
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsCheck {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loader_updated: Option<kp_content::update::LoaderUpdate>,
    /// Lo que seguirá impidiendo arrancar el juego: el mod y el motivo.
    pub problems: Vec<String>,
}

/// Tope de archivos por subida (como `MAX_UPLOAD_FILES` de Kindyr).
const UPLOAD_MAX_FILES: usize = 20;
/// Tope de tamaño por archivo subido (2 GiB, como Kindyr).
const UPLOAD_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Loaders que admiten mods en Modrinth/CurseForge.
const MOD_LOADERS: [&str; 4] = ["fabric", "forge", "neoforge", "quilt"];

/// Tipos de contenido: (clave del renderer, carpeta de la instancia, etiqueta).
const CONTENT_KINDS: [(&str, &str, &str); 4] = [
    ("mod", "mods", "Mod"),
    ("resourcepack", "resourcepacks", "Resource pack"),
    ("shader", "shaderpacks", "Shader"),
    ("datapack", "datapacks", "Datapack"),
];

/// Tipo de contenido por su clave: (clave, carpeta, etiqueta).
fn kind_def(kind: &str) -> KpResult<(&'static str, &'static str, &'static str)> {
    let key = kind.trim().to_ascii_lowercase();
    CONTENT_KINDS
        .iter()
        .find(|def| def.0 == key.as_str())
        .copied()
        .ok_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "Tipo de contenido inválido."))
}

/// Nombre de archivo seguro (un solo componente, sin separadores ni `..`).
fn safe_name(name: &str) -> KpResult<&str> {
    if kp_content::is_safe_filename(name) {
        Ok(name)
    } else {
        Err(KpError::new(ErrorCode::InvalidMetadata, "Nombre de archivo no válido."))
    }
}

/// Ejecuta trabajo de disco o CPU fuera de los hilos async. Un pánico del trabajo sale como error.
pub(crate) async fn run_blocking<T, F>(job: F) -> KpResult<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(job)
        .await
        .map_err(|e| KpError::new(ErrorCode::Unknown, "La tarea de disco no terminó.").with_detail(e.to_string()))
}

/// Tope de bytes de un archivo arrastrado sin ruta (256 MiB, como `MAX_UPLOAD_BLOB_BYTES` de Kindyr).
const UPLOAD_MAX_BLOB_BYTES: usize = 256 * 1024 * 1024;
/// Extensiones admitidas al subir (sin el `.disabled` final).
const UPLOAD_EXTS: [&str; 3] = [".jar", ".zip", ".mrpack"];

/// Como `sanitizeFileName` de Kindyr: caracteres prohibidos a `-`, espacios colapsados, máximo 120.
fn sanitize_file_name(value: &str) -> String {
    let replaced: String = value
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20 { '-' } else { c })
        .collect();
    let clean = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = if clean.is_empty() { "download".to_string() } else { clean };
    clean.chars().take(120).collect()
}

/// Forma y extensión de UNA ruta o nombre propuesto por el renderer (`dropFileBase`): devuelve el nombre
/// saneado, o `(archivo, motivo)` si se rechaza. No toca el disco.
fn drop_file_base(raw: &str) -> Result<String, (String, &'static str)> {
    if raw.trim().is_empty() {
        return Err(("?".to_string(), "empty"));
    }
    let basename = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let base = sanitize_file_name(basename);
    let lower = base.to_ascii_lowercase();
    let stem = lower.strip_suffix(".disabled").unwrap_or(lower.as_str());
    if !UPLOAD_EXTS.iter().any(|ext| stem.ends_with(ext)) {
        return Err((base, "type"));
    }
    Ok(base)
}

/// Verifica y copia un archivo propuesto a la carpeta de su tipo real (por contenido).
fn upload_copy(game_dir: &Path, src: &Path, base: &str, copied: &mut Vec<Value>, skipped: &mut Vec<Value>) {
    let mut skip = |reason: &str| skipped.push(json!({ "file": base, "reason": reason }));
    if !kp_content::is_safe_filename(base) {
        return skip("invalid-name");
    }
    let meta = match fs::metadata(src) {
        Ok(m) => m,
        Err(_) => return skip("missing"),
    };
    if !meta.is_file() {
        return skip("not-file");
    }
    if meta.len() > UPLOAD_MAX_BYTES {
        return skip("too-large");
    }
    let lower = base.to_ascii_lowercase();
    let is_jar = lower.ends_with(".jar") || lower.ends_with(".jar.disabled");
    let sniffed = match identify::classify_content(src, is_jar) {
        Ok(s) => s,
        Err(_) => return skip("unreadable"),
    };
    let kind = match sniffed.kind {
        "unknown" => return skip("unrecognized"),
        "modpack" => return skip("is-modpack"),
        k => k,
    };
    let Some(dir) = kp_content::kind_dir(kind) else {
        return skip("unrecognized");
    };
    let folder = game_dir.join(dir);
    let dest = folder.join(base);
    if dest.exists() {
        return skip("exists");
    }
    if fs::create_dir_all(&folder).is_err() {
        return skip("unreadable");
    }
    // Se copia a un temporal de la misma carpeta y solo se renombra si quedó completo (H2-10): un corte a
    // mitad no deja un archivo truncado con el nombre definitivo.
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let part = folder.join(format!(".{base}.{}-{nanos}.part", std::process::id()));
    if !matches!(fs::copy(src, &part), Ok(n) if n == meta.len()) {
        let _ = fs::remove_file(&part);
        return skip("unreadable");
    }
    // Si apareció un archivo con ese nombre mientras se copiaba, no se pisa.
    if dest.exists() {
        let _ = fs::remove_file(&part);
        return skip("exists");
    }
    if fs::rename(&part, &dest).is_err() {
        let _ = fs::remove_file(&part);
        return skip("unreadable");
    }
    copied.push(match sniffed.loader.filter(|_| kind == "mod") {
        Some(loader) => json!({ "kind": kind, "file": base, "loader": loader }),
        None => json!({ "kind": kind, "file": base }),
    });
}

/// Mod local ya leído para exportar: su carpeta, nombre, versión de Modrinth y hash SHA-512 real.
struct LocalMod {
    dir: String,
    filename: String,
    version_id: String,
    size: u64,
    sha512: String,
}

/// Tipo de contenido de una entrada del manifiesto (`mod` si no trae el campo).
fn entry_kind(m: &Value) -> &str {
    m["kind"].as_str().filter(|k| !k.is_empty()).unwrap_or("mod")
}

/// Quita el sufijo `.disabled` (sin distinguir mayúsculas).
fn strip_disabled(name: &str) -> &str {
    let len = name.len();
    if len > ".disabled".len() && name.is_char_boundary(len - ".disabled".len()) && name[len - ".disabled".len()..].eq_ignore_ascii_case(".disabled") {
        &name[..len - ".disabled".len()]
    } else {
        name
    }
}

fn is_disabled(name: &str) -> bool {
    strip_disabled(name).len() != name.len()
}

/// `.jar` o `.zip`, activo o desactivado; lo que el renderer lista como contenido.
fn is_content_archive(name: &str) -> bool {
    let lower = strip_disabled(name).to_ascii_lowercase();
    lower.ends_with(".jar") || lower.ends_with(".zip")
}

fn modified_ms(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Reescribe `mods` del manifiesto de mods (si existe): mismo candado y escritura atómica que `kp_content`.
fn edit_manifest(game_dir: &Path, edit: impl FnOnce(&mut Vec<Value>)) -> KpResult<()> {
    kp_content::edit_mods_json(game_dir, edit)
}

/// Codifica un componente de URL (RFC 3986: se dejan sin codificar los no reservados).
pub(crate) fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `base` + `path` + parámetros codificados.
fn with_query(base: &str, path: &str, params: &[(&str, String)]) -> String {
    let mut url = format!("{base}{path}");
    for (i, (key, value)) in params.iter().enumerate() {
        url.push(if i == 0 { '?' } else { '&' });
        url.push_str(key);
        url.push('=');
        url.push_str(&encode_component(value));
    }
    url
}

pub(crate) fn str_of(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn u64_of(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or(0)
}

/// Tipo de proyecto de CurseForge según su clase.
fn cf_project_type(class_id: Option<u32>) -> &'static str {
    match class_id {
        Some(4471) => "modpack",
        Some(12) => "resourcepack",
        Some(6552) => "shader",
        Some(6945) => "datapack",
        Some(5) => "plugin",
        _ => "mod",
    }
}

/// Resultado de búsqueda de CurseForge con la forma de Modrinth que usa el renderer.
fn cf_hit(m: &CfMod) -> Value {
    let categories: Vec<String> = m.categories.iter().take(4).cloned().collect();
    json!({
        "project_id": m.id.to_string(),
        "slug": m.slug,
        "title": m.name,
        "description": m.summary,
        "author": m.author,
        "icon_url": m.logo_url.clone().unwrap_or_default(),
        "categories": categories,
        "display_categories": categories,
        "project_type": cf_project_type(m.class_id),
        "downloads": m.download_count,
        "follows": 0,
        "date_modified": m.date_modified,
        "allowModDistribution": m.allow_mod_distribution,
        "_curseForge": true,
        "_curseUrl": m.page_url(),
    })
}

/// Archivo de CurseForge con la forma de versión que usa el renderer (`normalizeCurseForgeFileForUI`).
fn cf_version(f: &CfFile) -> Value {
    const LOADERS: [&str; 4] = ["forge", "fabric", "quilt", "neoforge"];
    let mut loaders: Vec<String> = f
        .game_versions
        .iter()
        .map(|g| g.to_ascii_lowercase())
        .filter(|g| LOADERS.contains(&g.as_str()))
        .collect();
    if loaders.is_empty() {
        loaders.push("minecraft".to_string());
    }
    let mc_versions: Vec<String> = f
        .game_versions
        .iter()
        .filter(|g| g.chars().next().is_some_and(|c| c.is_ascii_digit()) && g.contains('.'))
        .take(4)
        .cloned()
        .collect();
    let game_versions: Vec<String> = if mc_versions.is_empty() {
        f.game_versions.iter().take(4).cloned().collect()
    } else {
        mc_versions
    };
    let name = if f.display_name.is_empty() { f.file_name.clone() } else { f.display_name.clone() };
    json!({
        "id": f.id.to_string(),
        "name": name,
        "version_number": name,
        "version_type": "release",
        "game_versions": game_versions,
        "loaders": loaders,
        "downloads": f.download_count,
        "date_published": f.date_published,
        "webOnly": f.download_url.is_none(),
        "files": [{ "filename": f.file_name, "url": f.download_url }],
    })
}

/// Versión de Minecraft aceptable para los filtros (dígitos, puntos y guiones).
fn clean_mc_version(value: Option<&str>) -> Option<String> {
    let v = value?.trim();
    (!v.is_empty() && v.len() <= 32 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .then(|| v.to_string())
}

impl Core {
    // ------------------------------------------------------------------ contenido local

    /// Contenido de la instancia (mods, resource packs, shaders y datapacks). Los mods se
    /// cruzan con el manifiesto para saber su proyecto y versión de Modrinth/CurseForge.
    pub fn content_list(&self, instance_id: &str) -> KpResult<Vec<Value>> {
        let game_dir = self.instances.game_dir(instance_id)?;
        let installed: Vec<InstalledMod> = kp_content::list_installed(&game_dir)?;
        let mut out: Vec<Value> = Vec::new();
        for (kind, dir, label) in CONTENT_KINDS {
            let Ok(entries) = fs::read_dir(game_dir.join(dir)) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let is_dir = meta.is_dir();
                if !is_dir && !is_content_archive(&name) {
                    continue;
                }
                let base = strip_disabled(&name).to_string();
                let owner = installed.iter().find(|m| m.kind_key() == kind && strip_disabled(&m.filename) == base);
                let entry_type = if is_dir { "folder" } else { "file" };
                let size = if is_dir { 0 } else { meta.len() };
                let enabled = is_dir || !is_disabled(&name);
                out.push(json!({
                    "id": format!("{kind}:{name}"),
                    "kind": kind,
                    "kindLabel": label,
                    "dir": dir,
                    "file": name,
                    "baseName": base,
                    "rel": format!("{dir}/{name}"),
                    "entryType": entry_type,
                    "size": size,
                    "updatedAt": modified_ms(&meta),
                    "enabled": enabled,
                    "uploaded": owner.is_none(),
                    "projectId": owner.map(|m| m.project_id.clone()).unwrap_or_default(),
                    // Nombre y versión que guardó el manifiesto al instalarlo: la interfaz los usa cuando no puede
                    // consultar el proyecto (los mods de CurseForge tienen un id numérico que Modrinth no conoce).
                    "title": owner.map(|m| m.title.clone()).unwrap_or_default(),
                    "versionNumber": owner.map(|m| m.version_number.clone()).unwrap_or_default(),
                    "versionId": owner.map(|m| m.version_id.clone()).unwrap_or_default(),
                    "source": owner.map(|m| m.source.clone().unwrap_or_else(|| "modrinth".to_string())).unwrap_or_default(),
                }));
            }
        }
        out.sort_by_key(|v| str_of(v, "baseName").to_lowercase());
        Ok(out)
    }

    /// Activa o desactiva un contenido añadiendo o quitando `.disabled`. Devuelve el nombre nuevo.
    pub fn content_toggle(&self, instance_id: &str, kind: &str, file: &str) -> KpResult<String> {
        let (kind, dir, _) = kind_def(kind)?;
        let game_dir = self.instances.game_dir(instance_id)?;
        let file = safe_name(file)?;
        let folder = game_dir.join(dir);
        let current = folder.join(file);
        if !current.exists() {
            return Err(KpError::new(ErrorCode::InstanceInvalid, "No existe el contenido seleccionado."));
        }
        let next = if is_disabled(file) { strip_disabled(file).to_string() } else { format!("{file}.disabled") };
        let next_path = folder.join(&next);
        if next_path.exists() {
            return Err(KpError::new(ErrorCode::InstanceInvalid, "Ya existe un archivo con ese nombre."));
        }
        // Orden seguro (H2-18): si falla el disco no se toca el manifiesto; si falla el manifiesto se deshace el cambio de nombre.
        fs::rename(&current, &next_path).map_err(|e| KpError::from_io("No se pudo cambiar el estado del contenido", &e))?;
        let (old, new) = (file.to_string(), next.clone());
        if let Err(e) = edit_manifest(&game_dir, |mods| {
            for m in mods.iter_mut() {
                if entry_kind(m) == kind && m["filename"].as_str() == Some(old.as_str()) {
                    m["filename"] = json!(new);
                }
            }
        }) {
            let _ = fs::rename(&next_path, &current);
            return Err(e);
        }
        Ok(next)
    }

    /// Borra un contenido (archivo o carpeta). En mods quita también su entrada del manifiesto.
    pub fn content_delete(&self, instance_id: &str, kind: &str, file: &str) -> KpResult<()> {
        let (kind, dir, _) = kind_def(kind)?;
        let game_dir = self.instances.game_dir(instance_id)?;
        let file = safe_name(file)?;
        let folder = game_dir.join(dir);
        let target = folder.join(file);
        let meta = fs::metadata(&target).map_err(|_| KpError::new(ErrorCode::InstanceInvalid, "No existe el contenido seleccionado."))?;
        // Orden seguro (H2-18): primero se aparta con un nombre oculto (si falla, el manifiesto no se toca);
        // después se quita del manifiesto (si falla, se devuelve a su sitio); por último se borra lo apartado.
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let staged = folder.join(format!(".{file}.{nanos}.deleting"));
        fs::rename(&target, &staged).map_err(|e| KpError::from_io("No se pudo borrar el contenido", &e))?;
        let base = strip_disabled(file).to_string();
        if let Err(e) = edit_manifest(&game_dir, |mods| {
            mods.retain(|m| entry_kind(m) != kind || strip_disabled(m["filename"].as_str().unwrap_or_default()) != base.as_str());
        }) {
            let _ = fs::rename(&staged, &target);
            return Err(e);
        }
        let removed = if meta.is_dir() { fs::remove_dir_all(&staged) } else { fs::remove_file(&staged) };
        removed.map_err(|e| KpError::from_io("No se pudo borrar el contenido", &e))?;
        Ok(())
    }

    /// Copia archivos (rutas locales absolutas) a la instancia como `upload-instance-files` de Kindyr:
    /// extensión (.jar/.zip/.mrpack, con o sin `.disabled`), tamaño y detección por contenido (el tipo
    /// real sale del propio archivo; `kind_hint` no decide nada, igual que en el original — pero tiene
    /// que ser uno de los tipos conocidos o vacío, no cualquier string (H5 del pentest de 2026-11-14).
    /// Lo no válido se informa en `skipped` sin abortar el lote. Devuelve `{ copied, skipped }`.
    pub fn content_upload(&self, instance_id: &str, kind_hint: &str, paths: &[String]) -> KpResult<Value> {
        if !kind_hint.trim().is_empty() {
            kind_def(kind_hint)?;
        }
        let game_dir = self.instances.game_dir(instance_id)?;
        let mut copied: Vec<Value> = Vec::new();
        let mut skipped: Vec<Value> = Vec::new();
        for raw in paths.iter().take(UPLOAD_MAX_FILES) {
            let base = match drop_file_base(raw) {
                Ok(base) => base,
                Err((file, reason)) => {
                    skipped.push(json!({ "file": file, "reason": reason }));
                    continue;
                }
            };
            // La ruta la propone el renderer: solo discos locales (una ruta UNC dispara una conexión SMB con un stat).
            let src = PathBuf::from(raw);
            if raw.starts_with("\\\\") || raw.starts_with("//") || !src.is_absolute() {
                skipped.push(json!({ "file": base, "reason": "not-local" }));
                continue;
            }
            upload_copy(&game_dir, &src, &base, &mut copied, &mut skipped);
        }
        // Lo que pasa del tope se informa en `skipped` (H2-16), no se descarta en silencio.
        for raw in paths.iter().skip(UPLOAD_MAX_FILES) {
            let file = drop_file_base(raw).unwrap_or_else(|(file, _)| file);
            skipped.push(json!({ "file": file, "reason": "too-many" }));
        }
        Ok(json!({ "copied": copied, "skipped": skipped }))
    }

    /// Escribe los bytes de un archivo arrastrado sin ruta (`fileBlobs` del renderer) en una carpeta
    /// temporal y lo pasa por la misma tubería que un archivo en disco. Devuelve `{ copied, skipped }`.
    pub fn content_upload_blob(&self, instance_id: &str, name: &str, bytes: &[u8]) -> KpResult<Value> {
        let game_dir = self.instances.game_dir(instance_id)?;
        let mut copied: Vec<Value> = Vec::new();
        let mut skipped: Vec<Value> = Vec::new();
        match drop_file_base(name) {
            Err((file, reason)) => skipped.push(json!({ "file": file, "reason": reason })),
            Ok(base) if bytes.is_empty() => skipped.push(json!({ "file": base, "reason": "unreadable" })),
            Ok(base) if bytes.len() > UPLOAD_MAX_BLOB_BYTES => skipped.push(json!({ "file": base, "reason": "too-large" })),
            Ok(base) => {
                let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
                let staging = std::env::temp_dir().join(format!("kindyr-upload-{}-{nanos}", std::process::id()));
                let staged = staging.join(&base);
                let written = fs::create_dir_all(&staging).and_then(|_| {
                    use std::io::Write;
                    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&staged)?;
                    f.write_all(bytes)?;
                    f.sync_all()
                });
                if written.is_ok() {
                    upload_copy(&game_dir, &staged, &base, &mut copied, &mut skipped);
                } else {
                    skipped.push(json!({ "file": base, "reason": "unreadable" }));
                }
                let _ = fs::remove_dir_all(&staging);
            }
        }
        Ok(json!({ "copied": copied, "skipped": skipped }))
    }

    // ------------------------------------------------------------------ Modrinth (lecturas)

    /// GET JSON contra la API v2 de Modrinth; la respuesta se devuelve tal cual.
    pub(crate) async fn modrinth_raw(&self, path: &str, params: &[(&str, String)]) -> KpResult<Value> {
        let url = with_query(kp_modrinth::DEFAULT_BASE_URL, path, params);
        self.dl.fetch_json::<Value>(&url, None).await
    }

    /// Búsqueda para Descubrir. `project_type`: all, mod, modpack, resourcepack, shader, datapack o plugin.
    /// Devuelve `{hits, offset, limit, totalHits}` con los resultados crudos de Modrinth.
    /// Kindyr prueba antes `new_filters` y cae a facetas; las facetas son la misma consulta (lo dice el
    /// propio original), así que aquí se usan directamente y el resultado es equivalente.
    pub async fn modrinth_discover(
        &self,
        query: &str,
        project_type: &str,
        game_version: Option<&str>,
        loader: &str,
        category: Option<&str>,
        sort: &str,
        offset: u32,
        limit: u32,
    ) -> KpResult<Value> {
        let mut facets: Vec<Vec<String>> = Vec::new();
        match project_type {
            "mod" => facets.push(vec!["project_type:mod".into()]),
            "modpack" => facets.push(vec!["project_type:modpack".into()]),
            "resourcepack" => facets.push(vec!["project_type:resourcepack".into()]),
            "shader" => facets.push(vec!["project_type:shader".into()]),
            "datapack" => {
                facets.push(vec!["project_type:mod".into()]);
                facets.push(vec!["categories:datapack".into()]);
            }
            "plugin" => {
                facets.push(vec!["project_type:mod".into()]);
                facets.push(
                    ["bukkit", "spigot", "paper", "purpur", "folia", "velocity", "waterfall", "sponge"]
                        .iter()
                        .map(|c| format!("categories:{c}"))
                        .collect(),
                );
            }
            _ => {}
        }
        if let Some(v) = clean_mc_version(game_version) {
            facets.push(vec![format!("versions:{v}")]);
        }
        let loader = loader.trim().to_ascii_lowercase();
        if MOD_LOADERS.contains(&loader.as_str()) && (project_type == "mod" || project_type == "all") {
            facets.push(vec![format!("categories:{loader}")]);
        }
        if let Some(c) = category.map(|c| c.trim().to_ascii_lowercase()).filter(|c| {
            !c.is_empty() && c.len() <= 40 && c.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        }) {
            facets.push(vec![format!("categories:{c}")]);
        }
        let sort = match sort {
            "downloads" | "follows" | "newest" | "updated" => sort,
            _ => "relevance",
        };
        let offset = offset.min(10_000);
        let limit = limit.clamp(1, 40);
        let mut params: Vec<(&str, String)> = Vec::new();
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        let query: String = query.chars().take(80).collect();
        if !query.is_empty() {
            params.push(("query", query));
        }
        params.push(("index", sort.to_string()));
        params.push(("offset", offset.to_string()));
        params.push(("limit", limit.to_string()));
        if !facets.is_empty() {
            params.push(("facets", serde_json::to_string(&facets).unwrap_or_else(|_| "[]".into())));
        }
        let body = self.modrinth_raw("/search", &params).await?;
        Ok(json!({
            "hits": body["hits"].as_array().cloned().unwrap_or_default(),
            "offset": body["offset"].as_u64().unwrap_or(offset as u64),
            "limit": body["limit"].as_u64().unwrap_or(limit as u64),
            "totalHits": u64_of(&body, "total_hits"),
        }))
    }

    /// Ficha de un proyecto de Modrinth con la forma de `getModrinthProjectDetails`.
    /// `body` va en Markdown; el adaptador JS (`content.js`) genera `bodyHtml` (no hay renderizador Markdown en Rust).
    pub async fn modrinth_project(&self, project_id: &str) -> KpResult<Value> {
        let body = self.modrinth_raw(&format!("/project/{}", encode_component(project_id)), &[]).await?;
        let mut creators: Vec<Value> = Vec::new();
        let team = str_of(&body, "team");
        if !team.is_empty() {
            if let Ok(members) = self.modrinth_raw(&format!("/team/{}/members", encode_component(&team)), &[]).await {
                for m in members.as_array().into_iter().flatten() {
                    let name = str_of(&m["user"], "username");
                    if name.is_empty() {
                        continue;
                    }
                    creators.push(json!({
                        "name": name,
                        "avatarUrl": str_of(&m["user"], "avatar_url"),
                        "role": str_of(m, "role"),
                        "url": format!("https://modrinth.com/user/{name}"),
                    }));
                }
            }
        }
        let mut gallery: Vec<(u64, Value)> = body["gallery"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|g| g["url"].as_str().is_some_and(|u| !u.is_empty()))
            .map(|g| {
                (u64_of(g, "ordering"), json!({ "url": str_of(g, "url"), "title": str_of(g, "title"), "description": str_of(g, "description") }))
            })
            .collect();
        gallery.sort_by_key(|(ordering, _)| *ordering);
        let gallery: Vec<Value> = gallery.into_iter().map(|(_, g)| g).collect();
        let donations: Vec<Value> = body["donation_urls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|d| d["url"].as_str().is_some_and(|u| !u.is_empty()))
            .map(|d| json!({ "platform": str_of(d, "platform"), "url": str_of(d, "url") }))
            .collect();
        let mut categories: Vec<Value> = Vec::new();
        for key in ["categories", "additional_categories"] {
            for c in body[key].as_array().into_iter().flatten() {
                categories.push(c.clone());
            }
        }
        let slug = { let s = str_of(&body, "slug"); if s.is_empty() { project_id.to_string() } else { s } };
        let project_type = { let t = str_of(&body, "project_type"); if t.is_empty() { "mod".to_string() } else { t } };
        let license = {
            let id = str_of(&body["license"], "id");
            if id.is_empty() { str_of(&body["license"], "name") } else { id }
        };
        let id = { let i = str_of(&body, "id"); if i.is_empty() { project_id.to_string() } else { i } };
        Ok(json!({
            "provider": "modrinth",
            "projectId": id,
            "slug": slug,
            "title": str_of(&body, "title"),
            "summary": str_of(&body, "description"),
            "iconUrl": str_of(&body, "icon_url"),
            "projectType": project_type,
            "downloads": u64_of(&body, "downloads"),
            "follows": u64_of(&body, "followers"),
            "categories": categories,
            "loaders": body["loaders"].clone(),
            "gameVersions": body["game_versions"].clone(),
            "side": { "client": str_of(&body, "client_side"), "server": str_of(&body, "server_side") },
            "datePublished": str_of(&body, "published"),
            "dateUpdated": str_of(&body, "updated"),
            "license": license,
            "links": {
                "discord": str_of(&body, "discord_url"),
                "source": str_of(&body, "source_url"),
                "issues": str_of(&body, "issues_url"),
                "wiki": str_of(&body, "wiki_url"),
            },
            "donations": donations,
            "creators": creators,
            "gallery": gallery,
            "body": str_of(&body, "body"),
            "bodyHtml": "",
            "url": format!("https://modrinth.com/{project_type}/{slug}"),
        }))
    }

    /// Versiones de un proyecto de Modrinth (crudas, como `getModrinthVersions`).
    pub async fn modrinth_versions(
        &self,
        project_id: &str,
        game_version: Option<&str>,
        loader: Option<&str>,
        version_type: Option<&str>,
    ) -> KpResult<Value> {
        let mut params: Vec<(&str, String)> = vec![("include_changelog", "false".to_string())];
        if let Some(gv) = clean_mc_version(game_version) {
            params.push(("game_versions", json!([gv]).to_string()));
        }
        if let Some(l) = loader.map(|l| l.trim().to_ascii_lowercase()).filter(|l| !l.is_empty() && l != "any") {
            params.push(("loaders", json!([l]).to_string()));
        }
        let body = self.modrinth_raw(&format!("/project/{}/version", encode_component(project_id)), &params).await?;
        let wanted = version_type.map(str::trim).filter(|v| !v.is_empty());
        match (body, wanted) {
            (Value::Array(list), Some(vt)) => Ok(Value::Array(list.into_iter().filter(|v| v["version_type"].as_str() == Some(vt)).collect())),
            (body, _) => Ok(body),
        }
    }

    /// Una versión de Modrinth con la forma de `getModrinthVersionDetails`.
    /// `changelog` va en Markdown; el adaptador JS (`content.js`) genera `changelogHtml`.
    pub async fn modrinth_version(&self, version_id: &str) -> KpResult<Value> {
        let body = self.modrinth_raw(&format!("/version/{}", encode_component(version_id)), &[]).await?;
        if str_of(&body, "id").is_empty() {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "Versión no encontrada."));
        }
        let files: Vec<Value> = body["files"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| json!({ "filename": str_of(f, "filename"), "url": str_of(f, "url"), "size": u64_of(f, "size"), "primary": f["primary"].as_bool().unwrap_or(false) }))
            .collect();
        let published = { let p = str_of(&body, "published"); if p.is_empty() { str_of(&body, "date_published") } else { p } };
        let version_number = { let n = str_of(&body, "version_number"); if n.is_empty() { str_of(&body, "name") } else { n } };
        let version_type = { let t = str_of(&body, "version_type"); if t.is_empty() { "release".to_string() } else { t } };
        Ok(json!({
            "id": str_of(&body, "id"),
            "projectId": str_of(&body, "project_id"),
            "name": str_of(&body, "name"),
            "versionNumber": version_number,
            "versionType": version_type,
            "changelog": str_of(&body, "changelog"),
            "changelogHtml": "",
            "datePublished": published,
            "gameVersions": body["game_versions"].clone(),
            "loaders": body["loaders"].clone(),
            "files": files,
        }))
    }

    /// Proyecto y versión de Modrinth a instalar. Con `version_id`, esa versión (debe ser del proyecto);
    /// sin él, la más nueva compatible con `game_version` y el loader (solo se filtra por loader en mods).
    /// `version_type` filtra por canal; con `fallback_any` se reintenta sin filtro si no hay de ese canal.
    async fn modrinth_pick(
        &self,
        project_id: &str,
        version_id: Option<&str>,
        kind: &str,
        game_version: Option<&str>,
        loader: Option<&str>,
        version_type: Option<&str>,
        fallback_any: bool,
    ) -> KpResult<(kp_modrinth::Project, Version)> {
        let project = self.modrinth.project(&self.dl, project_id).await?;
        if let Some(vid) = version_id {
            let version = self.modrinth.version(&self.dl, vid).await?;
            if version.project_id != project.id {
                return Err(KpError::new(ErrorCode::InvalidMetadata, "La versión elegida ya no existe."));
            }
            return Ok((project, version));
        }
        // Los resource packs, shaders, datapacks y plugins declaran loaders propios ("minecraft", "iris",
        // "datapack"…): filtrarlos con el loader de la instancia los dejaría sin resultados.
        let loader = loader.map(|l| l.trim().to_ascii_lowercase());
        let loaders: Vec<Option<String>> = match loader.as_deref() {
            Some("quilt") if kind == "mod" => vec![Some("quilt".to_string()), Some("fabric".to_string())],
            Some(l) if kind == "mod" && !l.is_empty() && !matches!(l, "any" | "vanilla" | "minecraft") => vec![Some(l.to_string())],
            _ => vec![None],
        };
        let gv = clean_mc_version(game_version);
        for l in loaders {
            let list = self.modrinth.versions(&self.dl, &project.id, gv.as_deref(), l.as_deref()).await?;
            let mut found = newest_version(&list, version_type);
            if found.is_none() && fallback_any && version_type.is_some() {
                found = newest_version(&list, None);
            }
            if let Some(v) = found {
                return Ok((project, v));
            }
        }
        Err(KpError::new(ErrorCode::InvalidMetadata, "No hay versiones compatibles para esa combinacion."))
    }

    /// Instala un proyecto de Modrinth en la instancia como `modrinth-install` de Kindyr. `kind`: mod
    /// (por defecto), resourcepack, shader, datapack o plugin; cada uno va a su carpeta y se registra en
    /// el manifiesto con su tipo. Un mod sin `version_id` usa la versión compatible más nueva con sus
    /// dependencias (`mod_install`); con `version_id` se instala esa versión y sus dependencias obligatorias.
    /// Devuelve `{ type: "content", path, file, versionId, versionNumber, dependencies }`.
    pub async fn modrinth_install(
        &self,
        instance_id: &str,
        project_id: &str,
        version_id: Option<&str>,
        kind: Option<&str>,
        game_version: Option<&str>,
        version_type: Option<&str>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Value> {
        cancel.check()?;
        let kind = install_kind(kind)?;
        let vid = version_id.map(str::trim).filter(|v| !v.is_empty());
        if kind == "mod" && vid.is_none() && version_type.is_none() {
            let done = self.mod_install(instance_id, project_id, sink, cancel).await?;
            let first = done.installed.first();
            let warnings: Vec<String> = done.plan.unresolved.iter().map(|u| format!("Dependencia sin resolver: {u}")).collect();
            return Ok(json!({
                "type": "content",
                "path": first.map(|m| self.mod_path(instance_id, "mods", &m.filename)).unwrap_or_default(),
                "file": first.map(|m| m.filename.clone()).unwrap_or_default(),
                "versionId": first.map(|m| m.version_id.clone()).unwrap_or_default(),
                "versionNumber": first.map(|m| m.version_number.clone()).unwrap_or_default(),
                "dependencies": done.installed.iter().skip(1).map(|m| m.project_id.clone()).collect::<Vec<_>>(),
                "warnings": warnings,
                "plan": done.plan,
                "installed": done.installed,
            }));
        }
        let instance = self.instances.get(instance_id)?;
        let game_dir = self.instances.game_dir(instance_id)?;
        let loader_name = mod_loader_name(&instance);
        let gv = game_version.filter(|g| !g.trim().is_empty()).map(str::to_string).or_else(|| {
            (!instance.mc_version.trim().is_empty() && instance.mc_version != "unknown").then(|| instance.mc_version.clone())
        });
        let (project, version) = self
            .modrinth_pick(project_id, vid, kind, gv.as_deref(), loader_name, version_type, vid.is_none())
            .await?;
        let file = single_file_of(&version)?;
        let mut dependencies: Vec<String> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        // El mismo contenido pedido dos veces a la vez espera a que acabe la primera; dependencias y manifiesto
        // se resuelven con la coordinación de la instancia (ver `kp_content::gate`).
        let gate = kp_content::gate::gate_for(&game_dir);
        let content_key = if kind == "mod" { kp_content::mr_key(&project.id) } else { format!("mr:{kind}:{}", project.id) };
        let _hold = gate.acquire(content_key.clone(), cancel).await?;
        let already = kp_content::list_installed(&game_dir)?.iter().any(|m| m.is_mod() && m.project_id == project.id);
        if kind == "mod" && !already && loader_name.is_some() {
            // Mod nuevo con loader: plan con su versión fija y registro de dependencias (`apply_plan`).
            let plan = InstallPlan {
                items: vec![PlanItem { project_id: project.id.clone(), title: project.title.clone(), version: version.clone(), required_by: None }],
                ..InstallPlan::default()
            };
            kp_content::apply_plan(&self.dl, &game_dir, &plan, sink, cancel).await?;
            let (deps, dep_warnings) = self
                .install_required_deps(&game_dir, &instance.mc_version, loader_name.unwrap_or(""), &project.id, &version, &content_key, sink, cancel)
                .await;
            dependencies = deps;
            for w in &dep_warnings {
                sink.emit(Event::Log { level: "warn".into(), message: w.clone() });
            }
            warnings.extend(dep_warnings);
        } else {
            {
                single::install_single(
                    &self.dl,
                    &game_dir,
                    kind,
                    SingleEntry {
                        project_id: project.id.clone(),
                        title: project.title.clone(),
                        version_id: version.id.clone(),
                        version_number: version.version_number.clone(),
                        source: "modrinth".to_string(),
                    },
                    &file,
                    sink,
                    cancel,
                )
                .await?;
            }
        }
        let dir = kp_content::kind_dir(kind).unwrap_or("mods");
        Ok(json!({
            "type": "content",
            "path": self.mod_path(instance_id, dir, &file.filename),
            "file": file.filename,
            "versionId": version.id,
            "versionNumber": version.version_number,
            "dependencies": dependencies,
            "warnings": warnings,
        }))
    }

    /// Ruta de un archivo de contenido de la instancia (texto; vacío si no se conoce la carpeta).
    fn mod_path(&self, instance_id: &str, dir: &str, file: &str) -> String {
        self.instances
            .game_dir(instance_id)
            .map(|g| g.join(dir).join(file).to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Instala, sin detenerse por errores, las dependencias obligatorias de `version` (mods con loader)
    /// como dependencias de `root_id`. Devuelve `(proyectos instalados, avisos)`: un fallo no tumba el mod
    /// ya instalado, pero se informa en los avisos y en `Event::Log` de nivel `warn` (H2-14).
    async fn install_required_deps(
        &self,
        game_dir: &Path,
        mc_version: &str,
        loader: &str,
        root_id: &str,
        version: &Version,
        own_key: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> (Vec<String>, Vec<String>) {
        let mut warnings: Vec<String> = Vec::new();
        let mut roots: Vec<(String, Option<String>)> = Vec::new();
        for dep in version.dependencies.iter().filter(|d| d.dependency_type == "required") {
            let pid = match (&dep.project_id, &dep.version_id) {
                (Some(p), _) => p.clone(),
                (None, Some(v)) => match self.modrinth.version(&self.dl, v).await {
                    Ok(found) => found.project_id,
                    Err(e) => {
                        warnings.push(format!("No se pudo leer la dependencia {v}: {}", e.message));
                        continue;
                    }
                },
                (None, None) => continue,
            };
            if pid == root_id || cancel.check().is_err() || roots.iter().any(|(p, _)| *p == pid) {
                continue;
            }
            roots.push((pid, Some(root_id.to_string())));
        }
        if roots.is_empty() {
            return (Vec::new(), warnings);
        }
        // Todas las dependencias en un solo plan y una sola tanda de descargas.
        let own: HashSet<String> = HashSet::from([own_key.to_string()]);
        let installed = match kp_content::install_gated(&self.modrinth, &self.dl, game_dir, mc_version, loader, &roots, false, false, &own, sink, cancel).await {
            Ok(done) => {
                warnings.extend(done.plan.unresolved.iter().map(|u| format!("Dependencia sin resolver: {u}")));
                done.installed.into_iter().map(|m| m.project_id).collect()
            }
            Err(e) => {
                warnings.push(format!("No se pudieron instalar las dependencias del mod: {}", e.message));
                Vec::new()
            }
        };
        (installed, warnings)
    }

    /// Descarga la versión elegida (o la más nueva compatible) de un proyecto de Modrinth a una carpeta
    /// local, sin instancia (destino `downloads` de Kindyr). Devuelve `{ type: "download", path, versionId, versionNumber }`.
    pub async fn modrinth_download(
        &self,
        project_id: &str,
        version_id: Option<&str>,
        kind: Option<&str>,
        game_version: Option<&str>,
        loader: Option<&str>,
        version_type: Option<&str>,
        download_dir: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Value> {
        cancel.check()?;
        // Un tipo inválido es error, no se guarda como mod en la carpeta equivocada (H2-20).
        let kind = install_kind(kind)?;
        let folder = resolve_download_dir(download_dir)?;
        let vid = version_id.map(str::trim).filter(|v| !v.is_empty());
        let (_project, version) = self.modrinth_pick(project_id, vid, kind, game_version, loader, version_type, false).await?;
        let file = single_file_of(&version)?;
        let path = single::download_file(&self.dl, &folder, &file, sink, cancel).await?;
        Ok(json!({
            "type": "download",
            "path": path.to_string_lossy(),
            "file": file.filename,
            "versionId": version.id,
            "versionNumber": version.version_number,
        }))
    }

    // ------------------------------------------------------------------ CurseForge (lecturas)

    /// Búsqueda de CurseForge para Descubrir: `{hits, offset, limit, totalHits}` con la forma de Modrinth.
    /// `class`: all o un tipo (mod, modpack, resourcepack, shader, datapack, plugin); `None` = todos.
    pub async fn cf_discover(
        &self,
        query: &str,
        class: Option<&str>,
        sort: &str,
        loader: &str,
        game_version: Option<&str>,
        category_ids: &[u32],
        offset: u32,
        limit: u32,
    ) -> KpResult<Value> {
        let filter = CfFilter {
            class: class.filter(|c| *c != "all").map(str::to_string),
            category_id: None,
            game_version: clean_mc_version(game_version),
            loader: Some(loader.trim().to_ascii_lowercase()).filter(|l| MOD_LOADERS.contains(&l.as_str())),
            sort: Some(sort.to_string()),
        };
        let limit = limit.clamp(1, 50);
        let offset = offset.min(10_000);
        let page = self.cf_search_with(query.trim(), &filter, category_ids, limit, offset).await?;
        let hits: Vec<Value> = page.mods.iter().map(cf_hit).collect();
        Ok(json!({ "hits": hits, "offset": offset, "limit": limit, "totalHits": page.total_count }))
    }

    /// Ficha de un proyecto de CurseForge con la forma de `getCurseForgeProjectDetails`.
    pub async fn cf_details(&self, mod_id: u64) -> KpResult<Value> {
        let client = self.curseforge_client()?;
        let detail = client.mod_detail(mod_id).await?;
        let m = &detail.info;
        let creators: Vec<Value> = detail
            .authors
            .iter()
            .map(|a| json!({ "name": a.name, "avatarUrl": "", "role": "author", "url": a.url }))
            .collect();
        let gallery: Vec<Value> = detail
            .screenshots
            .iter()
            .map(|s| json!({ "url": s.url, "thumb": s.thumbnail_url, "title": s.title }))
            .collect();
        Ok(json!({
            "provider": "curseforge",
            "projectId": m.id.to_string(),
            "slug": m.slug,
            "title": m.name,
            "summary": m.summary,
            "author": m.author,
            "iconUrl": m.logo_url.clone().unwrap_or_default(),
            "projectType": cf_project_type(m.class_id),
            "downloads": m.download_count,
            "follows": 0,
            "categories": m.categories,
            "loaders": [],
            "gameVersions": detail.latest_game_versions,
            "side": { "client": "", "server": "" },
            "datePublished": m.date_created,
            "dateUpdated": m.date_modified,
            "license": "",
            "links": { "website": m.website_url },
            "donations": [],
            "creators": creators,
            "gallery": gallery,
            "bodyHtml": detail.body_html,
            "url": m.page_url(),
        }))
    }

    /// Archivos de un mod de CurseForge con la forma de `normalizeCurseForgeFileForUI`.
    /// Kindyr añade `_cfRaw` (el archivo crudo de la API), pero el renderer no lo lee en ningún sitio.
    pub async fn cf_files(&self, mod_id: u64, game_version: Option<&str>, loader: &str) -> KpResult<Value> {
        let client = self.curseforge_client()?;
        let loader = loader.trim().to_ascii_lowercase();
        let loader = if loader.is_empty() { None } else { Some(loader) };
        let files = client.files(mod_id, clean_mc_version(game_version).as_deref(), loader.as_deref()).await?;
        Ok(Value::Array(files.iter().map(cf_version).collect()))
    }

    /// Archivo de CurseForge a instalar: el pedido por id o el más nuevo descargable compatible (el loader
    /// solo filtra en mods y modpacks, como en Kindyr).
    async fn cf_pick_file(
        &self,
        mod_id: u64,
        file_id: Option<u64>,
        kind: &str,
        game_version: Option<&str>,
        loader: Option<&str>,
    ) -> KpResult<(Option<String>, CfFile)> {
        let client = self.curseforge_client()?;
        let title = client.mod_info(mod_id).await.ok().map(|m| m.name).filter(|n| !n.is_empty());
        if let Some(id) = file_id {
            let file = client.file(mod_id, id).await?;
            if file.mod_id != mod_id {
                return Err(KpError::new(ErrorCode::InvalidMetadata, "Versión CurseForge no encontrada."));
            }
            return Ok((title, file));
        }
        let loader = loader.map(|l| l.trim().to_ascii_lowercase()).filter(|l| kind == "mod" && MOD_LOADERS.contains(&l.as_str()));
        let files = client.files(mod_id, clean_mc_version(game_version).as_deref(), loader.as_deref()).await?;
        Ok((title, kp_curseforge::pick_primary_file(&files)?.clone()))
    }

    /// Instala un archivo de CurseForge en la instancia (`curseforge-install`): `kind` decide la carpeta
    /// (mod, resourcepack, shader, datapack, plugin) y se registra en el manifiesto con su tipo. Sin
    /// `file_id`, el más nuevo compatible con la versión de Minecraft indicada o la de la instancia.
    /// Devuelve `{ type: "content", path, file, versionId, versionNumber }`.
    pub async fn cf_install_content(
        &self,
        instance_id: &str,
        mod_id: u64,
        file_id: Option<u64>,
        kind: Option<&str>,
        game_version: Option<&str>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Value> {
        cancel.check()?;
        let kind = install_kind(kind)?;
        let instance = self.instances.get(instance_id)?;
        let game_dir = self.instances.game_dir(instance_id)?;
        let gv = game_version.filter(|g| !g.trim().is_empty()).map(str::to_string).or_else(|| {
            (!instance.mc_version.trim().is_empty() && instance.mc_version != "unknown").then(|| instance.mc_version.clone())
        });
        let (title, file) = self.cf_pick_file(mod_id, file_id, kind, gv.as_deref(), mod_loader_name(&instance)).await?;
        let single = cf_single_file(&file)?;
        let version_number = if file.display_name.is_empty() { file.file_name.clone() } else { file.display_name.clone() };
        // El mismo contenido pedido dos veces a la vez espera a que acabe la primera (ver `kp_content::gate`).
        let content_key = if kind == "mod" { kp_content::curseforge::cf_key(mod_id) } else { format!("cf:{kind}:{mod_id}") };
        let _hold = kp_content::gate::gate_for(&game_dir).acquire(content_key, cancel).await?;
        single::install_single(
            &self.dl,
            &game_dir,
            kind,
            SingleEntry {
                project_id: mod_id.to_string(),
                title: title.unwrap_or_else(|| version_number.clone()),
                version_id: file.id.to_string(),
                version_number: version_number.clone(),
                source: "curseforge".to_string(),
            },
            &single,
            sink,
            cancel,
        )
        .await?;
        // Dependencias obligatorias del archivo elegido (H2-15): cada una se instala como en `cf_install`
        // (`install_gated`). Un fallo no tumba el mod ya instalado; se informa en `warnings`.
        let mut dependencies: Vec<String> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        if let (true, Some(loader_name)) = (kind == "mod", mod_loader_name(&instance)) {
            let required: Vec<u64> = file
                .dependencies
                .iter()
                .filter(|d| d.relation_type == REQUIRED_DEPENDENCY && d.mod_id != mod_id)
                .map(|d| d.mod_id)
                .collect();
            if !required.is_empty() {
                let client = self.curseforge_client()?;
                for dep in required {
                    if cancel.check().is_err() {
                        break;
                    }
                    match kp_content::curseforge::install_gated(&client, &self.dl, &game_dir, &instance.mc_version, loader_name, dep, sink, cancel).await {
                        Ok(done) => {
                            dependencies.extend(done.installed.iter().map(|m| m.project_id.clone()));
                            warnings.extend(done.plan.unresolved.iter().map(|u| format!("Dependencia sin resolver: {u}")));
                        }
                        Err(e) => warnings.push(format!("No se pudo instalar la dependencia de CurseForge {dep}: {}", e.message)),
                    }
                }
            }
        }
        for w in &warnings {
            sink.emit(Event::Log { level: "warn".into(), message: w.clone() });
        }
        let dir = kp_content::kind_dir(kind).unwrap_or("mods");
        Ok(json!({
            "type": "content",
            "path": self.mod_path(instance_id, dir, &single.filename),
            "file": single.filename,
            "versionId": file.id.to_string(),
            "versionNumber": version_number,
            "dependencies": dependencies,
            "warnings": warnings,
        }))
    }

    /// Descarga un archivo de CurseForge a una carpeta local, sin instancia. Devuelve
    /// `{ type: "download", path, file, versionId, versionNumber }`.
    pub async fn cf_download(
        &self,
        mod_id: u64,
        file_id: Option<u64>,
        kind: Option<&str>,
        game_version: Option<&str>,
        loader: Option<&str>,
        download_dir: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Value> {
        cancel.check()?;
        // Un tipo inválido es error, no se guarda como mod en la carpeta equivocada (H2-20).
        let kind = install_kind(kind)?;
        let folder = resolve_download_dir(download_dir)?;
        let (_title, file) = self.cf_pick_file(mod_id, file_id, kind, game_version, loader).await?;
        let single = cf_single_file(&file)?;
        let path = single::download_file(&self.dl, &folder, &single, sink, cancel).await?;
        Ok(json!({
            "type": "download",
            "path": path.to_string_lossy(),
            "file": single.filename,
            "versionId": file.id.to_string(),
            "versionNumber": if file.display_name.is_empty() { file.file_name.clone() } else { file.display_name.clone() },
        }))
    }

    // ------------------------------------------------------------------ modpacks, versiones e identificación

    /// Importa un `.mrpack` o un modpack de CurseForge como instancia nueva. Devuelve `{ name, instanceId, warnings }`.
    pub async fn import_pack_file(&self, path: &Path, sink: &dyn EventSink, cancel: &CancelToken) -> KpResult<Value> {
        let instance = match identify::pack_kind(path)? {
            PackKind::Modrinth => self.import_mrpack(path, None, sink, cancel).await?,
            PackKind::CurseForge => self.cf_import_modpack(path, None, None, sink, cancel).await?,
            PackKind::Unknown => {
                return Err(KpError::new(
                    ErrorCode::InvalidMetadata,
                    "El archivo no es un modpack válido: falta modrinth.index.json o manifest.json.",
                ))
            }
        };
        Ok(json!({ "name": instance.name, "instanceId": instance.id, "warnings": [] }))
    }

    /// Exporta la instancia como `.mrpack` en `dest` (como `export-mrpack` de Kindyr). Devuelve el nombre de la instancia.
    /// Entran como archivos de Modrinth los mods, resource packs, shaders y datapacks del manifiesto
    /// cuyo hash coincide; el resto de `mods/`, `resourcepacks/`… viaja en `overrides`.
    pub async fn content_export_mrpack(&self, instance_id: &str, dest: &Path) -> KpResult<String> {
        let report = self.content_export_mrpack_report(instance_id, dest).await?;
        Ok(report["name"].as_str().unwrap_or_default().to_string())
    }

    /// Como `content_export_mrpack`, pero devuelve `{ name, written, skipped: [{ path, reason }] }`: lo que no
    /// entró en el pack (ilegible, enlace simbólico, sobre el tope, nombre sensible...) no se omite en silencio.
    pub async fn content_export_mrpack_report(&self, instance_id: &str, dest: &Path) -> KpResult<Value> {
        let instance = self.instances.get(instance_id)?;
        if instance.mc_version.trim().is_empty() || instance.mc_version == "unknown" {
            return Err(KpError::new(
                ErrorCode::InstanceInvalid,
                "La instancia no tiene versión de Minecraft válida para exportar.",
            ));
        }
        let game_dir = self.instances.game_dir(instance_id)?;
        let mut dependencies = serde_json::Map::new();
        dependencies.insert("minecraft".to_string(), json!(instance.mc_version));
        let loader_key = match instance.loader {
            Loader::Fabric => Some("fabric-loader"),
            Loader::Quilt => Some("quilt-loader"),
            Loader::Forge => Some("forge"),
            Loader::Neoforge => Some("neoforge"),
            Loader::Vanilla => None,
        };
        if let (Some(key), Some(version)) = (loader_key, instance.loader_version.as_deref().filter(|v| !v.is_empty())) {
            dependencies.insert(key.to_string(), json!(version));
        }

        // Un mod entra en `files` solo si su SHA-512 local coincide con el de la versión de Modrinth;
        // si no, va a overrides.
        // Primero, fuera del hilo async, el SHA-512 de cada mod local (E/S de disco y CPU; K-21).
        let hash_dir = game_dir.clone();
        let local_mods: Vec<LocalMod> = run_blocking(move || -> KpResult<Vec<LocalMod>> {
            let mut out = Vec::new();
            for m in kp_content::list_installed(&hash_dir)? {
                if m.source.as_deref().is_some_and(|s| s != "modrinth") || !kp_content::is_safe_filename(&m.filename) {
                    continue;
                }
                let Some(dir) = kp_content::kind_dir(m.kind_key()) else { continue };
                let path = hash_dir.join(dir).join(&m.filename);
                let Ok(meta) = fs::symlink_metadata(&path) else { continue };
                if !meta.is_file() || meta.len() == 0 || meta.len() > u32::MAX as u64 {
                    continue;
                }
                let Ok(sha512) = export::sha512_file(&path) else { continue };
                out.push(LocalMod { dir: dir.to_string(), filename: m.filename.clone(), version_id: m.version_id.clone(), size: meta.len(), sha512 });
            }
            Ok(out)
        })
        .await??;

        // Luego, una consulta a Modrinth por mod: un mod entra en `files` solo si el SHA-512 coincide.
        let mut files: Vec<Value> = Vec::new();
        let mut verified: HashSet<String> = HashSet::new();
        for m in &local_mods {
            let Ok(version) = self.modrinth_raw(&format!("/version/{}", encode_component(&m.version_id)), &[]).await else {
                continue;
            };
            let Some(file) = version["files"].as_array().into_iter().flatten().find(|f| str_of(&f["hashes"], "sha512") == m.sha512) else {
                continue;
            };
            let url = str_of(file, "url");
            let sha1 = str_of(&file["hashes"], "sha1").to_ascii_lowercase();
            if sha1.is_empty() || !kp_content::mrpack::is_allowed_download_url(&url) {
                continue;
            }
            let rel = format!("{}/{}", m.dir, m.filename);
            files.push(json!({
                "path": rel,
                "hashes": { "sha1": sha1, "sha512": m.sha512 },
                "fileSize": m.size,
                "downloads": [url],
                "env": { "client": "required" },
            }));
            verified.insert(rel);
        }

        // Id aleatorio de 8 caracteres (como `versionId` de Kindyr); no es un secreto.
        let version_id: String = {
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let mut seed = (nanos as u64) ^ 0x9E37_79B9_7F4A_7C15;
            (0..8)
                .map(|_| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    BASE62[((seed >> 33) % 62) as usize] as char
                })
                .collect()
        };
        let index = json!({
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": version_id,
            "name": instance.name,
            "dependencies": dependencies,
            "files": files,
        });
        let bytes = serde_json::to_vec_pretty(&index)
            .map_err(|e| KpError::new(ErrorCode::Unknown, "No se pudo serializar el índice del modpack").with_detail(e.to_string()))?;
        // La escritura del zip (lectura de overrides y compresión) también va fuera del hilo async.
        let (dest_job, game_dir_job) = (dest.to_path_buf(), game_dir.clone());
        let report = run_blocking(move || export::write_mrpack_report(&dest_job, &bytes, &game_dir_job, &verified)).await??;
        Ok(json!({ "name": instance.name, "written": report.written, "skipped": report.skipped }))
    }

    /// Versiones de la última compatible de un contenido con proyecto de Modrinth para la instancia
    /// (`getContentLatestCompatible`): la de `date_published` más reciente con el loader real de la
    /// instancia (solo mods) y su versión de Minecraft, sin bajar de canal respecto de la instalada
    /// (`installed_id`; vacío = desconocida, solo releases). `None` si no hay versiones compatibles.
    async fn content_latest(&self, instance: &Instance, kind: &str, project_id: &str, installed_id: &str) -> KpResult<Option<Version>> {
        let mc = clean_mc_version(Some(instance.mc_version.as_str()));
        let loader = if kind == "mod" { mod_loader_name(instance) } else { None };
        let list = self.modrinth.versions(&self.dl, project_id, mc.as_deref(), loader).await?;
        Ok(kp_content::update::newest_in_channel(&list, installed_id))
    }

    /// Las versiones a las que puede pasar un contenido de Modrinth, de la más reciente a la más antigua y solo las
    /// posteriores a la instalada (`kp_content::update::candidates_in_channel`), hasta `MAX_COMPATIBLE_TRIES`. Para
    /// un mod, si la última pide un loader más nuevo, se prueban las siguientes.
    async fn content_candidates(&self, instance: &Instance, kind: &str, project_id: &str, installed_id: &str) -> KpResult<Vec<Version>> {
        let mc = clean_mc_version(Some(instance.mc_version.as_str()));
        let loader = if kind == "mod" { mod_loader_name(instance) } else { None };
        let list = self.modrinth.versions(&self.dl, project_id, mc.as_deref(), loader).await?;
        let mut candidates = kp_content::update::candidates_in_channel(&list, installed_id);
        candidates.truncate(if kind == "mod" { kp_content::update::MAX_COMPATIBLE_TRIES } else { 1 });
        Ok(candidates)
    }

    /// Loader de la instancia con su versión, para comprobar lo que pide cada jar. `None` si no es un loader de
    /// mods o no se conoce su versión: entonces no se comprueba nada.
    fn loader_pin(instance: &Instance) -> Option<kp_content::presence::LoaderPin<'_>> {
        let loader = mod_loader_name(instance)?;
        let version = instance.loader_version.as_deref().map(str::trim).filter(|v| !v.is_empty())?;
        Some(kp_content::presence::LoaderPin { loader, version })
    }

    /// Sube el loader (Fabric o Quilt) de la instancia a la versión **estable** más nueva que cumpla lo que piden
    /// unos jars (`needed`: sus rangos, ver `LoaderIssue::range`) sin romper los mods que ya cargan. Solo sube y nunca
    /// cambia la versión de Minecraft (sigue siendo la base de la instancia).
    ///
    /// `Ok(None)` si no hizo falta o no se pudo (loader sin comprobación, versión desconocida, sin red, ninguna
    /// versión estable sirve, la instalación falló): el llamador busca entonces una versión del mod más antigua. Solo
    /// una cancelación se devuelve como error. El llamador comprueba antes que la instancia no esté en marcha.
    pub(crate) async fn raise_loader_for(
        &self,
        instance_id: &str,
        needed: &[String],
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Option<kp_content::update::LoaderUpdate>> {
        let instance = self.instances.get(instance_id)?;
        let Some(loader) = mod_loader_name(&instance).filter(|l| matches!(*l, "fabric" | "quilt")) else { return Ok(None) };
        let Some(current) = instance.loader_version.as_deref().map(str::trim).filter(|v| !v.is_empty()) else { return Ok(None) };
        if needed.is_empty() {
            return Ok(None);
        }
        let warn = |message: String| sink.emit(Event::Log { level: "warn".into(), message });
        let available: Vec<String> = match self.loader_versions_for(loader, &instance.mc_version).await {
            Ok(list) => list.into_iter().filter(|v| v.stable).map(|v| v.version).collect(),
            Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
            Err(e) => {
                warn(format!("No se pudo consultar las versiones de {loader}: {}", e.message));
                return Ok(None);
            }
        };
        let mods_dir = self.instances.game_dir(instance_id)?.join("mods");
        let installed = run_blocking(move || kp_content::presence::installed_jar_metas(&mods_dir)).await?;
        // Un rango que ningún loader disponible cumple (ni solo) no puede impedir la subida que arregla a los demás.
        let reachable: Vec<String> = needed
            .iter()
            .filter(|r| kp_content::presence::best_loader_upgrade(loader, current, &available, std::slice::from_ref(*r), &installed).is_some())
            .cloned()
            .collect();
        if reachable.is_empty() {
            return Ok(None);
        }
        let Some(target) = kp_content::presence::best_loader_upgrade(loader, current, &available, &reachable, &installed) else {
            return Ok(None);
        };
        cancel.check()?;
        let current = current.to_string();
        // Solo el perfil del loader (un JSON): el juego y las librerías ya están o los baja `prepare` al lanzar. Así
        // subir el loader no vuelve a descargar nada pesado en medio de "Actualizar todo".
        let installed = async {
            let id = self.install_mod_loader_profile(loader, &instance.mc_version, Some(&target)).await?;
            self.instances.update(instance_id, |i| {
                i.loader_version = Some(target.clone());
                i.version_id = id.clone();
                Ok(())
            })
        };
        match installed.await {
            Ok(_) => {
                sink.emit(Event::Log { level: "info".into(), message: format!("{loader} actualizado de {current} a {target} porque hay mods que lo piden.") });
                Ok(Some(kp_content::update::LoaderUpdate { loader: loader.to_string(), from: current, to: target }))
            }
            Err(e) if e.code == ErrorCode::Cancelled => Err(e),
            Err(e) => {
                warn(format!("No se pudo actualizar {loader} a {target}: {}", e.message));
                Ok(None)
            }
        }
    }

    /// Revisa los mods **ya instalados** (haya o no actualizaciones): si alguno pide un Fabric/Quilt Loader más nuevo
    /// y se puede cambiar, lo sube (`raise_loader_for`); devuelve además lo que seguirá impidiendo arrancar, como un mod
    /// que pide una versión de otro que no es la instalada. No instala, borra ni desactiva mods.
    pub async fn instance_fix_mods(
        &self,
        instance_id: &str,
        allow_loader_change: bool,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<ModsCheck> {
        cancel.check()?;
        let instance = self.instances.get(instance_id)?;
        let game_dir = self.instances.game_dir(instance_id)?;
        let mut loader_updated = None;
        if allow_loader_change && Self::loader_pin(&instance).is_some() {
            let mods_dir = game_dir.join("mods");
            let metas = run_blocking(move || kp_content::presence::installed_jar_metas(&mods_dir)).await?;
            let needed: Vec<String> = Self::loader_pin(&instance)
                .map(|pin| metas.iter().filter_map(|m| kp_content::presence::loader_requirement_issue(m, pin)).map(|i| i.range).collect())
                .unwrap_or_default();
            loader_updated = self.raise_loader_for(instance_id, &needed, sink, cancel).await?;
        }
        // Se vuelve a leer: el loader pudo cambiar.
        let instance = self.instances.get(instance_id)?;
        let problems = run_blocking(move || kp_content::presence::installed_problems(&game_dir, Self::loader_pin(&instance))).await??;
        Ok(ModsCheck { loader_updated, problems })
    }

    /// Contenido de la instancia (cualquier tipo con proyecto de Modrinth) que tiene una versión más
    /// nueva (`check-content-updates`). Sin versión registrada, siempre se ofrece la última.
    /// Cada elemento: `{ id, kind, file, projectId, hasUpdate, latestVersionId, latestNumber, latestName, gameVersions, loaders }`.
    pub async fn content_updates(&self, instance_id: &str) -> KpResult<Vec<Value>> {
        let instance = self.instances.get(instance_id)?;
        let items: Vec<Value> = self
            .content_list(instance_id)?
            .into_iter()
            .filter(|i| !str_of(i, "projectId").is_empty() && str_of(i, "source") != "curseforge")
            .collect();
        let mut updates: Vec<Value> = Vec::new();
        for item in &items {
            let current = str_of(item, "versionId");
            let Ok(Some(latest)) = self.content_latest(&instance, &str_of(item, "kind"), &str_of(item, "projectId"), &current).await else {
                continue;
            };
            if !current.is_empty() && latest.id == current {
                continue;
            }
            updates.push(json!({
                "id": str_of(item, "id"),
                "kind": str_of(item, "kind"),
                "file": str_of(item, "file"),
                "projectId": str_of(item, "projectId"),
                "hasUpdate": true,
                "latestVersionId": latest.id,
                "latestNumber": if latest.version_number.is_empty() { latest.name.clone() } else { latest.version_number.clone() },
                "latestName": latest.name,
                "gameVersions": latest.game_versions,
                "loaders": latest.loaders,
            }));
        }
        Ok(updates)
    }

    /// Cambia la versión de un contenido de Modrinth: descarga `version_id` y sustituye el archivo anterior.
    /// Devuelve `{ file, version }`. Para mods también instala las dependencias obligatorias de la versión nueva.
    pub async fn content_set_version(
        &self,
        instance_id: &str,
        kind: &str,
        file: &str,
        version_id: &str,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Value> {
        self.content_update(instance_id, kind, file, Some(version_id), sink, cancel).await
    }

    /// Actualiza un contenido a `version_id` o, sin él, a la última compatible (`update-instance-content`:
    /// falla con "Ya está actualizado." si no hay nada nuevo). Devuelve `{ file, version }`.
    pub async fn content_update(
        &self,
        instance_id: &str,
        kind: &str,
        file: &str,
        version_id: Option<&str>,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Value> {
        self.content_update_auto(instance_id, kind, file, version_id, false, sink, cancel).await
    }

    /// `content_update` para "Actualizar todo" y el botón de actualizar de un mod: si la última versión de un mod
    /// pide un Fabric/Quilt Loader más nuevo que el de la instancia (solo lo dice el jar, se comprueba tras
    /// descargarlo), se resuelve así:
    ///
    /// 1. Con `allow_loader_change` se sube el loader (misma versión de Minecraft) a la versión estable más nueva que
    ///    cumpla lo que pide el jar y lo que ya funciona, y se reintenta la última versión del mod.
    /// 2. Si no se puede (juego abierto, Forge/NeoForge, ninguna versión estable llega...) se instala la versión más
    ///    reciente del mod que sí funciona con el loader de la instancia.
    /// 3. Solo si ninguna sirve falla, con el motivo y sin tocar el mod que había.
    ///
    /// Con una `version_id` elegida a mano no se hace nada de esto: se instala esa y, si pide un loader más nuevo,
    /// se avisa. Devuelve `{ file, version, dependencies, warnings, loaderUpdated, heldBack }`.
    #[allow(clippy::too_many_arguments)]
    pub async fn content_update_auto(
        &self,
        instance_id: &str,
        kind: &str,
        file: &str,
        version_id: Option<&str>,
        allow_loader_change: bool,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<Value> {
        cancel.check()?;
        let (kind, _, _) = kind_def(kind)?;
        let file = safe_name(file)?;
        let wanted = version_id.map(str::trim);
        if wanted.is_some_and(|v| v.is_empty() || v.len() > 128) {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "Versión inválida."));
        }
        let instance = self.instances.get(instance_id)?;
        let game_dir = self.instances.game_dir(instance_id)?;
        let (old_name, project_id, current_id) = {
            let installed = kp_content::list_installed(&game_dir)?;
            let Some(item) = installed.iter().find(|m| m.kind_key() == kind && m.filename == file) else {
                let exists = kind_def(kind).map(|d| game_dir.join(d.1).join(file).exists()).unwrap_or(false);
                return Err(KpError::new(
                    ErrorCode::InstanceInvalid,
                    if exists { "Este archivo fue subido manualmente, no tiene updates." } else { "No existe el contenido seleccionado." },
                ));
            };
            if item.source.as_deref().is_some_and(|s| s != "modrinth") {
                return Err(KpError::new(ErrorCode::InstanceInvalid, "Este contenido no es de Modrinth; su versión no se puede cambiar aquí."));
            }
            (item.filename.clone(), item.project_id.clone(), item.version_id.clone())
        };
        if project_id.is_empty() {
            return Err(KpError::new(ErrorCode::InstanceInvalid, "Este contenido no tiene proyecto de Modrinth."));
        }
        let candidates: Vec<Version> = match wanted {
            Some(vid) => {
                let v = self.modrinth.version(&self.dl, vid).await?;
                if v.project_id != project_id {
                    return Err(KpError::new(ErrorCode::InvalidMetadata, "La versión elegida ya no existe."));
                }
                vec![v]
            }
            None => {
                let list = self.content_candidates(&instance, kind, &project_id, &current_id).await?;
                if list.is_empty() {
                    return Err(KpError::new(ErrorCode::InstanceInvalid, "Ya está actualizado."));
                }
                list
            }
        };
        // Actualizar a "la última" no instala un mod que pide un loader más nuevo que el de la instancia: el juego
        // no arrancaría. Si el usuario eligió esa versión a mano se respeta, pero se le avisa.
        let loader_pin = if kind == "mod" { Self::loader_pin(&instance) } else { None };
        let check_loader = kind == "mod" && wanted.is_none();
        let can_raise_loader = allow_loader_change && check_loader;
        let installed = kp_content::update::install_first_compatible(
            &candidates,
            |candidate| self.replace_with_version(instance_id, kind, &old_name, candidate, check_loader, sink, cancel),
            // La última versión pide un loader más nuevo: antes de renunciar a ella se intenta subir el loader.
            |range| async move {
                if can_raise_loader {
                    self.raise_loader_for(instance_id, &[range], sink, cancel).await
                } else {
                    Ok(None)
                }
            },
        )
        .await?;
        let (chosen_index, updated, loader_updated) = (installed.index, installed.value, installed.loader_updated);
        let version = candidates[chosen_index].clone();
        let mut dependencies: Vec<String> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        if kind == "mod" {
            if let Some(loader) = mod_loader_name(&instance) {
                let (deps, dep_warnings) = self
                    .install_required_deps(&game_dir, &instance.mc_version, loader, &project_id, &version, &kp_content::mr_key(&project_id), sink, cancel)
                    .await;
                for w in &dep_warnings {
                    sink.emit(Event::Log { level: "warn".into(), message: w.clone() });
                }
                dependencies = deps;
                warnings = dep_warnings;
            }
            if wanted.is_some() {
                let jar = game_dir.join("mods").join(&updated.filename);
                if let Some(problem) = loader_pin.and_then(|p| kp_content::presence::jar_loader_problem(&jar, p)) {
                    let warning = format!("{}: {problem}. El juego puede no arrancar.", updated.filename);
                    sink.emit(Event::Log { level: "warn".into(), message: warning.clone() });
                    warnings.push(warning);
                }
            }
        }
        Ok(json!({
            "file": updated.filename,
            "version": updated.version_number,
            "dependencies": dependencies,
            "warnings": warnings,
            "loaderUpdated": loader_updated,
            "heldBack": chosen_index > 0,
        }))
    }

    /// Sustituye `old_name` por `version` (un contenido de Modrinth). Con `check_loader`, un mod cuyo jar pide un
    /// loader más nuevo que el que tiene la instancia **ahora** (se lee en cada llamada: el loader pudo subirse) se
    /// rechaza con `kp_content::update::loader_refusal_range`.
    #[allow(clippy::too_many_arguments)]
    async fn replace_with_version(
        &self,
        instance_id: &str,
        kind: &str,
        old_name: &str,
        version: &Version,
        check_loader: bool,
        sink: &dyn EventSink,
        cancel: &CancelToken,
    ) -> KpResult<kp_content::InstalledMod> {
        let picked = single_file_of(version)?;
        let mut filename = picked.filename.clone();
        if is_disabled(old_name) {
            filename.push_str(".disabled");
        }
        let new = NewFile {
            url: picked.url,
            filename,
            sha1: picked.sha1,
            size: picked.size,
            version_id: version.id.clone(),
            version_number: if version.version_number.is_empty() { version.name.clone() } else { version.version_number.clone() },
        };
        let instance = self.instances.get(instance_id)?;
        let game_dir = self.instances.game_dir(instance_id)?;
        let pin = if check_loader && kind == "mod" { Self::loader_pin(&instance) } else { None };
        replace::replace_file_pinned(&self.dl, &game_dir, kind, old_name, new, "modrinth", pin, sink, cancel).await
    }

    /// Nombre del dueño de un proyecto de Modrinth (su `team`); vacío si no se puede leer.
    async fn modrinth_owner(&self, team: &str) -> String {
        if team.is_empty() {
            return String::new();
        }
        let Ok(members) = self.modrinth_raw(&format!("/team/{}/members", encode_component(team)), &[]).await else {
            return String::new();
        };
        let list = members.as_array().cloned().unwrap_or_default();
        list.iter()
            .find(|m| m["role"].as_str() == Some("owner"))
            .or_else(|| list.first())
            .map(|m| str_of(&m["user"], "username"))
            .unwrap_or_default()
    }

    /// Identifica contenido por su SHA-512 contra Modrinth (`identify-instance-content`). Los mods
    /// reconocidos (de cualquier tipo) se registran en el manifiesto con su tipo. Devuelve `{ identified, checked }`.
    /// No se leen metadatos del .jar (Kindyr tampoco lo hace al identificar).
    pub async fn content_identify(&self, instance_id: &str, limit: u32) -> KpResult<Value> {
        let game_dir = self.instances.game_dir(instance_id)?;
        let limit = limit.clamp(1, 60) as usize;
        let candidates: Vec<Value> = self
            .content_list(instance_id)?
            .into_iter()
            .filter(|i| str_of(i, "projectId").is_empty() && str_of(i, "entryType") == "file")
            .filter(|i| (1..=IDENTIFY_MAX_BYTES).contains(&u64_of(i, "size")))
            .take(limit)
            .collect();
        let mut identified: Vec<Value> = Vec::new();
        for item in &candidates {
            let kind = str_of(item, "kind");
            let file = str_of(item, "file");
            let path = game_dir.join(str_of(item, "dir")).join(&file);
            // El hash lee el archivo entero: va fuera del hilo async (K-21).
            let Ok(Ok(sha512)) = run_blocking(move || export::sha512_file(&path)).await else { continue };
            let Ok(version) = self.modrinth_raw(&format!("/version_file/{sha512}"), &[("algorithm", "sha512".to_string())]).await else {
                continue;
            };
            let project_id = str_of(&version, "project_id");
            let version_id = str_of(&version, "id");
            if project_id.is_empty() || version_id.is_empty() {
                continue;
            }
            let Some(hit) = version["files"].as_array().into_iter().flatten().find(|f| str_of(&f["hashes"], "sha512") == sha512) else {
                continue;
            };
            let sha1 = str_of(&hit["hashes"], "sha1").to_ascii_lowercase();
            let version_number = {
                let n = str_of(&version, "version_number");
                if n.is_empty() {
                    str_of(&version, "name")
                } else {
                    n
                }
            };
            let project = self.modrinth_raw(&format!("/project/{}", encode_component(&project_id)), &[]).await.unwrap_or(Value::Null);
            let title = str_of(&project, "title");
            let project_type = str_of(&project, "project_type");
            let slug = str_of(&project, "slug");
            let author = self.modrinth_owner(&str_of(&project, "team")).await;
            // Best effort, como en Kindyr: si no se puede registrar, el archivo se informa igual.
            let _ = identify::adopt_mod(
                &game_dir,
                InstalledMod {
                    project_id: project_id.clone(),
                    title: title.clone(),
                    version_id: version_id.clone(),
                    version_number: version_number.clone(),
                    filename: file.clone(),
                    sha1,
                    required_by: None,
                    source: Some("modrinth".to_string()),
                    kind: (kind != "mod").then(|| kind.clone()),
                },
            );
            identified.push(json!({
                "id": str_of(item, "id"),
                "kind": kind,
                "file": file,
                "projectId": project_id,
                "versionId": version_id,
                "versionNumber": version_number,
                "title": title,
                "iconUrl": str_of(&project, "icon_url"),
                "author": author,
                "projectType": project_type,
                "url": format!("https://modrinth.com/{project_type}/{slug}"),
            }));
        }
        Ok(json!({ "identified": identified, "checked": candidates.len() }))
    }

    /// Verifica un candidato de Modrinth frente a un proyecto de CurseForge (tipo, título y autor).
    /// Devuelve el nombre del autor en Modrinth, o el motivo del rechazo.
    async fn twin_verify(&self, body: &Value, cf_kind: &str, title: &str, author: &str) -> Result<String, &'static str> {
        let mut cats: Vec<Value> = body["categories"].as_array().cloned().unwrap_or_default();
        cats.extend(body["additional_categories"].as_array().cloned().unwrap_or_default());
        let has_datapack = cats.iter().any(|c| c.as_str() == Some("datapack"));
        let mr_kind = if has_datapack { "datapack".to_string() } else { str_of(body, "project_type") };
        if mr_kind != cf_kind {
            return Err("kind");
        }
        if !titles_similar(title, &str_of(body, "title")) {
            return Err("title");
        }
        let want = twin_norm(author);
        let team = str_of(body, "team");
        if want.is_empty() || team.is_empty() {
            return Err("author");
        }
        let members = self
            .modrinth_raw(&format!("/team/{}/members", encode_component(&team)), &[])
            .await
            .map_err(|_| "author")?;
        members
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| str_of(&m["user"], "username"))
            .find(|name| twin_norm(name) == want)
            .ok_or("author")
    }

    /// Busca el gemelo en Modrinth de un proyecto de CurseForge (`curseforge-find-twin`): primero por
    /// slug exacto y después por búsqueda de título. Devuelve `{ found, author?, project? }` o `{ found: false, reason }`.
    pub async fn cf_find_twin(&self, slug: &str, cf_kind: &str, title: &str, author: &str) -> KpResult<Value> {
        let slug = slug.trim();
        let cf_kind = cf_kind.trim().to_ascii_lowercase();
        if slug.is_empty() {
            return Ok(json!({ "found": false, "reason": "no-slug" }));
        }
        // Modpacks cambian la semántica (crean instancia) y los plugins no tienen tipo espejo.
        if cf_kind == "modpack" || cf_kind == "plugin" {
            return Ok(json!({ "found": false, "reason": "kind" }));
        }
        let mut reason: &str = "missing";
        if let Ok(body) = self.modrinth_raw(&format!("/project/{}", encode_component(slug)), &[]).await {
            if !str_of(&body, "id").is_empty() {
                match self.twin_verify(&body, &cf_kind, title, author).await {
                    Ok(name) => return Ok(twin_found(&body, &name)),
                    Err(r) => reason = r,
                }
            }
        }
        let query = if title.trim().is_empty() { slug } else { title.trim() };
        let Ok(search) = self.modrinth_raw("/search", &[("query", query.to_string()), ("limit", "10".to_string())]).await else {
            return Ok(json!({ "found": false, "reason": "missing" }));
        };
        for hit in search["hits"].as_array().into_iter().flatten().take(8) {
            let hit_slug = str_of(hit, "slug");
            if hit_slug.is_empty() || hit_slug == slug {
                continue;
            }
            let Ok(full) = self.modrinth_raw(&format!("/project/{}", encode_component(&hit_slug)), &[]).await else {
                continue;
            };
            if str_of(&full, "id").is_empty() {
                continue;
            }
            match self.twin_verify(&full, &cf_kind, title, author).await {
                Ok(name) => return Ok(twin_found(&full, &name)),
                Err(r) => reason = r,
            }
        }
        Ok(json!({ "found": false, "reason": reason }))
    }

    /// Guarda la clave de CurseForge en `settings.json`, cifrada con DPAPI en Windows (como Kindyr con
    /// safeStorage) o con AES-256-GCM y clave en llavero o archivo 0600 en Linux, y la pone en uso.
    /// Si no se puede cifrar, no cambia nada.
    pub fn cf_key_save(&self, key: &str) -> KpResult<()> {
        let protected = kp_secrets::protect_in(&self.root, key.as_bytes())?;
        let mut patch = serde_json::Map::new();
        patch.insert(CF_KEY_SETTING.to_string(), json!(hex_encode(&protected)));
        self.settings_set_internal(Value::Object(patch))?;
        self.set_curseforge_key(key.to_string());
        Ok(())
    }

    /// Carga la clave de CurseForge guardada en `settings.json`, si la hay. Devuelve si quedó cargada.
    pub fn cf_key_restore(&self) -> KpResult<bool> {
        let settings = self.settings_get()?;
        let Some(text) = settings[CF_KEY_SETTING].as_str() else {
            return Ok(false);
        };
        let invalid = || KpError::new(ErrorCode::InvalidMetadata, "La clave de CurseForge guardada no es válida.");
        let blob = hex_decode(text).ok_or_else(invalid)?;
        let key = String::from_utf8(kp_secrets::unprotect_in(&self.root, &blob)?).map_err(|_| invalid())?;
        self.set_curseforge_key(key);
        Ok(true)
    }
}

/// Tipo de contenido aceptado al instalar (los de la pestaña más `plugin`); vacío = mod.
fn install_kind(kind: Option<&str>) -> KpResult<&'static str> {
    match kind.map(|k| k.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("mod") => Ok("mod"),
        Some("resourcepack") => Ok("resourcepack"),
        Some("shader") => Ok("shader"),
        Some("datapack") => Ok("datapack"),
        Some("plugin") => Ok("plugin"),
        _ => Err(KpError::new(ErrorCode::InstanceInvalid, "Tipo de contenido inválido.")),
    }
}

/// Loader de mods de la instancia, si tiene uno real.
fn mod_loader_name(instance: &Instance) -> Option<&'static str> {
    crate::mod_loader_of(instance).ok()
}

/// Como `pickLatestVersion` de Kindyr: la de `date_published` más reciente (con archivo descargable);
/// `version_type` filtra por canal.
fn newest_version(list: &[Version], version_type: Option<&str>) -> Option<Version> {
    list.iter()
        .filter(|v| v.primary_file().is_some())
        .filter(|v| version_type.is_none_or(|t| v.version_type == t))
        .fold(None, |best: Option<&Version>, v| match best {
            Some(b) if b.date_published >= v.date_published => Some(b),
            _ => Some(v),
        })
        .cloned()
}

/// Archivo principal de una versión de Modrinth, listo para descargar (URL permitida, nombre saneado).
fn single_file_of(version: &Version) -> KpResult<SingleFile> {
    let f = version
        .primary_file()
        .ok_or_else(|| KpError::new(ErrorCode::InvalidMetadata, "La version elegida no tiene archivo descargable."))?;
    if !kp_content::mrpack::is_allowed_download_url(&f.url) {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "URL de descarga no permitida."));
    }
    Ok(SingleFile { url: f.url.clone(), filename: sanitize_file_name(&f.filename), sha1: f.sha1.clone(), size: f.size })
}

/// Archivo de CurseForge listo para descargar. Sin URL (solo web) o sin sha1 no se descarga.
fn cf_single_file(file: &CfFile) -> KpResult<SingleFile> {
    let url = file.downloadable_url()?.to_string();
    let name = if file.file_name.is_empty() { &file.display_name } else { &file.file_name };
    Ok(SingleFile { url, filename: sanitize_file_name(name), sha1: file.sha1.clone().unwrap_or_default(), size: file.file_length })
}

/// Carpeta de descarga local elegida por el usuario: ruta absoluta de disco local, sin NUL y de longitud
/// razonable. Rechaza UNC (`\\servidor\...`) y rutas de dispositivo (`\\?\`, `\\.\`): tocarlas puede abrir
/// una conexión SMB con autenticación automática (K-19, S2-02).
fn resolve_download_dir(raw: &str) -> KpResult<PathBuf> {
    let raw = raw.trim();
    let bad = raw.is_empty() || raw.contains('\0') || raw.len() > 260;
    let path = PathBuf::from(raw);
    let remote = raw.starts_with("\\\\") || raw.starts_with("//");
    if bad || remote || !path.is_absolute() {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "Ruta de descarga no válida."));
    }
    Ok(path)
}

/// Clave de `settings.json` donde va la clave de CurseForge cifrada (hexadecimal).
const CF_KEY_SETTING: &str = "curseforgeKeyProtected";
/// Alfabeto del `versionId` aleatorio de un `.mrpack`.
const BASE62: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
/// Tamaño máximo de un archivo identificado por hash (como Kindyr).
const IDENTIFY_MAX_BYTES: u64 = 400 * 1024 * 1024;

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

/// Texto normalizado para comparar títulos y autores: minúsculas, sin acentos comunes, solo a-z0-9 separados por espacios.
fn twin_norm(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars().flat_map(char::to_lowercase) {
        let folded = match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        };
        out.push(if folded.is_ascii_alphanumeric() { folded } else { ' ' });
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parecido de títulos: uno contiene al otro, o comparten al menos dos palabras de 3+ letras que cubren la mitad de la más corta.
fn titles_similar(a: &str, b: &str) -> bool {
    let x = twin_norm(a);
    let y = twin_norm(b);
    if x.is_empty() || y.is_empty() {
        return false;
    }
    if x.contains(&y) || y.contains(&x) {
        return true;
    }
    let words = |s: &str| -> HashSet<String> { s.split(' ').filter(|w| w.len() >= 3).map(str::to_string).collect() };
    let (tx, ty) = (words(&x), words(&y));
    if tx.is_empty() || ty.is_empty() {
        return false;
    }
    let shared = tx.iter().filter(|w| ty.contains(*w)).count();
    shared >= 2 && shared as f64 / tx.len().min(ty.len()) as f64 >= 0.5
}

/// Resultado de un gemelo verificado, con la forma que espera el renderer.
fn twin_found(body: &Value, author: &str) -> Value {
    let mut cats: Vec<Value> = body["categories"].as_array().cloned().unwrap_or_default();
    cats.extend(body["additional_categories"].as_array().cloned().unwrap_or_default());
    json!({
        "found": true,
        "author": author,
        "project": {
            "project_id": str_of(body, "id"),
            "id": str_of(body, "id"),
            "slug": str_of(body, "slug"),
            "title": str_of(body, "title"),
            "project_type": str_of(body, "project_type"),
            "categories": cats.clone(),
            "display_categories": cats,
            "icon_url": str_of(body, "icon_url"),
            "downloads": u64_of(body, "downloads"),
            "follows": u64_of(body, "followers"),
        }
    })
}
