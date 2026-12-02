//! Instalación de un único archivo de contenido (resource pack, shader, datapack, plugin o un mod
//! concreto) y descarga de un archivo suelto a una carpeta cualquiera. Como Kindyr, no resuelve
//! dependencias: eso queda para el flujo de mods (`plan_install`). El archivo se verifica con su sha1.

use std::path::{Path, PathBuf};

use kp_download::{Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, ErrorCode, EventSink, KpError, KpResult};

use crate::{is_safe_filename, is_secure_download_url, kind_dir, retire_old_files, with_manifest, InstalledMod, MANIFEST_VERSION, STAGE};

/// Archivo ya resuelto por el llamador (URL y hash de la API del proveedor).
pub struct SingleFile {
    pub url: String,
    pub filename: String,
    pub sha1: String,
    pub size: u64,
}

fn invalid(message: &str) -> KpError {
    KpError::new(ErrorCode::InvalidMetadata, message)
}

/// Valida URL (solo HTTPS), nombre y hash; devuelve el sha1 en minúsculas. Sin hash no se descarga
/// (como `downloadSingleFileVerified` de Kindyr).
fn check_file(file: &SingleFile) -> KpResult<String> {
    if !is_secure_download_url(&file.url) {
        return Err(invalid("URL de descarga inválida (solo HTTPS)."));
    }
    if !is_safe_filename(&file.filename) {
        return Err(invalid("Nombre de archivo no válido en la respuesta del proveedor.").with_detail(file.filename.clone()));
    }
    let sha1 = file.sha1.trim().to_ascii_lowercase();
    if sha1.is_empty() {
        return Err(invalid("Descarga bloqueada por seguridad: el proveedor no entrega un hash verificable."));
    }
    Ok(sha1)
}

/// Descarga `file` a `folder` (se crea si falta) verificando el sha1. Devuelve la ruta final.
pub async fn download_file(
    dl: &Downloader,
    folder: &Path,
    file: &SingleFile,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<PathBuf> {
    cancel.check()?;
    let sha1 = check_file(file)?;
    tokio::fs::create_dir_all(folder)
        .await
        .map_err(|e| KpError::from_io("No se pudo crear la carpeta de destino", &e))?;
    let dest = folder.join(&file.filename);
    let item = DownloadItem {
        url: file.url.clone(),
        dest: dest.clone(),
        checksum: Some(Checksum::Sha1(sha1)),
        size: (file.size > 0).then_some(file.size),
    };
    dl.fetch_one(&item, STAGE, sink, cancel).await?;
    Ok(dest)
}

/// Datos del proyecto y de la versión para el manifiesto.
pub struct SingleEntry {
    pub project_id: String,
    pub title: String,
    pub version_id: String,
    pub version_number: String,
    /// "modrinth" | "curseforge".
    pub source: String,
}

/// Instala `file` en la carpeta del tipo `kind` de la instancia y lo registra en el manifiesto. Si ya
/// había una entrada del mismo proyecto y tipo, la sustituye y borra su archivo anterior.
pub async fn install_single(
    dl: &Downloader,
    game_dir: &Path,
    kind: &str,
    entry: SingleEntry,
    file: &SingleFile,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<InstalledMod> {
    let dir = kind_dir(kind).ok_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "Tipo de contenido inválido."))?;
    let kind = kind.trim().to_ascii_lowercase();
    let folder = game_dir.join(dir);
    // Si el archivo no existía, esta operación lo crea: si luego falla el manifiesto, solo se borra entonces
    // (un archivo preexistente que `file_matches` dio por bueno no se toca; S7-02).
    let created = !folder.join(&file.filename).exists();
    let dest = download_file(dl, &folder, file, sink, cancel).await?;
    let sha1 = file.sha1.trim().to_ascii_lowercase();
    let new_entry = InstalledMod {
        project_id: entry.project_id,
        title: entry.title,
        version_id: entry.version_id,
        version_number: entry.version_number,
        filename: file.filename.clone(),
        sha1,
        required_by: None,
        source: Some(entry.source),
        kind: (kind != "mod").then(|| kind.clone()),
    };
    let saved = with_manifest(game_dir, |manifest| {
        let mut old_file: Option<String> = None;
        if let Some(slot) = manifest
            .mods
            .iter_mut()
            .find(|m| m.kind_key() == kind && m.project_id == new_entry.project_id)
        {
            if slot.filename != new_entry.filename {
                old_file = Some(slot.filename.clone());
            }
            *slot = new_entry.clone();
        } else {
            manifest.mods.push(new_entry.clone());
        }
        manifest.version = MANIFEST_VERSION;
        Ok(old_file)
    });
    let old_file = match saved {
        Ok(old) => old,
        Err(e) => {
            if created {
                let _ = std::fs::remove_file(&dest);
            }
            return Err(e);
        }
    };
    // El manifiesto ya apunta al archivo nuevo: el viejo se quita sin poder hacer fallar la operación. Si está
    // en uso se desactiva o se avisa por el log (antes el fallo se descartaba y quedaba un jar duplicado).
    if let Some(old) = old_file {
        retire_old_files(&folder, &old, &file.filename, sink);
    }
    Ok(new_entry)
}
