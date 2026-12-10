//! Icono de las instancias que nacen de un modpack (Descubrir y "Subir archivo") o de otro launcher.
//!
//! Esos caminos creaban la instancia sin fijar `Instance.icon`, así que quedaba con el icono por defecto aunque el
//! origen tuviera foto. Aquí vive lo común: reconocer una imagen por su cabecera, leer un icono `data:`, traer el
//! logo de un proyecto de Modrinth o de CurseForge y guardarlo como icono de la instancia con `instance_set_icon`.
//!
//! Todo es de mejor esfuerzo: un icono que no se consigue (sin red, URL no permitida, imagen rara) no hace fallar
//! nunca la importación; la instancia queda con el icono por defecto y el motivo se anota en el registro.

use std::io::Read as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use kp_curseforge::CurseForgeClient;
use kp_download::DownloadItem;
use kp_instance::external::{ExternalIcon, MAX_ICON_BYTES};
use kp_instance::Instance;
use kp_types::{CancelToken, ErrorCode, EventSink, KpError, KpResult, NullSink};

use crate::ext_content::{encode_component, str_of};
use crate::ext_instances::IconChoice;
use crate::{log, run_blocking, Core};

/// Servidores de los que se acepta traer el icono de un proyecto: la CDN de Modrinth y las de CurseForge.
const MODRINTH_ICON_HOSTS: [&str; 1] = ["cdn.modrinth.com"];
const CURSEFORGE_ICON_HOSTS: [&str; 2] = ["media.forgecdn.net", "edge.forgecdn.net"];

/// Cuánto se espera, como mucho, por cada paso de red del icono. El icono es un detalle de la importación: sin red
/// (o con Modrinth lento) no debe retrasarla más que esto.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);
const ICON_TIMEOUT: Duration = Duration::from_secs(20);

/// Numera los archivos temporales de esta ejecución (junto al id del proceso, no chocan ni en paralelo).
static STAGED: AtomicU64 = AtomicU64::new(0);

/// Carpeta temporal que se borra entera al soltarla, también si la tarea se corta a medias por el tiempo máximo (el
/// descargador deja un `.part` si lo interrumpen).
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("kindyr-icon-dl-{}-{}", std::process::id(), STAGED.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Extensión que corresponde a la cabecera de la imagen: PNG, JPEG, GIF o WebP. `None` si no es ninguna. Manda la
/// cabecera y no el nombre del archivo, que puede mentir.
pub(crate) fn image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Imagen de un `data:image/<tipo>;base64,<datos>` (el launcher oficial guarda así sus iconos personalizados).
/// `None` si no es de un tipo admitido, no decodifica o pasa de 5 MiB.
pub(crate) fn decode_data_uri(uri: &str) -> Option<Vec<u8>> {
    let (kind, data) = uri.trim().strip_prefix("data:image/")?.split_once(";base64,")?;
    if !matches!(kind.to_ascii_lowercase().as_str(), "png" | "jpeg" | "jpg" | "webp" | "gif") {
        return None;
    }
    let data = data.trim();
    // Antes de decodificar: cada 4 caracteres dan 3 bytes.
    if data.len() as u64 > MAX_ICON_BYTES / 3 * 4 + 4 {
        return None;
    }
    let std = base64::engine::general_purpose::STANDARD;
    let bytes = std.decode(data).or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(data)).ok()?;
    (!bytes.is_empty() && bytes.len() as u64 <= MAX_ICON_BYTES).then_some(bytes)
}

