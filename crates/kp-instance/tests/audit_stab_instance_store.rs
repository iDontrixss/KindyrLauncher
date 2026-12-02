//! Auditoría de estabilidad (STB): concurrencia y corrupción en `InstanceStore`.
//! Cada test aserta el comportamiento DESEADO; falla si el bug existe. Imprime la tasa de reproducción.
//! Ejecutar: cargo test -p kp-instance --test audit_stab_instance_store -- --nocapture --test-threads=1

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use kp_instance::{InstanceStore, Loader};

const ROUNDS: usize = 20;
const THREADS: usize = 8;
const PER_THREAD: usize = 25;

/// STB-02: `InstanceStore::update` es leer-modificar-escribir sin candado y con un único `instance.json.tmp`
/// compartido. Con actualizaciones concurrentes se pierden cambios y/o fallan con error de E/S.
#[test]
fn concurrent_update_loses_writes_or_errors() {
    let mut rounds_with_anomaly = 0usize;
    let (mut total_err, mut total_lost) = (0usize, 0usize);
    for _ in 0..ROUNDS {
        let tmp = tempfile::tempdir().unwrap();
        let store = Arc::new(InstanceStore::new(tmp.path()));
        let inst = store.create("Mundo", "1.21.1", Loader::Vanilla, None, "1.21.1", 2048).unwrap();
        store.update(&inst.id, |i| { i.play_time_ms = Some(0); Ok(()) }).unwrap();
        let ok = Arc::new(AtomicUsize::new(0));
        let err = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = (0..THREADS)
            .map(|_| {
                let (store, id, ok, err) = (store.clone(), inst.id.clone(), ok.clone(), err.clone());
                std::thread::spawn(move || {
                    for _ in 0..PER_THREAD {
                        match store.update(&id, |i| { i.play_time_ms = Some(i.play_time_ms.unwrap_or(0) + 1); Ok(()) }) {
                            Ok(_) => { ok.fetch_add(1, Ordering::SeqCst); }
                            Err(_) => { err.fetch_add(1, Ordering::SeqCst); }
                        }
                    }
                })
            })
            .collect();
        for h in handles { h.join().unwrap(); }
        let (ok, err) = (ok.load(Ordering::SeqCst), err.load(Ordering::SeqCst));
        // Tras el choque el archivo puede incluso quedar ilegible: get() puede fallar.
        let final_value = store.get(&inst.id).ok().and_then(|i| i.play_time_ms).unwrap_or(0) as usize;
        let lost = ok.saturating_sub(final_value);
        total_err += err;
        total_lost += lost;
        if err > 0 || lost > 0 { rounds_with_anomaly += 1; }
    }
    println!("STB-02 rondas con anomalía: {rounds_with_anomaly}/{ROUNDS}; errores de update: {total_err}; actualizaciones perdidas: {total_lost} (de {} por ronda)", THREADS * PER_THREAD);
    assert_eq!(rounds_with_anomaly, 0, "update concurrente: {rounds_with_anomaly}/{ROUNDS} rondas con errores o pérdidas");
}

/// STB-02b: un lector concurrente de `get`/`list` mientras otro escribe no debería ver errores
/// (la escritura es temporal + rename, pero en Windows el rename sobre un archivo abierto puede fallar).
#[test]
fn reader_during_writes_sees_no_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(InstanceStore::new(tmp.path()));
    let inst = store.create("Mundo", "1.21.1", Loader::Vanilla, None, "1.21.1", 2048).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let write_err = Arc::new(AtomicUsize::new(0));
    let w = {
        let (store, id, stop, write_err) = (store.clone(), inst.id.clone(), stop.clone(), write_err.clone());
        std::thread::spawn(move || {
            let mut n = 0u64;
            while !stop.load(Ordering::SeqCst) {
                n += 1;
                if store.update(&id, |i| { i.play_time_ms = Some(n); Ok(()) }).is_err() { write_err.fetch_add(1, Ordering::SeqCst); }
            }
        })
    };
    let (mut read_err, mut missing_in_list, mut reads) = (0usize, 0usize, 0usize);
    let t0 = std::time::Instant::now();
    while t0.elapsed() < Duration::from_secs(3) {
        reads += 1;
        if store.get(&inst.id).is_err() { read_err += 1; }
        if store.list().map(|l| l.is_empty()).unwrap_or(true) { missing_in_list += 1; }
    }
    stop.store(true, Ordering::SeqCst);
    w.join().unwrap();
    println!("STB-02b lecturas: {reads}; get() con error: {read_err}; list() sin la instancia: {missing_in_list}; update() con error: {}", write_err.load(Ordering::SeqCst));
    assert_eq!(read_err + missing_in_list, 0, "el lector vio {read_err} errores de get y {missing_in_list} listados sin la instancia");
}

