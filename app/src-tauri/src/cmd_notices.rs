// Avisos de recuperación al arrancar: cuentas, ajustes y manifiestos de contenido que se apartaron por estar
// dañados. Los pide `adapter/base.js` (`kindyrAPI.app.recoveryNotices`) y los muestra `common.js`.
//
// Cada aviso se entrega una sola vez. Los de memoria (`settingsRecovered`, `store_recovered` y
// `take_manifest_recovery`) se consumen en la primera llamada del proceso. Las copias `.corrupt-*` que siguen en
// disco solo avisan si se crearon en las últimas 24 h y no constan ya en `avisos-recuperacion.json`.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::State;

use kp_core::kp_instance::Instance;
use kp_core::kp_types::{atomic, KpError};
use kp_core::Core;

use crate::cmd_base::blocking;
use crate::AppState;

/// Antigüedad máxima de una copia `.corrupt-*` en disco para seguir avisando de ella.
const WINDOW_MS: u128 = 24 * 60 * 60 * 1000;
/// Avisos ya mostrados, en la raíz de datos.
const SEEN_FILE: &str = "avisos-recuperacion.json";
/// Mismos nombres que usa kp-content para el manifiesto de contenido y su copia de respaldo.
const MANIFEST_FILE: &str = "kindyr-content.json";
const MANIFEST_BACKUP: &str = "kindyr-content.json.bak";
/// Solo por si la ruta del almacén de cuentas no tuviera nombre (no ocurre en la práctica).
const ACCOUNTS_FALLBACK: &str = "accounts.dat";

/// Los avisos se entregan una vez por proceso: recargar la interfaz no los vuelve a mostrar.
static ENTREGADOS: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Deserialize, Default)]
struct Vistos {
    #[serde(default)]
    avisos: Vec<String>,
}

fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// Milisegundos del sufijo de una copia con nombre `<base>.corrupt-<ms>`; `None` si no lo es.
fn ms_de_copia(nombre: &str, base: &str) -> Option<u128> {
    nombre.strip_prefix(base)?.strip_prefix(".corrupt-")?.parse().ok()
}

/// Copias `<base>.corrupt-<ms>` creadas dentro de la ventana y todavía sin aviso. Las marca en `vistos`
/// con la clave `<clave>|<nombre>`, para que el siguiente arranque no las repita.
fn copias_nuevas(nombres: &[String], base: &str, clave: &str, ahora: u128, vistos: &mut BTreeSet<String>) -> Vec<String> {
    nombres
        .iter()
        .filter(|n| ms_de_copia(n.as_str(), base).is_some_and(|ms| ahora.saturating_sub(ms) <= WINDOW_MS))
        .filter(|n| vistos.insert(format!("{clave}|{n}")))
        .cloned()
        .collect()
}

/// Nombres de los archivos de una carpeta (vacío si no se puede leer).
fn nombres_en(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default()
}

/// La copia de respaldo del manifiesto es JSON legible: así lo deja la restauración desde ella.
/// Es una aproximación para las copias de disco de otra ejecución, donde ya no hay marca en memoria.
fn respaldo_legible(juego: &Path) -> bool {
    std::fs::read(juego.join(MANIFEST_BACKUP)).ok().is_some_and(|b| serde_json::from_slice::<Value>(&b).is_ok())
}

fn aviso_manifiesto(instancia: &Instance, restaurado: bool) -> Value {
    json!({
        "instanceId": instancia.id,
        "name": instancia.name,
        "quarantined": true,
        "restoredFromBackup": restaurado,
    })
}

