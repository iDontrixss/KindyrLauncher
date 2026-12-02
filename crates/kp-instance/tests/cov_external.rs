//! Cobertura de `kp_instance::external`: detección, listado de cada launcher y copia a una instancia nueva.
//! Todos los datos son sintéticos y viven en carpetas temporales. No se lee ningún launcher real ni hay red.

use std::fs;
use std::path::{Path, PathBuf};

use kp_instance::external::{
    detect_all, detect_roots, import_copy, label, list_instances, normalize_loader, source_memory_mb,
    ExternalEntry, ExternalListing, ExternalProgress, ImportSelection, ImportSpec, LAUNCHER_IDS,
};
use kp_instance::{InstanceStore, Loader};
use kp_types::{CancelToken, ErrorCode};
use serde_json::json;
use tempfile::TempDir;

fn escribir(p: impl AsRef<Path>, datos: impl AsRef<[u8]>) {
    let p = p.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, datos).unwrap();
}

fn carpeta(p: impl AsRef<Path>) -> PathBuf {
    let p = p.as_ref();
    fs::create_dir_all(p).unwrap();
    p.to_path_buf()
}

/// Ruta como texto para meterla en JSON (serde_json escapa las barras).
fn texto(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn por_id<'a>(l: &'a ExternalListing, id: &str) -> &'a ExternalEntry {
    l.instances
        .iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("falta la entrada {id}; hay {:?}", l.instances.iter().map(|e| &e.id).collect::<Vec<_>>()))
}

/// Enlace a fichero. `false` si el sistema no deja crearlo (en Windows exige privilegio o modo desarrollador).
#[cfg(windows)]
fn enlace_fichero(real: &Path, enlace: &Path) -> bool {
    std::os::windows::fs::symlink_file(real, enlace).is_ok()
}

#[cfg(unix)]
fn enlace_fichero(real: &Path, enlace: &Path) -> bool {
    std::os::unix::fs::symlink(real, enlace).is_ok()
}

/// Enlace a carpeta. En Windows, si no hay privilegio para enlaces simbólicos, prueba una unión
/// (`mklink /J`), que no lo necesita y es el otro tipo de enlace que puede encontrarse en un launcher.
#[cfg(windows)]
fn enlace_dir(real: &Path, enlace: &Path) -> bool {
    if std::os::windows::fs::symlink_dir(real, enlace).is_ok() {
        return true;
    }
    use std::os::windows::process::CommandExt;
    // `raw_arg`: cmd no entiende el escapado de comillas que hace Rust con `arg`.
    std::process::Command::new("cmd")
        .raw_arg(format!("/C mklink /J \"{}\" \"{}\"", enlace.display(), real.display()))
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(unix)]
fn enlace_dir(real: &Path, enlace: &Path) -> bool {
    std::os::unix::fs::symlink(real, enlace).is_ok()
}

// ---------------------------------------------------------------- utilidades puras

#[test]
fn normalize_loader_y_etiquetas_de_launcher() {
    assert_eq!(normalize_loader("Fabric"), Some("fabric"));
    assert_eq!(normalize_loader(" neoforged "), Some("neoforge"));
    assert_eq!(normalize_loader("forge-47.4.16"), Some("forge"));
    assert_eq!(normalize_loader("quilt-loader"), Some("quilt"));
    assert_eq!(normalize_loader("minecraft"), Some("vanilla"));
    assert_eq!(normalize_loader("optifine"), None, "un loader desconocido no se elige a ciegas");
    assert_eq!(normalize_loader("  "), None);

    assert_eq!(label("prism"), Some("Prism Launcher"));
    assert_eq!(label("desconocido"), None);
    let ids: Vec<&str> = detect_all().iter().map(|i| i.launcher_id).collect();
    assert_eq!(ids, LAUNCHER_IDS.to_vec(), "el orden de launchers es el del original");
    assert!(detect_roots("desconocido").is_empty());
}

