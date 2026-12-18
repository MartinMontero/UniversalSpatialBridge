//! Tauri shell around `bridge-core`: a tray icon and one small window that shows the
//! pairing QR code, the paired phones and recent drops. The bridge keeps running in
//! the tray when the window is closed.

mod netcheck;
mod overlay;

use std::sync::Arc;

use bridge_core::{Bridge, BridgeConfig, SystemSink};
use serde::Serialize;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

struct AppState {
    bridge: Arc<Bridge>,
    auto_paste_item: CheckMenuItem<tauri::Wry>,
}

#[derive(Serialize)]
struct Status {
    name: String,
    port: u16,
    fingerprint: String,
    auto_paste: bool,
    devices: Vec<DeviceView>,
    platform_note: &'static str,
}

#[derive(Serialize)]
struct DeviceView {
    name: String,
    paired_at_unix: u64,
}

#[derive(Serialize)]
struct Qr {
    svg: String,
    hosts: Vec<String>,
    port: u16,
    expires_in_secs: u64,
}

const PLATFORM_NOTE: &str = if cfg!(target_os = "macos") {
    "macOS: allow this app under System Settings > Privacy & Security > Accessibility so it can press Cmd+V for you. Without it, cutouts still land on the clipboard."
} else if cfg!(target_os = "windows") {
    "Windows: when Windows asks whether to let this app through the firewall, choose Allow. If that was missed, a button appears above to fix it."
} else {
    "Linux: auto-paste works on X11. On Wayland, cutouts land on the clipboard and you press Ctrl+V."
};

#[tauri::command]
fn status(state: State<'_, AppState>) -> Status {
    let b = &state.bridge;
    Status {
        name: b.name().to_string(),
        port: b.port(),
        fingerprint: b.fingerprint().to_string(),
        auto_paste: b.auto_paste(),
        devices: b
            .devices()
            .into_iter()
            .map(|d| DeviceView {
                name: d.name,
                paired_at_unix: d.paired_at_unix,
            })
            .collect(),
        platform_note: PLATFORM_NOTE,
    }
}

#[tauri::command]
fn new_pairing_qr(state: State<'_, AppState>) -> Qr {
    let payload = state.bridge.new_pairing_payload();
    Qr {
        svg: bridge_core::pairing::qr_svg(&payload),
        hosts: payload.hosts,
        port: payload.port,
        expires_in_secs: bridge_core::pairing::CODE_TTL.as_secs(),
    }
}

#[tauri::command]
fn set_auto_paste(state: State<'_, AppState>, on: bool) -> Result<(), String> {
    state.bridge.set_auto_paste(on).map_err(|e| e.to_string())?;
    let _ = state.auto_paste_item.set_checked(on);
    Ok(())
}

#[tauri::command]
fn forget_devices(state: State<'_, AppState>) -> Result<(), String> {
    state.bridge.forget_all_devices().map_err(|e| e.to_string())
}

/// What might stop a phone reaching this computer (Windows only; `None` elsewhere).
#[tauri::command]
async fn network_check() -> Option<netcheck::NetworkCheck> {
    tauri::async_runtime::spawn_blocking(netcheck::check)
        .await
        .ok()
        .flatten()
}

/// Lets the app through Windows Firewall on the current network, after Windows'
/// administrator prompt.
#[tauri::command]
async fn allow_firewall() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(netcheck::allow_through_firewall)
        .await
        .map_err(|e| e.to_string())?
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            status,
            new_pairing_qr,
            set_auto_paste,
            forget_devices,
            network_check,
            allow_firewall
        ])
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let name = gethostname::gethostname()
                .to_string_lossy()
                .trim_end_matches(".local")
                .to_string();
            let mut config = BridgeConfig::new(config_dir, name);
            config.overlay = Some(Arc::new(overlay::MarkerOverlay::new(app.handle().clone())));
            config.capture = Some(Arc::new(bridge_core::capture::SystemCapture));
            // Bridge::start spawns its server on the current Tokio runtime.
            let bridge = Arc::new(tauri::async_runtime::block_on(async {
                Bridge::start(config, Arc::new(SystemSink::new()))
            })?);

            // Forward bridge events to the window.
            let mut events = bridge.subscribe();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                while let Ok(ev) = events.recv().await {
                    let _ = handle.emit("bridge-event", &ev);
                }
            });

            let show = MenuItem::with_id(app, "show", "Pair a phone…", true, None::<&str>)?;
            let auto_paste_item = CheckMenuItem::with_id(
                app,
                "auto_paste",
                "Paste automatically",
                true,
                bridge.auto_paste(),
                None::<&str>,
            )?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&show, &auto_paste_item, &PredefinedMenuItem::separator(app)?, &quit],
            )?;

            let mut tray = TrayIconBuilder::with_id("main")
                .tooltip("UniversalSpatialBridge")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_window(app),
                    "auto_paste" => {
                        let state = app.state::<AppState>();
                        let on = !state.bridge.auto_paste();
                        let _ = state.bridge.set_auto_paste(on);
                        let _ = state.auto_paste_item.set_checked(on);
                        let _ = app.emit("settings-changed", ());
                    }
                    "quit" => {
                        app.state::<AppState>().bridge.shutdown();
                        app.exit(0);
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            app.manage(AppState {
                bridge,
                auto_paste_item,
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the bridge running in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
