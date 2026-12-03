//! K-31 / S5-05: app.db de Modrinth App se lee en solo lectura e inmutable, sin copiarla, y las copias
//! huérfanas de más de una hora se borran al listar. Para ver si se copia algo, la carpeta temporal se
//! redirige a una carpeta propia de la prueba (TMP/TEMP/TMPDIR). Por eso todo va en una sola función: es
//! el único test de este binario y no hay otros hilos que usen la temporal.
//! Datos sintéticos; nada de red ni de la instalación real de Modrinth App.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use kp_instance::external::list_instances;
use tempfile::TempDir;

/// Marca la antigüedad de una carpeta (su fecha de modificación) para simular una copia huérfana.
#[cfg(windows)]
fn envejecer(dir: &Path, cuando: SystemTime) {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let f = fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)
        .expect("abrir la carpeta para cambiar su fecha");
    f.set_modified(cuando).expect("cambiar la fecha de la carpeta");
}

#[cfg(not(windows))]
fn envejecer(dir: &Path, cuando: SystemTime) {
    fs::File::open(dir).unwrap().set_modified(cuando).unwrap();
}

fn crear_app_db(path: &Path) {
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute_batch(
        "CREATE TABLE instances (id TEXT, name TEXT, path TEXT);
         CREATE TABLE instance_content_sets (instance_id TEXT, game_version TEXT, loader TEXT, loader_version TEXT);
         CREATE TABLE settings (custom_dir TEXT);
         INSERT INTO instances VALUES ('ab12', 'Perfil', 'perfil-1');
         INSERT INTO instance_content_sets VALUES ('ab12', '1.20.1', 'fabric', '0.15.0');",
    )
    .unwrap();
}

/// Nombres de las entradas de `dir`, ordenados.
fn nombres(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|d| d.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn modrinth_no_copia_app_db_y_barre_las_copias_huerfanas() {
    let tmp = TempDir::new().unwrap();

    // Carpeta temporal privada para esta prueba: cualquier copia de app.db aparecería aquí.
    let temp_privada = tmp.path().join("temp-privada");
    fs::create_dir_all(&temp_privada).unwrap();
    std::env::set_var("TMP", &temp_privada);
    std::env::set_var("TEMP", &temp_privada);
    std::env::set_var("TMPDIR", &temp_privada);

    // 1) app.db bloqueada en exclusiva por otro proceso (Modrinth App abierta).
    let root = tmp.path().join("ModrinthApp");
    fs::create_dir_all(root.join("profiles/perfil-1")).unwrap();
    crear_app_db(&root.join("app.db"));
    let bloqueo = rusqlite::Connection::open(root.join("app.db")).unwrap();
    bloqueo.execute_batch("BEGIN EXCLUSIVE;").unwrap();

    let l = list_instances("modrinth", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    let e = l.instances.iter().find(|e| e.id == "ab12").expect("la fila debe leerse con la base bloqueada");
    assert!(e.supported, "{:?}", e.reason);
    assert_eq!(e.minecraft_version.as_deref(), Some("1.20.1"));
    assert_eq!(nombres(&root), vec!["app.db", "profiles"], "no se crean -wal, -shm ni -journal junto a app.db");
    assert!(nombres(&temp_privada).is_empty(), "con la base bloqueada no se copia app.db a la temporal");
    bloqueo.execute_batch("ROLLBACK;").unwrap();

    // 2) Ruta con caracteres que en una URI hay que codificar (`#`, `%`, `?`, espacios, no ASCII).
    let raro = tmp.path().join("Modrinth #1 100% ñ");
    fs::create_dir_all(raro.join("profiles/perfil-1")).unwrap();
    crear_app_db(&raro.join("app.db"));
    let l = list_instances("modrinth", &raro);
    assert!(l.error.is_none(), "{:?}", l.error);
    let e = l.instances.iter().find(|e| e.id == "ab12").expect("la fila debe leerse con la ruta codificada");
    assert!(e.supported, "{:?}", e.reason);
    assert!(nombres(&temp_privada).is_empty(), "la ruta con caracteres especiales se abre sin copia");

    // 3) Copias huérfanas: una de hace dos horas (se borra) y una reciente (se conserva).
    let vieja = temp_privada.join(format!("kindyr-modrinth-db-vieja-{}", std::process::id()));
    fs::create_dir_all(&vieja).unwrap();
    fs::write(vieja.join("app.db"), b"copia huerfana").unwrap();
    envejecer(&vieja, SystemTime::now() - Duration::from_secs(2 * 60 * 60));
    let reciente = temp_privada.join(format!("kindyr-modrinth-db-reciente-{}", std::process::id()));
    fs::create_dir_all(&reciente).unwrap();
    fs::write(reciente.join("app.db"), b"copia en curso").unwrap();
    // Una carpeta ajena con nombre parecido no se toca aunque sea antigua.
    let ajena = temp_privada.join("otra-cosa-antigua");
    fs::create_dir_all(&ajena).unwrap();
    envejecer(&ajena, SystemTime::now() - Duration::from_secs(2 * 60 * 60));

    let l = list_instances("modrinth", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    assert!(!vieja.exists(), "la copia de más de una hora se borra al listar");
    assert!(reciente.exists(), "la copia reciente se conserva");
    assert!(ajena.exists(), "solo se borran carpetas con el prefijo de copia");
    let _ = fs::remove_dir_all(&reciente);
}