#[test]
fn import_selection_solo_true_activa_y_ausentes_conservan_el_defecto() {
    let sel = ImportSelection::from_json(Some(&json!({"mods": false, "config": "si", "options.txt": false})));
    assert!(!sel.mods);
    assert!(!sel.config, "cualquier valor que no sea true cuenta como desactivado");
    assert!(sel.saves, "ausente: conserva el valor por defecto");
    assert!(!sel.options_txt);
    assert!(sel.servers_dat);
    assert_eq!(ImportSelection::from_json(None), ImportSelection::default());
}

#[test]
fn source_memory_mb_solo_prism_con_override_y_dentro_de_rango() {
    let tmp = TempDir::new().unwrap();
    let inst = carpeta(tmp.path().join("inst"));
    escribir(inst.join("instance.cfg"), "OverrideMemory=true\nMaxMemAlloc=6144\n");
    let mc = carpeta(inst.join("minecraft"));
    assert_eq!(source_memory_mb("prism", &mc), Some(6144), "desde la subcarpeta minecraft");
    assert_eq!(source_memory_mb("prism", &inst), Some(6144), "desde la carpeta de la instancia");
    assert_eq!(source_memory_mb("official", &mc), None, "solo Prism guarda memoria");

    let apagada = carpeta(tmp.path().join("apagada"));
    escribir(apagada.join("instance.cfg"), "OverrideMemory=false\nMaxMemAlloc=6144\n");
    assert_eq!(source_memory_mb("prism", &apagada), None);

    let baja = carpeta(tmp.path().join("baja"));
    escribir(baja.join("instance.cfg"), "OverrideMemory=true\nMaxMemAlloc=100\n");
    assert_eq!(source_memory_mb("prism", &baja), None, "por debajo de 512 MB se descarta");

    let alta = carpeta(tmp.path().join("alta"));
    escribir(alta.join("instance.cfg"), "OverrideMemory=true\nMaxMemAlloc=999999\n");
    assert_eq!(source_memory_mb("prism", &alta), None, "por encima de 32768 MB se descarta");
}

// ---------------------------------------------------------------- Prism / MultiMC

#[test]
fn prism_lista_instancias_con_metadatos_y_omite_carpetas_ocultas() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("PrismLauncher"));
    escribir(root.join("instances/mi-fabric/instance.cfg"), "name=Mi Fabric\nMaxMemAlloc=6144\n");
    escribir(
        root.join("instances/mi-fabric/mmc-pack.json"),
        json!({"components": [
            {"uid": "net.minecraft", "version": "1.20.1"},
            {"uid": "net.fabricmc.fabric-loader", "version": "0.15.0"}
        ]})
        .to_string(),
    );
    escribir(root.join("instances/mi-fabric/minecraft/mods/a.jar"), b"jar");
    // Creación a medias: carpeta oculta, no se lista.
    escribir(root.join("instances/.tmp/instance.cfg"), "name=Oculta\n");

    let l = list_instances("prism", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    assert_eq!(l.instances.len(), 1, "la carpeta oculta no cuenta");
    let e = por_id(&l, "mi-fabric");
    assert_eq!(e.name, "Mi Fabric");
    assert_eq!(e.minecraft_version.as_deref(), Some("1.20.1"));
    assert_eq!(e.loader.as_deref(), Some("fabric"));
    assert_eq!(e.loader_version.as_deref(), Some("0.15.0"));
    assert!(e.supported, "{:?}", e.reason);
    assert!(e.reason.is_none());
    assert!(!e.shared);
    assert!(Path::new(&e.game_dir).ends_with("minecraft"));
    assert_eq!(e.size_bytes, Some(3), "solo cuenta lo que hay en minecraft/");
    assert_eq!(e.meta["gameDirFallback"], json!(false));
}

