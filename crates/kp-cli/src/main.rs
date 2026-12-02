//! CLI del prototipo: ejerce el núcleo sin interfaz gráfica.
//!
//! kindyr-proto [--root DIR] [--managed-java DIR] [--json] <comando>
//!   java                              Lista los runtimes de Java detectados
//!   versions [--all]                  Lista versiones de Minecraft (por defecto solo releases)
//!   create --name N --mc V [--fabric [LOADER]] [--memory MB]
//!   instances                         Lista instancias
//!   launch --instance ID [--user NOMBRE] [--stop-when TEXTO] [--grace SEG]
//!   delete --instance ID
//!   mod-search --instance ID --query TEXTO [--limit N]   Busca mods compatibles con la instancia
//!   mod-install --instance ID --project SLUG|ID          Instala el mod y sus dependencias obligatorias
//!   mods --instance ID                                   Lista los mods instalados
//!   mod-remove --instance ID --project ID                Quita el mod (y dependencias que ya nadie usa)
//!   pack-import --file RUTA [--name N]                   Importa un .mrpack como instancia nueva
//!   pack-install --project SLUG [--mc VERSION] [--name N] Descarga el .mrpack de Modrinth e importa
//!   legacy-scan --dir RUTA                               Lee el instances.json de la versión Electron (solo lectura)
//!   java-ensure --major N                                Runtime de Java N: detectado o descargado a data/runtime

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use kp_core::kp_types::{CancelToken, Event, EventSink, KpError, KpResult, Unit};
use kp_core::{Core, LoaderChoice};

/// Imprime eventos: como JSONL (`--json`) o como texto con el progreso limitado a una línea por segundo y etapa.
struct StdoutSink {
    json: bool,
    started: Instant,
    last: Mutex<(String, Instant)>,
}

impl EventSink for StdoutSink {
    fn emit(&self, event: Event) {
        let t = self.started.elapsed().as_secs_f64();
        let mut out = std::io::stdout().lock();
        if self.json {
            let mut v = serde_json::to_value(&event).unwrap_or_default();
            if let Some(o) = v.as_object_mut() {
                o.insert("t".into(), serde_json::json!((t * 1000.0).round() / 1000.0));
            }
            let _ = writeln!(out, "{v}");
            return;
        }
        match event {
            Event::StageStarted { stage } => { let _ = writeln!(out, "[{t:7.2}s] > {stage}"); }
            Event::StageFinished { stage } => { let _ = writeln!(out, "[{t:7.2}s] < {stage}"); }
            Event::Progress { stage, done, total, unit } => {
                let mut last = self.last.lock().unwrap();
                if last.0 == stage && last.1.elapsed() < Duration::from_secs(1) && done < total { return; }
                *last = (stage.clone(), Instant::now());
                let suffix = match unit { Unit::Bytes => "bytes", Unit::Files => "archivos", Unit::Steps => "pasos" };
                let _ = writeln!(out, "[{t:7.2}s]   {stage}: {done}/{total} {suffix}");
            }
            Event::Log { level, message } => { let _ = writeln!(out, "[{t:7.2}s] {level}: {message}"); }
            Event::GameOutput { line } => { let _ = writeln!(out, "[{t:7.2}s] | {line}"); }
            Event::GameExited { code } => { let _ = writeln!(out, "[{t:7.2}s] juego terminado, código {code:?}"); }
        }
    }
}

struct Args(Vec<String>);
impl Args {
    fn flag(&self, name: &str) -> bool { self.0.iter().any(|a| a == name) }
    fn value(&self, name: &str) -> Option<String> {
        self.0.iter().position(|a| a == name).and_then(|i| self.0.get(i + 1)).filter(|v| !v.starts_with("--")).cloned()
    }
    fn required(&self, name: &str) -> KpResult<String> {
        self.value(name).ok_or_else(|| KpError::new(kp_core::kp_types::ErrorCode::Unknown, format!("Falta el argumento {name}")))
    }
    fn command(&self) -> Option<&str> {
        const WITH_VALUE: [&str; 2] = ["--root", "--managed-java"];
        let mut i = 0;
        while i < self.0.len() {
            let a = &self.0[i];
            if WITH_VALUE.contains(&a.as_str()) { i += 2; continue; }
            if a.starts_with("--") { i += 1; continue; }
            return Some(a);
        }
        None
    }
}