/// Reúne los avisos pendientes. `vistos` recoge lo que se anuncia ahora, para no repetirlo después.
fn reunir(core: &Core, ahora: u128, vistos: &mut BTreeSet<String>) -> Value {
    // Cuentas: el gestor lo marca al apartar `accounts.dat`, pero esa marca solo vive en este proceso.
    // Una copia reciente en disco también cuenta, para avisar tras reiniciar.
    let almacen = core.accounts.store_path();
    let base = almacen.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| ACCOUNTS_FALLBACK.into());
    let carpeta = almacen.parent().unwrap_or(&core.root);
    let nuevas_cuentas = copias_nuevas(&nombres_en(carpeta), &base, "cuenta", ahora, vistos);
    let cuentas = core.accounts.store_recovered() || !nuevas_cuentas.is_empty();

    // Ajustes: la marca sale de settings_get (se recuperó en este proceso; `settingsReset` si no había copia).
    let ajustes = core.settings_get().unwrap_or(Value::Null);
    let marca = |clave: &str| ajustes.get(clave).and_then(Value::as_bool).unwrap_or(false);

    // Manifiestos de contenido: el aviso de esta ejecución o las copias recientes de cada instancia.
    let mut manifiestos = Vec::new();
    for instancia in core.instances.list().unwrap_or_default() {
        let Ok(juego) = core.instances.game_dir(&instancia.id) else { continue };
        if let Some(rec) = kp_core::kp_content::take_manifest_recovery(&juego) {
            if let Some(nombre) = rec.quarantined.file_name() {
                vistos.insert(format!("manifiesto|{}|{}", instancia.id, nombre.to_string_lossy()));
            }
            manifiestos.push(aviso_manifiesto(&instancia, rec.restored_from_backup));
        }
        let copias: Vec<String> = kp_core::kp_content::quarantined_manifests(&juego)
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        let clave = format!("manifiesto|{}", instancia.id);
        for _copia in copias_nuevas(&copias, MANIFEST_FILE, &clave, ahora, vistos) {
            manifiestos.push(aviso_manifiesto(&instancia, respaldo_legible(&juego)));
        }
    }

    json!({
        "accounts": cuentas,
        "settingsRecovered": marca("settingsRecovered"),
        "settingsReset": marca("settingsReset"),
        "manifests": manifiestos,
    })
}

fn sin_avisos() -> Value {
    json!({ "accounts": false, "settingsRecovered": false, "settingsReset": false, "manifests": [] })
}

