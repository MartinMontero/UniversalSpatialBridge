//! The pointing markers: one small borderless, always-on-top window per marker, in
//! the corners of every monitor. They take no focus, so the app the user is pasting
//! into stays in front.
//!
//! The windows are built once per monitor layout and then only shown and hidden, so
//! showing them is quick after the first time. The first show waits for every marker
//! page to finish loading.

use std::sync::Mutex;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bridge_core::Overlay;
use bridge_core::locate::{Marker, Monitor};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder};

/// White margin around the symbol, as a fraction of the symbol side (matches marker.html).
const PAD: f64 = 0.1;

struct Built {
    layout: Vec<Monitor>,
    labels: Vec<String>,
}

pub struct MarkerOverlay {
    app: AppHandle,
    built: Mutex<Option<Built>>,
}

impl MarkerOverlay {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            built: Mutex::new(None),
        }
    }

    fn destroy(&self, built: Built) {
        for label in built.labels {
            if let Some(w) = self.app.get_webview_window(&label) {
                let _ = w.destroy();
            }
        }
    }

    fn build(&self, markers: &[Marker], monitors: &[Monitor]) -> Built {
        let (loaded_tx, loaded_rx) = mpsc::channel::<()>();
        let mut labels = Vec::new();
        for (i, mk) in markers.iter().enumerate() {
            let label = format!("marker-{i}");
            let m = monitors[mk.monitor];
            // Window geometry in this monitor's logical units.
            let side = mk.size * (1.0 + 2.0 * PAD) / m.scale;
            let x = m.x as f64 / m.scale + (mk.x - mk.size * PAD) / m.scale;
            let y = m.y as f64 / m.scale + (mk.y - mk.size * PAD) / m.scale;
            let script = format!(
                "window.__USB_MARKER_SVG__ = {};",
                serde_json::to_string(&mk.svg).unwrap_or_else(|_| "\"\"".into())
            );
            let tx = loaded_tx.clone();
            let built = WebviewWindowBuilder::new(&self.app, &label, WebviewUrl::App("marker.html".into()))
                .title("UniversalSpatialBridge marker")
                .initialization_script(&script)
                .inner_size(side, side)
                .min_inner_size(side, side)
                .position(x, y)
                .decorations(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .shadow(false)
                .focused(false)
                .focusable(false)
                .visible(false)
                .on_page_load(move |_, payload| {
                    if matches!(payload.event(), PageLoadEvent::Finished) {
                        let _ = tx.send(());
                    }
                })
                .build();
            match built {
                Ok(w) => {
                    // Some window managers ignore the builder geometry; set it again.
                    let _ = w.set_size(LogicalSize::new(side, side));
                    let _ = w.set_position(LogicalPosition::new(x, y));
                    labels.push(label);
                }
                Err(e) => tracing::warn!("could not create marker window: {e}"),
            }
        }
        drop(loaded_tx);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut loaded = 0;
        while loaded < labels.len() {
            let left = deadline.saturating_duration_since(Instant::now());
            if loaded_rx.recv_timeout(left).is_err() {
                tracing::warn!(loaded, total = labels.len(), "marker pages did not all load in time");
                break;
            }
            loaded += 1;
        }
        Built {
            layout: monitors.to_vec(),
            labels,
        }
    }
}

impl Overlay for MarkerOverlay {
    fn monitors(&self) -> Vec<Monitor> {
        self.app
            .available_monitors()
            .unwrap_or_default()
            .into_iter()
            .map(|m| Monitor {
                x: m.position().x,
                y: m.position().y,
                width: m.size().width,
                height: m.size().height,
                scale: m.scale_factor(),
            })
            .collect()
    }

    fn show(&self, markers: &[Marker], monitors: &[Monitor]) {
        let mut guard = self.built.lock().expect("overlay lock");
        if guard.as_ref().is_none_or(|b| b.layout != monitors) {
            if let Some(old) = guard.take() {
                self.destroy(old);
            }
            *guard = Some(self.build(markers, monitors));
        }
        if let Some(b) = guard.as_ref() {
            for label in &b.labels {
                if let Some(w) = self.app.get_webview_window(label) {
                    let _ = w.show();
                }
            }
        }
        drop(guard);
        // Let the compositor put them on screen before the phone takes its frame.
        std::thread::sleep(Duration::from_millis(150));
    }

    fn hide(&self) {
        if let Some(b) = self.built.lock().expect("overlay lock").as_ref() {
            for label in &b.labels {
                if let Some(w) = self.app.get_webview_window(label) {
                    let _ = w.hide();
                }
            }
        }
    }
}