async fn run(args: &Args, sink: &StdoutSink) -> KpResult<serde_json::Value> {
    let root = PathBuf::from(args.value("--root").unwrap_or_else(|| "data".into()));
    let managed = args.value("--managed-java").map(PathBuf::from);
    let core = Core::new(root, managed, 8)?;
    let cancel = CancelToken::new();
    {
        // Ctrl+C cancela de forma cooperativa; el segundo Ctrl+C termina el proceso.
        let cancel = cancel.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() { cancel.cancel(); }
            if tokio::signal::ctrl_c().await.is_ok() { std::process::exit(130); }
        });
    }
    let started = Instant::now();
    let result = match args.command() {
        Some("java") => {
            let found = core.detect_java();
            serde_json::json!({ "runtimes": found })
        }
        Some("versions") => {
            let all = core.list_versions().await?;
            let listed: Vec<_> = all.into_iter().filter(|v| args.flag("--all") || v.kind == "release").collect();
            serde_json::json!({ "count": listed.len(), "latest": listed.iter().take(5).collect::<Vec<_>>() })
        }
        Some("create") => {
            // Un loader como mucho: --fabric | --quilt | --forge | --neoforge, con versión opcional.
            let loader = if args.flag("--fabric") {
                LoaderChoice::Fabric(args.value("--fabric"))
            } else if args.flag("--quilt") {
                LoaderChoice::Quilt(args.value("--quilt"))
            } else if args.flag("--neoforge") {
                LoaderChoice::NeoForge(args.value("--neoforge"))
            } else if args.flag("--forge") {
                LoaderChoice::Forge(args.value("--forge"))
            } else {
                LoaderChoice::Vanilla
            };
            let memory = args.value("--memory").and_then(|v| v.parse().ok()).unwrap_or(2048);
            let instance = core.create_instance(&args.required("--name")?, &args.required("--mc")?, loader, memory, sink, &cancel).await?;
            serde_json::json!({ "instance": instance })
        }
        Some("instances") => serde_json::json!({ "instances": core.instances.list()? }),
        Some("launch") => {
            let grace = Duration::from_secs(args.value("--grace").and_then(|v| v.parse().ok()).unwrap_or(5));
            let stop_when = args.value("--stop-when");
            let user = args.value("--user").unwrap_or_else(|| "KindyrTest".into());
            let exit = core.launch(&args.required("--instance")?, &user, sink, &cancel, stop_when.as_deref(), grace).await?;
            serde_json::json!({ "exit": exit })
        }
        Some("delete") => {
            core.instances.delete(&args.required("--instance")?)?;
            serde_json::json!({ "deleted": true })
        }
        Some("mod-search") => {
            let limit = args.value("--limit").and_then(|v| v.parse().ok()).unwrap_or(10);
            let page = core.mod_search(&args.required("--query")?, &args.required("--instance")?, limit).await?;
            serde_json::json!({ "total": page.total_hits, "hits": page.hits })
        }
        Some("mod-install") => {
            let out = core.mod_install(&args.required("--instance")?, &args.required("--project")?, sink, &cancel).await?;
            serde_json::json!(out)
        }
        Some("mods") => serde_json::json!({ "mods": core.mods(&args.required("--instance")?)? }),
        Some("mod-remove") => {
            let removed = core.mod_remove(&args.required("--instance")?, &args.required("--project")?)?;
            serde_json::json!({ "removed": removed })
        }
        Some("pack-import") => {
            let file = PathBuf::from(args.required("--file")?);
            let instance = core.import_mrpack(&file, args.value("--name").as_deref(), sink, &cancel).await?;
            serde_json::json!({ "instance": instance })
        }
        Some("pack-install") => {
            let project = args.required("--project")?;
            let file = core.download_modpack(&project, args.value("--mc").as_deref(), None, sink, &cancel).await?;
            let instance = core.import_mrpack(&file, args.value("--name").as_deref(), sink, &cancel).await?;
            serde_json::json!({ "file": file, "instance": instance })
        }
        Some("legacy-scan") => {
            let scan = kp_core::kp_instance::scan_legacy(&PathBuf::from(args.required("--dir")?))?;
            serde_json::json!(scan)
        }
        Some("java-ensure") => {
            let major: u32 = args
                .required("--major")?
                .parse()
                .map_err(|_| KpError::new(kp_core::kp_types::ErrorCode::Unknown, "--major debe ser un número entero"))?;
            // Primero lo que ya hay instalado (sin red); si no, se descarga a la carpeta gestionada.
            let detected = kp_core::kp_java::select(&core.detect_java(), major).ok();
            let downloaded = detected.is_none();
            let runtime = match detected {
                Some(rt) => rt,
                None => {
                    let managed = core.managed_java.clone().unwrap_or_else(|| core.root.join("runtime"));
                    kp_core::kp_java::ensure_runtime(&core.dl, &managed, major, sink, &cancel).await?
                }
            };
            serde_json::json!({ "major": major, "downloaded": downloaded, "runtime": runtime })
        }
        other => return Err(KpError::new(kp_core::kp_types::ErrorCode::Unknown, format!("Comando desconocido: {other:?}. Usa java | versions | create | instances | launch | delete | mod-search | mod-install | mods | mod-remove | pack-import | pack-install | legacy-scan | java-ensure"))),
    };
    let mut result = result;
    if let Some(o) = result.as_object_mut() {
        o.insert("elapsedMs".into(), serde_json::json!(started.elapsed().as_millis() as u64));
    }
    Ok(result)
}

#[tokio::main]
async fn main() {
    let args = Args(std::env::args().skip(1).collect());
    let sink = StdoutSink { json: args.flag("--json"), started: Instant::now(), last: Mutex::new((String::new(), Instant::now())) };
    match run(&args, &sink).await {
        Ok(value) => {
            println!("{}", serde_json::json!({ "ok": true, "result": value }));
        }
        Err(e) => {
            // El error sale siempre en JSON y con código estable; el código de salida distingue cancelación.
            println!("{}", serde_json::json!({ "ok": false, "error": e }));
            std::process::exit(if e.code == kp_core::kp_types::ErrorCode::Cancelled { 130 } else { 1 });
        }
    }
}