#[test]
fn prism_marca_no_compatibles_los_casos_sin_datos_fiables() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("PrismLauncher"));
    carpeta(root.join("instances/vacia"));
    escribir(
        root.join("instances/sin-loader/mmc-pack.json"),
        json!({"components": [{"uid": "net.minecraft", "version": "1.20.1"}]}).to_string(),
    );
    // Forge sin versión: el loader se conoce pero no se puede lanzar.
    escribir(
        root.join("instances/forge-sin-version/mmc-pack.json"),
        json!({"components": [
            {"uid": "net.minecraft", "version": "1.20.1"},
            {"uid": "net.minecraftforge"}
        ]})
        .to_string(),
    );
    let l = list_instances("prism", &root);
    assert!(l.error.is_none());

    let vacia = por_id(&l, "vacia");
    assert!(!vacia.supported);
    assert!(vacia.reason.as_deref().unwrap_or("").contains("Sin metadatos"));

    let sin_loader = por_id(&l, "sin-loader");
    assert!(!sin_loader.supported);
    assert_eq!(sin_loader.minecraft_version.as_deref(), Some("1.20.1"), "se conserva lo que sí se conoce");
    assert!(sin_loader.reason.as_deref().unwrap_or("").contains("Loader indeterminado"));

    let forge = por_id(&l, "forge-sin-version");
    assert_eq!(forge.loader.as_deref(), Some("forge"));
    assert!(!forge.supported);
    assert!(forge.reason.as_deref().unwrap_or("").contains("sin versión"));
}