/// STB-03: un `instance.json` corrupto hace desaparecer la instancia de `list()` sin ningún aviso, y
/// `game_dir()` (que traga el error de lectura) devuelve la carpeta por defecto en vez de la externa.
#[test]
fn corrupt_instance_json_vanishes_silently() {
    let tmp = tempfile::tempdir().unwrap();
    let store = InstanceStore::new(tmp.path());
    let inst = store.create("Mundo", "1.21.1", Loader::Vanilla, None, "1.21.1", 2048).unwrap();
    let external = tmp.path().join("fuera").join("mi juego");
    std::fs::create_dir_all(&external).unwrap();
    store.update(&inst.id, |i| { i.external_game_dir = Some(external.clone()); Ok(()) }).unwrap();
    assert_eq!(store.game_dir(&inst.id).unwrap(), external);

    // Corrupción (p. ej. disco dañado o edición a mano): archivo vacío.
    std::fs::write(tmp.path().join("instances").join(&inst.id).join("instance.json"), b"").unwrap();

    // EST-13: con la copia instance.json.bak, get() repara el archivo en vez de fallar.
    let got = store.get(&inst.id);
    let get_err = got.is_err();
    let listed = store.list().unwrap();
    let gd = store.game_dir(&inst.id).unwrap();
    println!("STB-03 get() da error: {get_err}; list() devuelve {} instancias (carpeta con datos sigue en disco); game_dir() = {}", listed.len(), gd.display());
    assert!(got.is_ok_and(|i| i.repaired), "get() debería reparar instance.json desde su copia de respaldo");
    // Deseado: list() no oculta la instancia rota (o al menos la informa) y game_dir() no inventa otra ruta.
    assert!(!listed.is_empty(), "list() oculta en silencio la instancia con instance.json corrupto");
    assert_eq!(gd, external, "game_dir() ignora el error y devuelve la carpeta por defecto en vez de la externa");
}

/// STB-04: dos instancias con nombres que difieren solo en no-ASCII/símbolos colisionan en el slug
/// (no es un bug: se resuelve con sufijo), pero comprobamos rutas largas: un nombre de 64 caracteres
/// bajo una raíz profunda supera MAX_PATH (260) y la creación falla o produce rutas no usables.
#[test]
fn deep_root_long_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let mut root = tmp.path().to_path_buf();
    // Raíz de ~200 caracteres (usuario con ruta larga / sincronizado en OneDrive).
    for _ in 0..8 { root.push("carpeta-bastante-larga-xx"); }
    let store = InstanceStore::new(&root);
    let name = "a".repeat(64);
    let r = store.create(&name, "1.21.1", Loader::Vanilla, None, "1.21.1", 2048);
    let len = root.join("instances").join("a".repeat(32)).join("minecraft").join("resourcepacks").as_os_str().len();
    println!("STB-04 longitud de ruta base: {len}; create() => {:?}", r.as_ref().map(|i| i.id.clone()).map_err(|e| e.message.clone()));
    assert!(r.is_ok(), "create falla con raíz profunda");
}

/// STB-13 (solo Windows): borrar una instancia con un archivo bloqueado (JVM huérfana de otra sesión,
/// antivirus, un Explorador abierto, un mundo en copia de seguridad) no debe dejarla a medias. Antes,
/// `remove_dir_all` borraba `instance.json` primero y la instancia desaparecía de `list()` con sus
/// mundos en disco. Ahora el renombrado a la papelera falla y no se toca nada: la instancia sigue
/// íntegra y visible. Se simula el bloqueo abriendo un archivo sin `FILE_SHARE_DELETE` (como la JVM).
#[cfg(windows)]
#[test]
fn failed_delete_keeps_instance_visible_and_intact() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let store = InstanceStore::new(tmp.path());
    let inst = store.create("Mundo", "1.21.1", Loader::Vanilla, None, "1.21.1", 2048).unwrap();
    let world = tmp.path().join("instances").join(&inst.id).join("minecraft").join("saves").join("Mi mundo");
    std::fs::create_dir_all(&world).unwrap();
    let level = world.join("level.dat");
    std::fs::write(&level, b"datos del mundo").unwrap();
    // Bloqueo: lectura+escritura compartidas, SIN compartir borrado.
    let _locked = std::fs::OpenOptions::new().read(true).share_mode(1 | 2).open(&level).unwrap();

    let del = store.delete(&inst.id);
    let listed = store.list().unwrap().iter().any(|i| i.id == inst.id);
    let json_left = tmp.path().join("instances").join(&inst.id).join("instance.json").exists();
    let world_left = level.exists();
    println!("STB-13 delete() => {:?}; instancia sigue en list(): {listed}; instance.json existe: {json_left}; level.dat existe: {world_left}",
        del.as_ref().map(|_| ()).map_err(|e| e.message.clone()));
    assert!(del.is_err(), "con el archivo bloqueado el borrado debía fallar (precondición del test)");
    // Deseado: si el borrado falla, la instancia sigue siendo gestionable (visible en list()).
    assert!(listed, "el borrado falló pero la instancia ya no aparece en la lista; sus mundos quedan huérfanos en disco");
    assert!(world_left, "el borrado fallido no debe tocar los mundos");
}
