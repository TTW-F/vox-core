//! vox-ui — Tauri v2 control shell around `vc-engine`.
//!
//! The shell owns the named pipe, the tray and the WebView lifecycle. It holds
//! no audio code at all (docs/ARCHITECTURE.md §1).

mod engine_launcher;
mod ipc;
mod tray;

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Manager, RunEvent, WindowEvent};

/// Closing the window destroys the WebView but must not end the process; only
/// an explicit quit from the tray does.
#[derive(Default)]
pub struct Lifecycle {
    quitting: AtomicBool,
}

impl Lifecycle {
    pub fn begin_quit(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }
}

pub fn run() {
    // WebView2 hardware acceleration is allowed (W2-00-UNBLOCK-GPU); background
    // zero-VRAM is guaranteed by destroying the WebView on tray hide instead.
    // TEMP(acceptance): VOX_DEBUG_WEBVIEW appends a CDP port for full-window shots.
    if let Ok(extra) = std::env::var("VOX_DEBUG_WEBVIEW") {
        std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", extra);
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Lifecycle::default())
        .manage(ipc::EngineClient::default())
        .invoke_handler(tauri::generate_handler![
            ipc::engine_request,
            engine_launcher::start_engine
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Destroy instead of hide: the WebView2 process must disappear.
                api.prevent_close();
                let _ = window.destroy();
                return;
            }
            // Minimising must release the WebView within one second as well.
            if let WindowEvent::Resized(_) = event {
                if window.is_minimized().unwrap_or(false) {
                    let _ = window.destroy();
                }
            }
        })
        .setup(|app| {
            tray::install(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("vox-ui failed to start");

    app.run(|handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            if !handle.state::<Lifecycle>().is_quitting() {
                api.prevent_exit();
            }
        }
    });
}