#[test]
fn prism_respeta_instancedir_y_cae_a_la_instancia_sin_carpeta_minecraft() {
    let tmp = TempDir::new().unwrap();
    // InstanceDir absoluto fuera de la raíz.
    let externo = carpeta(tmp.path().join("otro-disco/inst"));
    escribir(externo.join("x/instance.cfg"), "name=Externa\n");
    let root = carpeta(tmp.path().join("PrismLauncher"));
    escribir(root.join("prismlauncher.cfg"), format!("InstanceDir={}\n", externo.display()));
    let l = list_instances("prism", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    let x = por_id(&l, "x");
    assert_eq!(x.name, "Externa");
    assert!(!x.supported, "sin mmc-pack no hay versión de Minecraft");
    assert_eq!(x.meta["gameDirFallback"], json!(true), "sin minecraft/ ni .minecraft/ la carpeta de juego es la propia instancia");
    assert_eq!(Path::new(&x.game_dir), externo.join("x"));

    // InstanceDir relativo: se resuelve contra la raíz de Prism.
    let root2 = carpeta(tmp.path().join("Prism2"));
    escribir(root2.join("prismlauncher.cfg"), "InstanceDir=relativa\n");
    escribir(root2.join("relativa/y/instance.cfg"), "name=Relativa\n");
    let l2 = list_instances("prism", &root2);
    assert_eq!(por_id(&l2, "y").name, "Relativa");
}

// ---------------------------------------------------------------- launcher oficial

#[test]
fn official_interpreta_lastversionid_y_marca_los_perfiles_compartidos() {
    let tmp = TempDir::new().unwrap();
    let mc = carpeta(tmp.path().join(".minecraft"));
    let fab = carpeta(mc.join("inst-fabric"));
    let forge = carpeta(mc.join("inst-forge"));
    escribir(mc.join("versions/1.21/1.21.json"), "{}");
    escribir(
        mc.join("launcher_profiles.json"),
        json!({"profiles": {
            "fab-id": {"name": "Fabric 1.20.1", "gameDir": texto(&fab), "lastVersionId": "fabric-loader-0.15.0-1.20.1"},
            "forge-id": {"name": "Forge", "gameDir": texto(&forge), "lastVersionId": "1.20.1-forge-47.2.0"},
            "vanilla-id": {"name": "Vanilla 1.21", "lastVersionId": "1.21"},
            "sin-nombre": {"lastVersionId": "latest-release"},
            "roto-id": {"name": "Roto", "gameDir": texto(&mc.join("no-existe")), "lastVersionId": "1.20.1"}
        }})
        .to_string(),
    );
    let l = list_instances("official", &mc);
    assert!(l.error.is_none(), "{:?}", l.error);

    let f = por_id(&l, "fab-id");
    assert_eq!(f.name, "Fabric 1.20.1");
    assert_eq!(f.minecraft_version.as_deref(), Some("1.20.1"));
    assert_eq!(f.loader.as_deref(), Some("fabric"));
    assert_eq!(f.loader_version.as_deref(), Some("0.15.0"));
    assert!(f.supported);
    assert!(!f.shared, "gameDir propio: no es la carpeta compartida");

    let fg = por_id(&l, "forge-id");
    assert_eq!(fg.loader.as_deref(), Some("forge"));
    assert_eq!(fg.loader_version.as_deref(), Some("47.2.0"));
    assert!(fg.supported);

    let v = por_id(&l, "vanilla-id");
    assert_eq!(v.minecraft_version.as_deref(), Some("1.21"));
    assert_eq!(v.loader.as_deref(), Some("vanilla"));
    assert!(v.supported);
    assert!(v.shared, "sin gameDir apunta a .minecraft, carpeta compartida");
    assert!(v.reason.as_deref().unwrap_or("").contains("Comparte"));

    let sin = por_id(&l, "sin-nombre");
    assert_eq!(sin.name, "Perfil sin-nomb", "sin nombre se usa 'Perfil' y 8 caracteres del id");
    assert!(!sin.supported);
    assert_eq!(sin.minecraft_version, None);
    assert!(sin.reason.as_deref().unwrap_or("").contains("lastVersionId"));

    let roto = por_id(&l, "roto-id");
    assert!(!roto.supported);
    assert!(roto.reason.as_deref().unwrap_or("").contains("Carpeta del perfil no encontrada"));
}

// ---------------------------------------------------------------- SKLauncher

#[test]
fn sklauncher_lee_instances_json_y_resuelve_la_carpeta_de_juego() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join(".sklauncher"));
    let externa = carpeta(tmp.path().join("carpeta-externa"));
    carpeta(root.join("instances/sk-latest"));
    carpeta(root.join("instances/sk-default"));
    escribir(
        root.join("instances.json"),
        json!({"instances": [
            {"id": "sk-fab", "name": "SK Fabric", "minecraftVersion": "1.20.1", "gameType": "fabric",
             "versionId": "1.20.1-fabric-0.15.0", "directory": texto(&externa)},
            {"id": "sk-default", "name": "SK Por defecto", "minecraftVersion": "1.20.1", "gameType": "vanilla",
             "versionId": "1.20.1", "directory": ""},
            {"id": "sk-latest", "name": "SK Latest", "minecraftVersion": "latest-release",
             "versionId": "1.21", "directory": ""},
            {"id": "sk-falta", "name": "Falta", "minecraftVersion": "1.20.1", "gameType": "fabric",
             "versionId": "1.20.1-fabric-0.15.0", "directory": ""}
        ]})
        .to_string(),
    );
    let l = list_instances("sklauncher", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    assert_eq!(l.instances.len(), 4);

    let fab = por_id(&l, "sk-fab");
    assert_eq!(fab.name, "SK Fabric");
    assert_eq!(fab.game_dir, texto(&externa), "un directory existente manda sobre instances/<id>");
    assert_eq!(fab.loader.as_deref(), Some("fabric"));
    assert_eq!(fab.loader_version.as_deref(), Some("0.15.0"));
    assert!(fab.supported, "{:?}", fab.reason);

    let def = por_id(&l, "sk-default");
    assert_eq!(def.loader.as_deref(), Some("vanilla"));
    assert!(def.supported);
    assert!(Path::new(&def.game_dir).ends_with(Path::new("instances").join("sk-default")));

    let latest = por_id(&l, "sk-latest");
    assert!(!latest.supported, "latest-release no es una versión concreta");
    assert_eq!(latest.minecraft_version, None);
    assert!(latest.reason.as_deref().unwrap_or("").contains("latest-release"));

    let falta = por_id(&l, "sk-falta");
    assert!(!falta.supported);
    assert!(falta.reason.as_deref().unwrap_or("").contains("no encontrada"));
}