/// Lee el archivo de un icono del origen: en un disco local, real (ni enlace ni carpeta) y de hasta 5 MiB.
fn read_icon_file(path: &Path) -> Result<Vec<u8>, String> {
    let text = path.to_string_lossy();
    if !path.is_absolute() || text.starts_with("\\\\") || text.starts_with("//") {
        return Err("el icono debe estar en un disco local".into());
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("no se pudo leer el icono: {e}"))?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ICON_BYTES {
        return Err("el icono no es un archivo de imagen válido (o pasa de 5 MiB)".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_ICON_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("no se pudo leer el icono: {e}"))?;
    if bytes.len() as u64 > MAX_ICON_BYTES {
        return Err("el icono pasa de 5 MiB".into());
    }
    Ok(bytes)
}

impl Core {
    /// Guarda `bytes` (PNG, JPEG, GIF o WebP, hasta 5 MiB) como icono de la instancia. Pasa por un archivo temporal y
    /// `instance_set_icon`, así que valida y reemplaza el icono anterior igual que al elegirlo a mano.
    pub(crate) fn instance_set_icon_bytes(&self, id: &str, bytes: &[u8]) -> KpResult<Instance> {
        let invalid = |msg: &str| KpError::new(ErrorCode::InstanceInvalid, msg);
        if bytes.is_empty() || bytes.len() as u64 > MAX_ICON_BYTES {
            return Err(invalid("El ícono supera los 5 MiB."));
        }
        let ext = image_ext(bytes).ok_or_else(|| invalid("El ícono debe ser PNG, JPG, WebP o GIF."))?;
        let staged = std::env::temp_dir().join(format!("kindyr-icon-{}-{}.{ext}", std::process::id(), STAGED.fetch_add(1, Ordering::Relaxed)));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)
            .and_then(|mut f| f.write_all(bytes))
            .map_err(|e| {
                let _ = std::fs::remove_file(&staged);
                KpError::from_io("No se pudo guardar el ícono", &e)
            })?;
        let result = self.instance_set_icon(id, IconChoice::File(staged.clone()));
        let _ = std::fs::remove_file(&staged);
        result
    }

    /// Aplica a la instancia importada el icono que traía el launcher de origen. Devuelve el motivo si no se pudo.
    pub(crate) fn apply_external_icon(&self, id: &str, icon: &ExternalIcon) -> Result<Instance, String> {
        let bytes = match icon {
            ExternalIcon::DataUri(uri) => decode_data_uri(uri).ok_or_else(|| "la imagen incrustada no es válida".to_string())?,
            ExternalIcon::File(path) => read_icon_file(Path::new(path))?,
        };
        self.instance_set_icon_bytes(id, &bytes).map_err(|e| e.message)
    }

    /// Descarga la imagen de `url` y la guarda como icono de la instancia. Solo https y solo de los servidores de
    /// `hosts`: la URL viene de la respuesta de una API, no se descarga de cualquier sitio.
    async fn instance_icon_from_url(&self, id: &str, url: &str, hosts: &[&str], cancel: &CancelToken) -> KpResult<Instance> {
        if !kp_content::mrpack::is_https_url_on_hosts(url, hosts) {
            return Err(KpError::new(ErrorCode::InvalidMetadata, "La URL del icono no es de un servidor permitido."));
        }
        let tmp = TempDir::new().map_err(|e| KpError::from_io("No se pudo preparar la descarga del ícono", &e))?;
        let dest = tmp.0.join("icon");
        let item = DownloadItem { url: url.to_string(), dest: dest.clone(), checksum: None, size: None };
        // `NullSink`: es un detalle de la importación y no debe aparecer como una etapa más en la interfaz.
        self.dl.fetch_one(&item, "icon", &NullSink, cancel).await?;
        let bytes = read_icon_file(&dest).map_err(|reason| KpError::new(ErrorCode::InvalidMetadata, format!("Icono descargado no válido: {reason}")))?;
        self.instance_set_icon_bytes(id, &bytes)
    }

    /// Pone a la instancia el icono del proyecto de Modrinth `project` (id o slug). De mejor esfuerzo: nunca falla; si
    /// no se puede devuelve la instancia como estaba y lo anota en el registro.
    pub(crate) async fn with_modrinth_icon(&self, instance: Instance, project: &str, sink: &dyn EventSink, cancel: &CancelToken) -> Instance {
        let work = async {
            let body = self.modrinth_raw(&format!("/project/{}", encode_component(project)), &[]).await?;
            let url = str_of(&body, "icon_url");
            if url.is_empty() {
                return Ok(None); // El proyecto no tiene icono.
            }
            self.instance_icon_from_url(&instance.id, &url, &MODRINTH_ICON_HOSTS, cancel).await.map(Some)
        };
        let done = within(ICON_TIMEOUT, work).await;
        finish_icon(instance, done, sink)
    }

    /// Como `with_modrinth_icon`, con el logo del proyecto `mod_id` de CurseForge.
    pub(crate) async fn with_curseforge_icon(&self, instance: Instance, client: &CurseForgeClient, mod_id: u64, sink: &dyn EventSink, cancel: &CancelToken) -> Instance {
        let work = async {
            let Some(url) = client.mod_info(mod_id).await?.logo_url.filter(|u| !u.is_empty()) else {
                return Ok(None); // El proyecto no tiene logo.
            };
            self.instance_icon_from_url(&instance.id, &url, &CURSEFORGE_ICON_HOSTS, cancel).await.map(Some)
        };
        let done = within(ICON_TIMEOUT, work).await;
        finish_icon(instance, done, sink)
    }

    /// Proyecto de Modrinth al que pertenece un `.mrpack` que el usuario bajó por su cuenta: se reconoce por su SHA-512,
    /// como el resto del contenido subido a mano (solo viaja el hash, no el archivo). `None` si Modrinth no lo conoce,
    /// no hay red o tarda más de `LOOKUP_TIMEOUT`.
    pub(crate) async fn modrinth_project_of_pack(&self, path: &Path) -> Option<String> {
        let path = path.to_path_buf();
        let sha512 = run_blocking(move || kp_content::export::sha512_file(&path)).await.ok()?.ok()?;
        let lookup = async {
            let version = self.modrinth_raw(&format!("/version_file/{sha512}"), &[("algorithm", "sha512".to_string())]).await?;
            Ok(Some(str_of(&version, "project_id")))
        };
        within(LOOKUP_TIMEOUT, lookup).await.ok()?.filter(|project| !project.is_empty())
    }
}

