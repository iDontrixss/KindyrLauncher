// Kindyr Launcher - Copyright (C) 2026 iDontrixss
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
// SPDX-License-Identifier: GPL-3.0-or-later

// Splash de arranque (port de createSplashWindow y dismissSplashWhenMainIsUsable de Kindyr Electron).
// La ventana "splash" y la principal "main" nacen en tauri.conf.json; la principal empieza oculta
// (`visible: false`). El splash se cierra y la principal se muestra cuando la principal termina de cargar
// (+750 ms, como did-finish-load de Electron), con un mínimo de SPLASH_MIN en pantalla. Si la principal
// no carga en LOAD_FALLBACK, se muestra igualmente.
// Todo es lógica de Rust: la página del splash no necesita IPC ni permisos.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use tauri::webview::{PageLoadEvent, PageLoadPayload};
use tauri::{AppHandle, Manager, Wry};

/// SPLASH_MIN_MS de Electron (window-helpers.js).
const SPLASH_MIN: Duration = Duration::from_millis(1600);
/// Espera tras la carga de la principal antes de cerrar el splash (did-finish-load + 750 ms en Electron).
const AFTER_LOAD: Duration = Duration::from_millis(750);
/// Tope de espera por la principal (12 s en Electron).
const LOAD_FALLBACK: Duration = Duration::from_secs(12);

static STARTED: OnceLock<Instant> = OnceLock::new();
static DISMISSED: AtomicBool = AtomicBool::new(false);

/// Arranca el temporizador de respaldo. Llamar desde setup, después de crear el estado de la aplicación.
pub(crate) fn start(app: &AppHandle) {
    STARTED.get_or_init(Instant::now);
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(LOAD_FALLBACK).await;
        dismiss(&handle, Duration::ZERO);
    });
}

/// Manejador global de carga de páginas (Builder::on_page_load).
pub(crate) fn on_page_load(webview: &tauri::Webview<Wry>, payload: &PageLoadPayload<'_>) {
    if payload.event() != PageLoadEvent::Finished {
        return;
    }
    // Sin estado de aplicación (el candado de la raíz de datos falló) no se muestra ninguna ventana.
    if webview.try_state::<crate::AppState>().is_none() {
        return;
    }
    match webview.label() {
        "splash" => {
            // El splash no tiene IPC: la versión se pone desde aquí, como hacía Electron con ?v=.
            let script = format!("var el = document.getElementById('splash-version'); if (el) el.textContent = 'v{}';", env!("CARGO_PKG_VERSION"));
            let _ = webview.eval(&script);
        }
        "main" => dismiss(webview.app_handle(), AFTER_LOAD),
        _ => {}
    }
}

/// Cierra el splash y muestra la principal. Solo la primera llamada cuenta.
fn dismiss(app: &AppHandle<Wry>, extra: Duration) {
    if DISMISSED.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(extra).await;
        let elapsed = STARTED.get().map(|s| s.elapsed()).unwrap_or(SPLASH_MIN);
        tokio::time::sleep(SPLASH_MIN.saturating_sub(elapsed)).await;
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.show();
            let _ = main.set_focus();
        }
        if let Some(splash) = app.get_webview_window("splash") {
            let _ = splash.close();
        }
    });
}