// ---------------------------------------------------------------- CurseForge

#[test]
fn curseforge_lee_minecraftinstance_json_y_tolera_metadatos_rotos() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("Instances"));
    escribir(
        root.join("Pack CF/minecraftinstance.json"),
        json!({"name": "Pack CF", "gameVersion": "1.20.1",
               "baseModLoader": {"name": "forge-47.4.16", "minecraftVersion": "1.20.1", "forgeVersion": "47.4.16"}})
        .to_string(),
    );
    escribir(root.join("Pack CF/mods/a.jar"), b"abcd");
    escribir(
        root.join("vanilla-cf/minecraftinstance.json"),
        json!({"name": "Vanilla CF", "gameVersion": "1.21", "isVanilla": true}).to_string(),
    );
    carpeta(root.join("sin-json"));
    escribir(root.join("json-roto/minecraftinstance.json"), "{no es json");
    escribir(root.join("notas.txt"), "un fichero suelto no es instancia");

    let l = list_instances("curseforge", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    assert_eq!(l.instances.len(), 4, "las subcarpetas cuentan; el fichero suelto no");

    let pack = por_id(&l, "Pack CF");
    assert_eq!(pack.name, "Pack CF");
    assert_eq!(pack.minecraft_version.as_deref(), Some("1.20.1"));
    assert_eq!(pack.loader.as_deref(), Some("forge"), "el loader se extrae de baseModLoader.name");
    assert_eq!(pack.loader_version.as_deref(), Some("47.4.16"));
    assert!(pack.supported, "{:?}", pack.reason);
    // En CurseForge la carpeta de juego es la propia instancia: cuenta también minecraftinstance.json.
    let json_bytes = json!({"name": "Pack CF", "gameVersion": "1.20.1",
        "baseModLoader": {"name": "forge-47.4.16", "minecraftVersion": "1.20.1", "forgeVersion": "47.4.16"}})
    .to_string()
    .len() as u64;
    assert_eq!(pack.size_bytes, Some(json_bytes + 4));

    let vanilla = por_id(&l, "vanilla-cf");
    assert_eq!(vanilla.loader.as_deref(), Some("vanilla"));
    assert!(vanilla.supported);

    let sin = por_id(&l, "sin-json");
    assert!(!sin.supported);
    assert!(sin.reason.as_deref().unwrap_or("").contains("Sin minecraftinstance.json"));

    let roto = por_id(&l, "json-roto");
    assert_eq!(roto.name, "json-roto", "sin JSON legible se usa el nombre de la carpeta");
    assert!(!roto.supported);
    assert!(roto.reason.as_deref().unwrap_or("").contains("Versión de Minecraft indeterminada"));
}

// ---------------------------------------------------------------- Modrinth App

fn sqlite_app_db(path: &Path, sql: &str) {
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute_batch(sql).unwrap();
}

#[test]
fn modrinth_lee_app_db_y_resuelve_los_perfiles() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("ModrinthApp"));
    carpeta(root.join("profiles/mi-perfil/mods"));
    sqlite_app_db(
        &root.join("app.db"),
        "CREATE TABLE instances (id TEXT, name TEXT, path TEXT);
         CREATE TABLE instance_content_sets (instance_id TEXT, game_version TEXT, loader TEXT, loader_version TEXT);
         INSERT INTO instances VALUES ('ab12', 'Modrinth Pack', 'mi-perfil');
         INSERT INTO instances VALUES ('cd34', '', 'no-existe');
         INSERT INTO instance_content_sets VALUES ('ab12', '1.20.1', 'fabric', '0.15.0');",
    );
    let l = list_instances("modrinth", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    assert_eq!(l.instances.len(), 2);

    let ok = por_id(&l, "ab12");
    assert_eq!(ok.name, "Modrinth Pack");
    assert_eq!(ok.minecraft_version.as_deref(), Some("1.20.1"));
    assert_eq!(ok.loader.as_deref(), Some("fabric"));
    assert_eq!(ok.loader_version.as_deref(), Some("0.15.0"));
    assert!(ok.supported, "{:?}", ok.reason);
    assert_eq!(Path::new(&ok.game_dir), root.join("profiles").join("mi-perfil"));

    let falta = por_id(&l, "cd34");
    assert_eq!(falta.name, "no-existe", "sin nombre se usa la carpeta de perfil");
    assert!(!falta.supported);
    assert!(falta.reason.as_deref().unwrap_or("").contains("no encontrada"));
}