/// Espera `work` como mucho `limit`: pasado ese tiempo es un error (un paso de red que no debe retrasar la importación).
async fn within<T>(limit: Duration, work: impl std::future::Future<Output = KpResult<Option<T>>>) -> KpResult<Option<T>> {
    match tokio::time::timeout(limit, work).await {
        Ok(done) => done,
        Err(_) => Err(KpError::new(ErrorCode::Network, "Se agotó el tiempo de espera.")),
    }
}

/// Resultado de traer un icono: la instancia con el icono nuevo, o tal cual y con una línea en el registro.
fn finish_icon(instance: Instance, done: KpResult<Option<Instance>>, sink: &dyn EventSink) -> Instance {
    match done {
        Ok(Some(updated)) => {
            log(sink, "Icono del modpack aplicado.");
            updated
        }
        Ok(None) => instance,
        Err(e) => {
            log(sink, format!("No se pudo traer el icono del modpack: {}", e.message));
            instance
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nxxxx";

    #[test]
    fn la_cabecera_decide_el_formato() {
        assert_eq!(image_ext(PNG), Some("png"));
        assert_eq!(image_ext(&[0xFF, 0xD8, 0xFF, 0xE0, 0]), Some("jpg"));
        assert_eq!(image_ext(b"GIF89a.."), Some("gif"));
        assert_eq!(image_ext(b"GIF87a.."), Some("gif"));
        assert_eq!(image_ext(b"RIFF\x10\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(image_ext(b"RIFF\x10\0\0\0WAVEfmt "), None, "RIFF de otro tipo");
        assert_eq!(image_ext(b"MZ\x90\0"), None, "un ejecutable no es una imagen");
        assert_eq!(image_ext(b"<svg xmlns="), None, "SVG no se admite");
        assert_eq!(image_ext(b""), None);
    }

    #[test]
    fn el_data_uri_se_decodifica_y_se_acota() {
        // `AAEC` = bytes 0, 1, 2.
        assert_eq!(decode_data_uri("data:image/png;base64,AAEC"), Some(vec![0, 1, 2]));
        assert_eq!(decode_data_uri("  data:image/JPEG;base64,AAEC  "), Some(vec![0, 1, 2]), "el tipo no distingue mayúsculas");
        assert_eq!(decode_data_uri("data:image/png;base64,AAE"), Some(vec![0, 1]), "sin relleno también vale");
        assert_eq!(decode_data_uri("data:text/html;base64,AAEC"), None, "otro tipo MIME");
        assert_eq!(decode_data_uri("data:image/svg+xml;base64,AAEC"), None, "SVG no se admite");
        assert_eq!(decode_data_uri("data:image/png,AAEC"), None, "sin base64");
        assert_eq!(decode_data_uri("data:image/png;base64,!!!"), None, "base64 inválido");
        assert_eq!(decode_data_uri("data:image/png;base64,"), None, "vacío");
        assert_eq!(decode_data_uri("Dirt"), None, "un nombre de icono no es una imagen");
        let enorme = format!("data:image/png;base64,{}", "A".repeat(8 * 1024 * 1024));
        assert_eq!(decode_data_uri(&enorme), None, "pasa de 5 MiB");
    }

    #[test]
    fn solo_se_traen_iconos_de_las_cdn_de_los_proyectos() {
        let modrinth = |u: &str| kp_content::mrpack::is_https_url_on_hosts(u, &MODRINTH_ICON_HOSTS);
        let curse = |u: &str| kp_content::mrpack::is_https_url_on_hosts(u, &CURSEFORGE_ICON_HOSTS);
        assert!(modrinth("https://cdn.modrinth.com/data/AANobbMI/icon.png"));
        assert!(!modrinth("http://cdn.modrinth.com/data/x/icon.png"), "solo https");
        assert!(!modrinth("https://cdn.modrinth.com.evil.example/icon.png"), "el host debe ser exacto");
        assert!(!modrinth("https://evil.example/cdn.modrinth.com/icon.png"));
        assert!(!modrinth("https://user:pw@cdn.modrinth.com/icon.png"), "sin credenciales");
        assert!(!modrinth("https://cdn.modrinth.com:8443/icon.png"), "sin puerto");
        assert!(!modrinth("https://media.forgecdn.net/avatars/1/2/x.png"), "cada plataforma, su CDN");
        assert!(curse("https://media.forgecdn.net/avatars/1/2/x.png"));
        assert!(!curse("https://cdn.modrinth.com/data/x/icon.png"));
        assert!(!curse("file:///C:/Windows/win.ini"));
    }

    fn core_en(tmp: &Path) -> Core {
        Core::new(tmp.join("data"), None, 1).unwrap()
    }

    #[test]
    fn guardar_bytes_como_icono_usa_la_cabecera_y_reemplaza_el_anterior() {
        let tmp = tempfile::tempdir().unwrap();
        let core = core_en(tmp.path());
        let id = core.instances.create("t", "1.0", kp_instance::Loader::Vanilla, None, "1.0", 1024).unwrap().id;
        let dir = core.instances.instance_path(&id).unwrap();

        let inst = core.instance_set_icon_bytes(&id, PNG).unwrap();
        assert_eq!(inst.icon.as_deref(), Some(dir.join("icon.png").to_string_lossy().as_ref()));
        assert_eq!(std::fs::read(dir.join("icon.png")).unwrap(), PNG);

        // Un WebP después: el formato nuevo reemplaza al PNG (queda un solo icono de archivo).
        let webp = b"RIFF\x10\0\0\0WEBPVP8 ";
        let inst = core.instance_set_icon_bytes(&id, webp).unwrap();
        assert_eq!(inst.icon.as_deref(), Some(dir.join("icon.webp").to_string_lossy().as_ref()));
        assert!(!dir.join("icon.png").exists(), "el icono anterior se quita");

        // Lo que no es una imagen no toca el icono actual.
        let err = core.instance_set_icon_bytes(&id, b"MZ\x90\0").unwrap_err();
        assert_eq!(err.code, ErrorCode::InstanceInvalid);
        assert_eq!(core.instances.get(&id).unwrap().icon, inst.icon);
    }

    #[test]
    fn el_icono_externo_se_aplica_desde_archivo_y_desde_data_uri() {
        let tmp = tempfile::tempdir().unwrap();
        let core = core_en(tmp.path());
        let id = core.instances.create("t", "1.0", kp_instance::Loader::Vanilla, None, "1.0", 1024).unwrap().id;
        let origen = tmp.path().join("origen.png");
        std::fs::write(&origen, PNG).unwrap();

        let inst = core.apply_external_icon(&id, &ExternalIcon::File(origen.to_string_lossy().into_owned())).unwrap();
        assert!(inst.icon.is_some());

        // El nombre dice PNG pero el contenido no lo es: no se acepta.
        let falso = tmp.path().join("falso.png");
        std::fs::write(&falso, b"MZ\x90\0").unwrap();
        assert!(core.apply_external_icon(&id, &ExternalIcon::File(falso.to_string_lossy().into_owned())).is_err());
        // Ruta relativa, de red o inexistente.
        assert!(core.apply_external_icon(&id, &ExternalIcon::File("icono.png".into())).is_err());
        assert!(core.apply_external_icon(&id, &ExternalIcon::File(r"\\servidor\recurso\a.png".into())).is_err());
        assert!(core.apply_external_icon(&id, &ExternalIcon::File(tmp.path().join("no-existe.png").to_string_lossy().into_owned())).is_err());

        let b64 = base64::engine::general_purpose::STANDARD.encode(PNG);
        assert!(core.apply_external_icon(&id, &ExternalIcon::DataUri(format!("data:image/png;base64,{b64}"))).is_ok());
        assert!(core.apply_external_icon(&id, &ExternalIcon::DataUri("data:image/png;base64,!!!".into())).is_err());
    }

    /// Guarda los mensajes de registro para poder mostrarlos si una prueba con red falla.
    struct Registro(std::sync::Mutex<Vec<String>>);

    impl EventSink for Registro {
        fn emit(&self, event: kp_types::Event) {
            if let kp_types::Event::Log { message, .. } = event {
                self.0.lock().unwrap().push(message);
            }
        }
    }

    /// Red real (API y CDN de Modrinth): el icono del proyecto acaba como icono de la instancia, con una imagen de
    /// verdad. `cargo test -p kp-core --lib pack_icon -- --ignored`
    #[tokio::test]
    #[ignore = "necesita red (API y CDN de Modrinth)"]
    async fn el_logo_de_un_proyecto_de_modrinth_se_pone_de_verdad() {
        let tmp = tempfile::tempdir().unwrap();
        let core = core_en(tmp.path());
        let instancia = core.instances.create("t", "1.0", kp_instance::Loader::Vanilla, None, "1.0", 1024).unwrap();
        let registro = Registro(std::sync::Mutex::new(Vec::new()));

        let hecho = core.with_modrinth_icon(instancia, "fabulously-optimized", &registro, &CancelToken::new()).await;

        let icono = hecho.icon.unwrap_or_else(|| panic!("no se puso el icono; registro: {:?}", registro.0.lock().unwrap()));
        let bytes = std::fs::read(&icono).unwrap();
        assert!(image_ext(&bytes).is_some(), "lo guardado es una imagen ({} bytes)", bytes.len());
        assert!(icono.starts_with(&*core.instances.instance_path(&hecho.id).unwrap().to_string_lossy()));
        assert_eq!(core.instances.get(&hecho.id).unwrap().icon.as_deref(), Some(icono.as_str()), "queda guardado en instance.json");
    }

    /// Red real: un `.mrpack` sin origen conocido (como uno que el usuario baja del sitio y sube a mano) se reconoce por
    /// su hash en Modrinth y da el mismo proyecto que el origen guardado al descargarlo desde Descubrir.
    #[tokio::test]
    #[ignore = "necesita red (API de Modrinth y descarga de un .mrpack)"]
    async fn un_mrpack_subido_a_mano_se_reconoce_por_su_hash() {
        let tmp = tempfile::tempdir().unwrap();
        let core = core_en(tmp.path());
        let cancel = CancelToken::new();
        let pack = core.download_modpack("fabulously-optimized", None, None, &NullSink, &cancel).await.unwrap();
        let con_origen = crate::read_origin_sidecar(&pack).expect("Descubrir guarda el origen junto al pack");

        std::fs::remove_file(crate::origin_sidecar(&pack)).unwrap(); // Ahora es "un archivo cualquiera".
        let reconocido = core.modrinth_project_of_pack(&pack).await.expect("Modrinth debe reconocer su propio .mrpack");
        assert_eq!(reconocido, con_origen.project_id, "el hash lleva al mismo proyecto que el origen guardado");

        let instancia = core.instances.create("t", "1.0", kp_instance::Loader::Vanilla, None, "1.0", 1024).unwrap();
        let hecho = core.with_modrinth_icon(instancia, &reconocido, &NullSink, &cancel).await;
        assert!(hecho.icon.is_some(), "y con ese proyecto se consigue el icono");
    }
}
