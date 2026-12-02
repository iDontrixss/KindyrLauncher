//! Prueba real: garantiza un runtime Temurin 17 en `prototype/_local/data/runtime` (descarga ~45 MB).
//! Uso: `cargo run -p kp-java --example ensure --release`

use std::path::Path;
use std::time::Instant;

use kp_download::Downloader;
use kp_java::ensure_runtime;
use kp_types::{CancelToken, Event, EventSink};

/// Muestra solo el inicio y el fin de cada etapa.
struct StageLog;

impl EventSink for StageLog {
    fn emit(&self, event: Event) {
        match event {
            Event::StageStarted { stage } => eprintln!("[{stage}] inicio"),
            Event::StageFinished { stage } => eprintln!("[{stage}] fin"),
            _ => {}
        }
    }
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else { return 0 };
    entries
        .filter_map(|e| e.ok())
        .map(|e| {
            let p = e.path();
            if p.is_dir() { dir_size(&p) } else { e.metadata().map(|m| m.len()).unwrap_or(0) }
        })
        .sum()
}

#[tokio::main]
async fn main() {
    let managed = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../_local/data/runtime"));
    std::fs::create_dir_all(managed).expect("crear la carpeta gestionada");
    let managed = managed.canonicalize().expect("ruta de la carpeta gestionada");

    let dl = Downloader::new(4).expect("cliente HTTP");
    let started = Instant::now();
    let rt = ensure_runtime(&dl, &managed, 17, &StageLog, &CancelToken::new())
        .await
        .unwrap_or_else(|e| {
            eprintln!("ERROR: {e}");
            std::process::exit(1);
        });
    let secs = started.elapsed().as_secs_f64();

    println!("java {} ({})", rt.major, rt.version);
    println!("source: {:?}", rt.source);
    println!("home: {}", rt.home.display());
    println!("executable: {}", rt.executable.display());
    println!("tamaño en disco: {:.1} MB", dir_size(&rt.home) as f64 / 1_048_576.0);
    println!("tiempo: {secs:.2} s");
}
