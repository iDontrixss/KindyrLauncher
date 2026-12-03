//! Banco de medidas de instalación de contenido (red real). Uso:
//!   mm_bench --root RAIZ [--cf-json curseforge-embedded.json] --mode seq|par --cases mr:fabric:sodium-extra,cf:forge:238222
//! Cada caso se instala en una instancia nueva y vacía copiada de `est-<base>` de la raíz. Imprime el tiempo de cada
//! caso en segundos y, con `KP_HTTP_TRACE=1`, una línea por petición de metadatos en stderr.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use kp_core::kp_types::{CancelToken, Event, EventSink};
use kp_core::Core;

struct Sink(Instant, String);
impl EventSink for Sink {
    fn emit(&self, e: Event) {
        let t = self.0.elapsed().as_millis();
        match e {
            Event::StageStarted { stage } => eprintln!("[{}] t={t}ms > {stage}", self.1),
            Event::StageFinished { stage } => eprintln!("[{}] t={t}ms < {stage}", self.1),
            Event::Log { message, .. } => eprintln!("[{}] t={t}ms log {message}", self.1),
            _ => {}
        }
    }
}

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1)).cloned()
}

fn copy_dir(src: &std::path::Path, dst: &std::path::Path) {
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src).unwrap().flatten() {
        let (from, to) = (e.path(), dst.join(e.file_name()));
        if from.is_dir() {
            copy_dir(&from, &to);
        } else {
            std::fs::copy(&from, &to).unwrap();
        }
    }
}

fn fresh_instance(root: &std::path::Path, base: &str, id: &str) {
    if let Some(t) = arg("--template") {
        let dst = root.join("instances").join(id);
        let _ = std::fs::remove_dir_all(&dst);
        copy_dir(&root.join("instances").join(t), &dst);
        let p = dst.join("instance.json");
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        v["id"] = id.into();
        std::fs::write(p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
        return;
    }
    let src = root.join("instances").join(format!("est-{base}")).join("instance.json");
    let dst = root.join("instances").join(id);
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(dst.join("minecraft")).unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(src).unwrap()).unwrap();
    v["id"] = id.into();
    v["name"] = id.into();
    std::fs::write(dst.join("instance.json"), serde_json::to_vec_pretty(&v).unwrap()).unwrap();
}

#[tokio::main]
async fn main() {
    let root = PathBuf::from(arg("--root").expect("--root"));
    let core = Arc::new(Core::new(root.clone(), None, 8).expect("core"));
    if let Some(p) = arg("--cf-json") {
        let text = std::fs::read_to_string(p).unwrap();
        let i = text.find("\"k\"").unwrap();
        let rest = &text[i + 3..];
        let rest = rest[rest.find('"').unwrap() + 1..].to_string();
        let k: &'static str = Box::leak(rest[..rest.find('"').unwrap()].to_string().into_boxed_str());
        core.set_embedded_curseforge_key_obfuscated(k);
    }
    let mode = arg("--mode").unwrap_or_else(|| "seq".into());
    let shared = arg("--shared"); // instancia común para todos los casos (modo par)
    let cases: Vec<String> = arg("--cases").expect("--cases").split(',').map(str::to_string).collect();
    let started = Instant::now();
    let mut handles = Vec::new();
    for (n, case) in cases.iter().enumerate() {
        let parts: Vec<&str> = case.split(':').collect();
        let (prov, base, project) = (parts[0].to_string(), parts[1].to_string(), parts[2].to_string());
        let id = match &shared {
            Some(s) => s.clone(),
            None => format!("bench-{n}-{base}"),
        };
        if shared.is_none() || n == 0 {
            fresh_instance(&root, &base, &id);
        }
        let core = core.clone();
        let label = case.clone();
        let run = async move {
            let t = Instant::now();
            let sink = Sink(t, label.clone());
            let cancel = CancelToken::new();
            let res: Result<String, String> = if prov == "mr" {
                core.modrinth_install(&id, &project, None, Some("mod"), None, None, &sink, &cancel)
                    .await
                    .map(|v| format!("{} deps={}", v["file"], v["dependencies"]))
                    .map_err(|e| e.message)
            } else {
                core.cf_install(&id, project.parse().unwrap(), &sink, &cancel)
                    .await
                    .map(|v| format!("installed={}", v.installed.len()))
                    .map_err(|e| e.message)
            };
            (label, t.elapsed().as_secs_f64(), res)
        };
        if mode == "par" {
            handles.push(tokio::spawn(run));
        } else {
            let (l, s, r) = run.await;
            println!("RESULT {l} {s:.2}s {r:?}");
        }
    }
    for h in handles {
        let (l, s, r) = h.await.unwrap();
        println!("RESULT {l} {s:.2}s {r:?}");
    }
    println!("TOTAL {:.2}s", started.elapsed().as_secs_f64());
}