#[test]
fn modrinth_usa_custom_dir_y_sin_db_lista_solo_carpetas() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("ModrinthApp"));
    let otro = carpeta(tmp.path().join("perfiles-en-otro-sitio"));
    carpeta(otro.join("profiles/custom-1"));
    sqlite_app_db(
        &root.join("app.db"),
        "CREATE TABLE instances (id TEXT, name TEXT, path TEXT);
         CREATE TABLE instance_content_sets (instance_id TEXT, game_version TEXT, loader TEXT, loader_version TEXT);
         CREATE TABLE settings (custom_dir TEXT);",
    );
    {
        let c = rusqlite::Connection::open(root.join("app.db")).unwrap();
        c.execute("INSERT INTO instances VALUES ('c1', 'Custom', 'custom-1')", []).unwrap();
        c.execute("INSERT INTO settings VALUES (?1)", [texto(&otro)]).unwrap();
    }
    let l = list_instances("modrinth", &root);
    assert!(l.error.is_none(), "{:?}", l.error);
    let e = por_id(&l, "c1");
    assert_eq!(Path::new(&e.game_dir), otro.join("profiles").join("custom-1"), "los perfiles viven en custom_dir");
    assert!(!e.supported, "sin instance_content_sets no hay versión");
    assert!(e.reason.as_deref().unwrap_or("").contains("game_version"));

    // Sin app.db: solo carpetas, todas no compatibles.
    let sola = carpeta(tmp.path().join("ModrinthSola"));
    carpeta(sola.join("profiles/x"));
    let l2 = list_instances("modrinth", &sola);
    assert!(l2.error.is_none());
    assert_eq!(l2.instances.len(), 1);
    assert!(!l2.instances[0].supported);
    assert!(l2.instances[0].reason.as_deref().unwrap_or("").contains("Sin app.db"));

    // Ni profiles/ ni app.db: error de listado.
    let vacia = carpeta(tmp.path().join("ModrinthVacia"));
    assert!(list_instances("modrinth", &vacia).error.is_some());
}

#[test]
fn modrinth_con_app_db_corrupta_cae_a_carpetas_con_motivo() {
    let tmp = TempDir::new().unwrap();
    let root = carpeta(tmp.path().join("ModrinthRota"));
    carpeta(root.join("profiles/p1"));
    escribir(root.join("app.db"), b"esto no es una base SQLite");
    let l = list_instances("modrinth", &root);
    assert!(l.error.is_none(), "la lista no falla: cae a carpetas");
    assert_eq!(l.instances.len(), 1);
    let e = &l.instances[0];
    assert_eq!(e.id, "p1");
    assert!(!e.supported);
    assert!(e.reason.as_deref().unwrap_or("").contains("No se pudo leer app.db"));
}

// ---------------------------------------------------------------- errores de listado

#[test]
fn list_instances_informa_de_raices_inexistentes_y_launchers_desconocidos() {
    let tmp = TempDir::new().unwrap();
    let l = list_instances("prism", &tmp.path().join("no-existe"));
    assert!(l.instances.is_empty());
    assert!(l.error.as_deref().unwrap_or("").contains("no encontrada"));

    let vacia = carpeta(tmp.path().join("PrismVacio"));
    let l = list_instances("prism", &vacia);
    assert!(l.error.as_deref().unwrap_or("").contains("Carpeta de instancias no encontrada"));

    let l = list_instances("desconocido", tmp.path());
    assert!(l.instances.is_empty());
    assert_eq!(l.error.as_deref(), Some("Launcher no válido."));
}