fn leer_vistos(root: &Path) -> BTreeSet<String> {
    std::fs::read(root.join(SEEN_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<Vistos>(&b).ok())
        .map(|v| v.avisos.into_iter().collect())
        .unwrap_or_default()
}

fn guardar_vistos(root: &Path, vistos: &BTreeSet<String>) {
    let datos = Vistos { avisos: vistos.iter().cloned().collect() };
    if let Ok(bytes) = serde_json::to_vec_pretty(&datos) {
        // Mejor esfuerzo: si no se escribe, el aviso puede repetirse en el siguiente arranque.
        let _ = atomic::atomic_write(&root.join(SEEN_FILE), &bytes);
    }
}

/// Avisos de recuperación pendientes, una vez por proceso. Ver el comentario del módulo.
#[tauri::command]
pub(crate) async fn k_recovery_notices(state: State<'_, AppState>) -> Result<Value, KpError> {
    if ENTREGADOS.swap(true, Ordering::SeqCst) {
        return Ok(sin_avisos());
    }
    let core = state.core.clone();
    blocking(move || {
        let ahora = now_ms();
        let mut vistos = leer_vistos(&core.root);
        let antes = vistos.clone();
        let avisos = reunir(&core, ahora, &mut vistos);
        if vistos != antes {
            guardar_vistos(&core.root, &vistos);
        }
        Ok(avisos)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const AHORA: u128 = 1_800_000_000_000;

    fn copia(base: &str, horas: u128) -> String {
        format!("{base}.corrupt-{}", AHORA - horas * 3_600_000)
    }

    #[test]
    fn solo_avisa_de_copias_de_las_ultimas_24_horas() {
        let mut vistos = BTreeSet::new();
        let nombres = vec![
            copia("accounts.dat", 1),
            copia("accounts.dat", 25),
            "otro.txt".to_string(),
            "accounts.dat".to_string(),
        ];
        let nuevas = copias_nuevas(&nombres, "accounts.dat", "cuenta", AHORA, &mut vistos);
        assert_eq!(nuevas, vec![copia("accounts.dat", 1)]);
    }

    #[test]
    fn no_repite_un_aviso_ya_mostrado() {
        let mut vistos = BTreeSet::new();
        let nombres = vec![copia("kindyr-content.json", 2)];
        assert_eq!(copias_nuevas(&nombres, "kindyr-content.json", "manifiesto|a", AHORA, &mut vistos).len(), 1);
        assert!(copias_nuevas(&nombres, "kindyr-content.json", "manifiesto|a", AHORA, &mut vistos).is_empty());
        // Otra instancia con el mismo nombre de archivo sí avisa.
        assert_eq!(copias_nuevas(&nombres, "kindyr-content.json", "manifiesto|b", AHORA, &mut vistos).len(), 1);
    }

    #[test]
    fn ignora_nombres_que_no_son_copias() {
        assert_eq!(ms_de_copia("accounts.dat.bak", "accounts.dat"), None);
        assert_eq!(ms_de_copia("accounts.dat.corrupt-abc", "accounts.dat"), None);
        assert_eq!(ms_de_copia("kindyr-content.json.corrupt-42", "kindyr-content.json"), Some(42));
    }

    #[test]
    fn reunir_avisa_de_copias_recientes_del_disco_una_sola_vez() {
        let root = std::env::temp_dir().join(format!("kindyr-avisos-core-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&root).unwrap();
        let core = Core::new(&root, None, 1).expect("core de prueba");
        let inst = core
            .instances
            .create("Prueba", "1.20.1", kp_core::kp_instance::Loader::Vanilla, None, "1.20.1", 2048)
            .expect("instancia de prueba");
        let juego = core.instances.game_dir(&inst.id).unwrap();
        std::fs::create_dir_all(&juego).unwrap();
        let ahora = now_ms();
        // Manifiesto dañado hace una hora, con copia de respaldo legible.
        std::fs::write(juego.join(format!("{MANIFEST_FILE}.corrupt-{}", ahora - 3_600_000)), b"{roto").unwrap();
        std::fs::write(juego.join(MANIFEST_BACKUP), b"{}").unwrap();
        // Cuentas: una copia de hace 25 h (fuera de la ventana) y otra de hace un minuto.
        std::fs::write(root.join(format!("accounts.dat.corrupt-{}", ahora - 90_000_000)), b"x").unwrap();
        std::fs::write(root.join(format!("accounts.dat.corrupt-{}", ahora - 60_000)), b"x").unwrap();

        let mut vistos = BTreeSet::new();
        let primero = reunir(&core, ahora, &mut vistos);
        assert_eq!(primero["accounts"], json!(true));
        assert_eq!(primero["settingsRecovered"], json!(false));
        let manifiestos = primero["manifests"].as_array().unwrap();
        assert_eq!(manifiestos.len(), 1);
        assert_eq!(manifiestos[0]["instanceId"], json!(inst.id));
        assert_eq!(manifiestos[0]["restoredFromBackup"], json!(true));

        // Siguiente arranque: los avisos ya constan en el registro, así que no se repiten.
        let segundo = reunir(&core, ahora, &mut vistos);
        assert_eq!(segundo["accounts"], json!(false));
        assert!(segundo["manifests"].as_array().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn los_avisos_vistos_sobreviven_al_reinicio() {
        let dir = std::env::temp_dir().join(format!("kindyr-avisos-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut vistos = BTreeSet::new();
        vistos.insert("cuenta|accounts.dat.corrupt-1".to_string());
        guardar_vistos(&dir, &vistos);
        assert_eq!(leer_vistos(&dir), vistos);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
