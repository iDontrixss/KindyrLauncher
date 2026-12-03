//! Auditoría de estabilidad (STB): `kindyr-content.json` (manifiesto de contenido de cada instancia).
//! Aserta el comportamiento DESEADO; falla si el bug existe.
//! Ejecutar: cargo test -p kp-content --test audit_stab_manifest -- --nocapture --test-threads=1

use std::sync::Arc;

const ROUNDS: usize = 20;
const MODS: usize = 12;

fn seed(dir: &std::path::Path) {
    std::fs::create_dir_all(dir.join("mods")).unwrap();
    let mods: Vec<_> = (0..MODS)
        .map(|i| {
            std::fs::write(dir.join("mods").join(format!("mod{i}.jar")), b"jar").unwrap();
            serde_json::json!({ "projectId": format!("p{i}"), "title": format!("Mod {i}"), "versionId": "v", "versionNumber": "1",
                "filename": format!("mod{i}.jar"), "sha1": "00", "requiredBy": null })
        })
        .collect();
    std::fs::write(dir.join("kindyr-content.json"), serde_json::to_vec_pretty(&serde_json::json!({ "version": 1, "mods": mods, "requires": {} })).unwrap()).unwrap();
}

/// STB-10: `kp_content::remove` es leer-modificar-escribir sin candado y con `kindyr-content.json.tmp` compartido
/// (el mismo archivo lo reescriben además curseforge.rs, update.rs y ext_content.rs, cada uno con su copia
/// del código). Dos operaciones simultáneas (p. ej. quitar un mod mientras se actualiza otro: los comandos
/// síncronos `k_content_delete`/`mod_remove` no comprueban el slot `running`) pierden cambios: el manifiesto
/// vuelve a listar mods cuyo jar ya se borró.
#[test]
fn concurrent_remove_leaves_ghost_entries_or_errors() {
    let (mut bad_rounds, mut ghosts_total, mut errs_total) = (0usize, 0usize, 0usize);
    for _ in 0..ROUNDS {
        let tmp = tempfile::tempdir().unwrap();
        let game = Arc::new(tmp.path().to_path_buf());
        seed(&game);
        let barrier = Arc::new(std::sync::Barrier::new(6));
        let handles: Vec<_> = (0..6)
            .map(|t| {
                let (game, barrier) = (game.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    kp_content::remove(&game, &format!("p{t}")).is_err()
                })
            })
            .collect();
        let errs = handles.into_iter().map(|h| h.join().unwrap()).filter(|e| *e).count();
        let listed = kp_content::list_installed(&game).map(|v| v.len());
        // Estado coherente: cada mod listado debe tener su jar; cada jar borrado no debe estar listado.
        let ghosts = kp_content::list_installed(&game)
            .map(|v| v.iter().filter(|m| !game.join("mods").join(&m.filename).exists()).count())
            .unwrap_or(usize::MAX / 2);
        errs_total += errs;
        ghosts_total += ghosts.min(1000);
        if errs > 0 || ghosts > 0 || listed.is_err() { bad_rounds += 1; }
    }
    println!("STB-10 rondas con anomalía: {bad_rounds}/{ROUNDS}; errores: {errs_total}; entradas fantasma (listadas sin jar): {ghosts_total}");
    assert_eq!(bad_rounds, 0, "{bad_rounds}/{ROUNDS} rondas con errores o entradas fantasma");
}

/// STB-11: un `kindyr-content.json` corrupto (vacío/truncado) rompe TODAS las operaciones de mods de la instancia
/// con "El manifiesto de contenido es inválido" y no hay cuarentena/recuperación (a diferencia de `settings.json`).
#[test]
fn corrupt_manifest_blocks_all_mod_operations() {
    let tmp = tempfile::tempdir().unwrap();
    seed(tmp.path());
    let raw = std::fs::read(tmp.path().join("kindyr-content.json")).unwrap();
    std::fs::write(tmp.path().join("kindyr-content.json"), &raw[..raw.len() / 2]).unwrap();
    let list = kp_content::list_installed(tmp.path());
    let rm = kp_content::remove(tmp.path(), "p0");
    println!("STB-11 list_installed => {:?}; remove => {:?}", list.as_ref().map(|v| v.len()).map_err(|e| e.message.clone()), rm.as_ref().map(|v| v.len()).map_err(|e| e.message.clone()));
    // Deseado: error claro pero con vía de recuperación (reconstruir desde la carpeta mods/ o apartar el archivo).
    assert!(list.is_ok(), "manifiesto truncado: la lista de mods queda inutilizable sin recuperación");
}