// ---------------------------------------------------------------- copia

fn spec(nombre: &str) -> ImportSpec {
    ImportSpec {
        name: nombre.into(),
        mc_version: "1.20.1".into(),
        loader: Loader::Fabric,
        loader_version: Some("0.15.0".into()),
        version_id: "fabric-loader-0.15.0-1.20.1".into(),
        source: Some("external:prism".into()),
        memory_mb: 4096,
    }
}

/// Carpeta de juego sintética. Devuelve (carpeta, bytes que deben copiarse, enlace a fichero creado,
/// enlace a carpeta creado). Contiene datos importables, una caché que se excluye, un registro que no se
/// selecciona y dos enlaces que apuntan fuera. Nada de eso debe copiarse.
fn juego_sintetico(tmp: &Path) -> (PathBuf, u64, bool, bool) {
    let juego = tmp.join("origen").join("minecraft");
    let archivos: [(&str, &[u8]); 6] = [
        ("mods/a.jar", b"AAAA"),
        ("mods/b.jar", b"BB"),
        ("config/mod.toml", b"x=1"),
        ("saves/Mundo/level.dat", b"nivel"),
        ("options.txt", b"fov:70"),
        ("servers.dat", b"srv"),
    ];
    let mut esperado = 0u64;
    for (rel, datos) in archivos {
        escribir(juego.join(rel), datos);
        esperado += datos.len() as u64;
    }
    // K-32: una carpeta "cache" dentro de mods/ no es la caché de la raíz y se copia.
    escribir(juego.join("mods/cache/no.bin"), b"cache");
    esperado += 5;
    escribir(juego.join("logs/latest.log"), b"log");

    let fuera = tmp.join("fuera");
    escribir(fuera.join("secreto.txt"), b"no debe copiarse");
    carpeta(fuera.join("dir-secreto"));
    escribir(fuera.join("dir-secreto/clave.txt"), b"no debe copiarse");
    let fichero_ok = enlace_fichero(&fuera.join("secreto.txt"), &juego.join("mods/enlace.jar"));
    let dir_ok = enlace_dir(&fuera.join("dir-secreto"), &juego.join("saves/enlace"));
    (juego, esperado, fichero_ok, dir_ok)
}

#[test]
fn import_copy_copia_lo_seleccionado_y_no_sigue_enlaces() {
    let tmp = TempDir::new().unwrap();
    let (juego, esperado, fichero_ok, dir_ok) = juego_sintetico(tmp.path());
    if !fichero_ok {
        eprintln!("AVISO: no se pudo crear el enlace a fichero (sin privilegio); esa parte no se ha probado");
    }
    if !dir_ok {
        eprintln!("AVISO: no se pudo crear el enlace a carpeta; esa parte no se ha probado");
    }
    let store = InstanceStore::new(tmp.path().join("store"));
    let r = import_copy(&store, &spec("Importada"), &juego, &ImportSelection::default(), &|_| {}, &CancelToken::new())
        .expect("la importación debe funcionar");

    assert_eq!(r.instance.name, "Importada");
    assert_eq!(r.instance.source.as_deref(), Some("external:prism"));
    assert_eq!(r.instance.loader, Loader::Fabric);
    assert_eq!(r.instance.memory_mb, 4096);
    assert_eq!(r.copied_bytes, esperado, "solo cuentan los ficheros copiados");

    let out = store.game_dir(&r.instance.id).unwrap();
    assert_eq!(fs::read(out.join("mods/a.jar")).unwrap(), b"AAAA");
    assert_eq!(fs::read(out.join("config/mod.toml")).unwrap(), b"x=1");
    assert_eq!(fs::read(out.join("saves/Mundo/level.dat")).unwrap(), b"nivel");
    assert_eq!(fs::read(out.join("options.txt")).unwrap(), b"fov:70");
    assert_eq!(fs::read(out.join("servers.dat")).unwrap(), b"srv");
    assert_eq!(fs::read(out.join("mods/cache/no.bin")).unwrap(), b"cache", "solo se excluyen las cachés de la raíz");
    assert!(!out.join("logs").exists(), "logs no está seleccionado");
    if fichero_ok {
        assert!(!out.join("mods/enlace.jar").exists(), "un enlace a fichero no se sigue");
    }
    if dir_ok {
        assert!(!out.join("saves/enlace").exists(), "un enlace a carpeta no se sigue");
        assert!(!out.join("saves/enlace/clave.txt").exists(), "no se cuela nada del destino del enlace");
    }
}

