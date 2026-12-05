//! Cambio de versión de un contenido instalado (mod, resource pack, shader, datapack): descarga el
//! archivo de la versión elegida, quita el anterior y actualiza su entrada del manifiesto.
//! No resuelve dependencias de la nueva versión (lo hace el llamador).

use std::path::Path;

use kp_download::{Checksum, DownloadItem, Downloader};
use kp_types::{CancelToken, ErrorCode, EventSink, KpError, KpResult};

use crate::presence::{self, LoaderPin};
use crate::{is_safe_filename, kind_dir, read_manifest, require_verified_download, retire_old_files, with_manifest, InstalledMod, STAGE};

/// Archivo nuevo ya resuelto por el llamador (URL y hashes de la API del proveedor).
pub struct NewFile {
    pub url: String,
    pub filename: String,
    pub sha1: String,
    pub size: u64,
    pub version_id: String,
    pub version_number: String,
}

/// Sustituye `old_filename` (entrada del manifiesto) por `new` en un mod. Devuelve la entrada actualizada.
pub async fn replace_mod_file(
    dl: &Downloader,
    game_dir: &Path,
    old_filename: &str,
    new: NewFile,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<InstalledMod> {
    replace_file(dl, game_dir, "mod", old_filename, new, "modrinth", sink, cancel).await
}

/// Sustituye `old_filename` (entrada del manifiesto de ese `kind`) por `new`. `source` es el proveedor
/// del archivo nuevo ("modrinth" | "curseforge"). Devuelve la entrada actualizada.
pub async fn replace_file(
    dl: &Downloader,
    game_dir: &Path,
    kind: &str,
    old_filename: &str,
    new: NewFile,
    source: &str,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<InstalledMod> {
    replace_file_pinned(dl, game_dir, kind, old_filename, new, source, None, sink, cancel).await
}

/// Como `replace_file`, pero con el loader de la instancia: si el jar nuevo es un mod que pide un Fabric/Quilt
/// Loader más nuevo, no se instala (el archivo anterior y el manifiesto quedan como estaban, y el jar descargado
/// se borra) y se devuelve un error que dice qué pide. Solo mira jars de `mods/`.
#[allow(clippy::too_many_arguments)]
pub async fn replace_file_pinned(
    dl: &Downloader,
    game_dir: &Path,
    kind: &str,
    old_filename: &str,
    new: NewFile,
    source: &str,
    pin: Option<LoaderPin<'_>>,
    sink: &dyn EventSink,
    cancel: &CancelToken,
) -> KpResult<InstalledMod> {
    cancel.check()?;
    let dir = kind_dir(kind).ok_or_else(|| KpError::new(ErrorCode::InstanceInvalid, "Tipo de contenido inválido."))?;
    let kind = kind.trim().to_ascii_lowercase();
    if !is_safe_filename(&new.filename) {
        return Err(KpError::new(ErrorCode::InvalidMetadata, "Nombre de archivo no válido en la respuesta del proveedor"));
    }
    let manifest = read_manifest(game_dir)?;
    if manifest.mods.iter().any(|m| m.kind_key() == kind && m.filename == new.filename && m.filename != old_filename) {
        return Err(KpError::new(ErrorCode::InstanceInvalid, "Ya hay otro contenido con ese archivo."));
    }
    let folder = game_dir.join(dir);
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|e| KpError::from_io("No se pudo crear la carpeta del contenido", &e))?;
    // Mismo criterio que `single.rs`: URL https y hash obligatorio (S7-04).
    let sha1 = require_verified_download(&new.url, &new.sha1, &new.filename)?;
    let dest = folder.join(&new.filename);
    // Si el archivo nuevo no existía, esta operación lo crea: si luego falla el manifiesto, solo ese se borra.
    let created = !dest.exists();
    let item = DownloadItem {
        url: new.url.clone(),
        dest: dest.clone(),
        checksum: Some(Checksum::Sha1(sha1.clone())),
        size: (new.size > 0).then_some(new.size),
    };
    dl.fetch_all(vec![item], STAGE, sink, cancel).await?;
    if kind == "mod" {
        if let Some(problem) = pin.and_then(|p| presence::jar_loader_problem(&dest, p)) {
            if created {
                let _ = std::fs::remove_file(&dest);
            }
            return Err(crate::update::loader_refusal(&new.filename, &problem));
        }
    }

    // Orden seguro (S7-01): archivo nuevo verificado -> manifiesto -> borrar el viejo. Se vuelve a leer bajo
    // candado: el manifiesto pudo cambiar durante la descarga.
    let committed = with_manifest(game_dir, |manifest| {
        let Some(entry) = manifest.mods.iter_mut().find(|m| m.kind_key() == kind && m.filename == old_filename) else {
            return Err(KpError::new(ErrorCode::InstanceInvalid, "No existe el contenido seleccionado."));
        };
        entry.version_id = new.version_id.clone();
        entry.version_number = new.version_number.clone();
        entry.filename = new.filename.clone();
        entry.sha1 = sha1;
        entry.source = Some(source.to_string());
        Ok(entry.clone())
    });
    let updated = match committed {
        Ok(entry) => entry,
        Err(e) => {
            // Sin registro no se deja un archivo suelto: solo se borra lo que creó esta operación.
            if created {
                let _ = std::fs::remove_file(&dest);
            }
            return Err(e);
        }
    };

    // El manifiesto ya apunta al archivo nuevo: quitar el viejo no puede hacer fallar la operación. Si está en
    // uso (jar abierto por el juego) se desactiva o se avisa por el log, pero se devuelve `Ok`.
    if old_filename != new.filename {
        retire_old_files(&folder, old_filename, &new.filename, sink);
    }
    Ok(updated)
}