#[test]
fn import_copy_respeta_la_seleccion_y_rechaza_origenes_inutiles() {
    let tmp = TempDir::new().unwrap();
    let (juego, _, _, _) = juego_sintetico(tmp.path());
    let store = InstanceStore::new(tmp.path().join("store"));

    let sel =ImportSelection { mods: false, saves: false, ..ImportSelection::default() };
    let r = import_copy(&store, &spec("Sin mods"), &juego, &sel, &|_| {}, &CancelToken::new()).unwrap();
    let out = store.game_dir(&r.instance.id).unwrap();
    assert!(!out.join("mods").exists(), "mods desactivado");
    assert!(!out.join("saves").exists(), "saves desactivado");
    assert!(out.join("config/mod.toml").is_file());
    assert!(out.join("options.txt").is_file());

    // Origen sin nada importable: error y nada creado en el store.
    let vacio = tmp.path().join("vacio").join("minecraft");
    carpeta(vacio.join("logs"));
    let err = import_copy(&store, &spec("Vacia"), &vacio, &ImportSelection::default(), &|_| {}, &CancelToken::new())
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid);

    // Ruta relativa: rechazada.
    let err = import_copy(
        &store,
        &spec("Relativa"),
        Path::new("relativa/minecraft"),
        &ImportSelection::default(),
        &|_| {},
        &CancelToken::new(),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InstanceInvalid);

    assert_eq!(store.list().unwrap().len(), 1, "solo la importación válida creó instancia");
}

#[test]
fn import_copy_cancelado_a_mitad_no_deja_instancia_a_medias() {
    let tmp = TempDir::new().unwrap();
    let (juego, _, _, _) = juego_sintetico(tmp.path());
    let store = InstanceStore::new(tmp.path().join("store"));

    let cancel = CancelToken::new();
    let para_progreso = cancel.clone();
    // Cancela tras el primer fichero copiado: la siguiente comprobación debe abortar la copia.
    let progreso = move |p: ExternalProgress| {
        if p.stage == "copying" && p.done_bytes > 0 {
            para_progreso.cancel();
        }
    };
    let err = import_copy(&store, &spec("Cancelada"), &juego, &ImportSelection::default(), &progreso, &cancel)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert!(store.list().unwrap().is_empty(), "la carpeta reservada se borra al cancelar");
}

#[test]
fn import_copy_no_sobrescribe_y_numera_los_nombres_repetidos() {
    let tmp = TempDir::new().unwrap();
    let (juego, _, _, _) = juego_sintetico(tmp.path());
    let store = InstanceStore::new(tmp.path().join("store"));
    let a =import_copy(&store, &spec("Repetida"), &juego, &ImportSelection::default(), &|_| {}, &CancelToken::new())
        .unwrap();
    let b = import_copy(&store, &spec("Repetida"), &juego, &ImportSelection::default(), &|_| {}, &CancelToken::new())
        .unwrap();
    assert_eq!(a.instance.name, "Repetida");
    assert_eq!(b.instance.name, "Repetida (2)");
    assert_ne!(a.instance.id, b.instance.id);
    assert_eq!(fs::read(store.game_dir(&a.instance.id).unwrap().join("mods/a.jar")).unwrap(), b"AAAA");
    assert_eq!(fs::read(store.game_dir(&b.instance.id).unwrap().join("mods/a.jar")).unwrap(), b"AAAA");
}
