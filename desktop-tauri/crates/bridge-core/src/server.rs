//! The HTTPS API the phone talks to (see shared-proto/PROTOCOL.md).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch};

use crate::locate::screen::{self as screen_match, ScreenCapture, ScreenSet};
use crate::locate::{self, Location, Marker, Monitor};
use crate::pairing::{PairingCodes, random_b64};
use crate::sink::{ClickAt, DropResult, DropSink, decode_png};
use crate::store::Store;
use crate::{Error, Event};

pub const MAX_BODY: usize = 32 * 1024 * 1024;

pub(crate) struct Shared {
    pub name: String,
    pub app_version: String,
    pub store: Mutex<Store>,
    pub codes: Mutex<PairingCodes>,
    pub sink: Arc<dyn DropSink>,
    pub events: broadcast::Sender<Event>,
    pub overlay: Option<Arc<dyn Overlay>>,
    /// Markers currently on screen, with the monitors they were laid out for.
    pub aim: Mutex<Option<(Vec<Marker>, Vec<Monitor>)>>,
    /// Takes screenshots for image matching; `None` means markers only.
    pub capture: Option<Arc<dyn ScreenCapture>>,
    /// Screenshot features being prepared or ready since /v1/aim/start.
    pub screens: Mutex<Option<watch::Receiver<Option<Arc<ScreenSet>>>>>,
}

/// Screenshot features older than this are taken again at drop time.
const SCREENS_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(20);

/// Shows and hides the marker overlay. Implemented by the desktop app's window layer.
pub trait Overlay: Send + Sync + 'static {
    /// Monitors in global physical pixels.
    fn monitors(&self) -> Vec<Monitor>;
    /// Shows the markers; returns once they are on screen.
    fn show(&self, markers: &[Marker], monitors: &[Monitor]);
    fn hide(&self);
}

pub(crate) fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/v1/info", get(info))
        .route("/v1/pair", post(pair))
        .route("/v1/drop", post(drop_image))
        .route("/v1/aim/start", post(aim_start))
        .route("/v1/aim/cancel", post(aim_cancel))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(shared)
}

#[derive(Serialize)]
struct InfoResponse<'a> {
    v: u32,
    name: &'a str,
    app_version: &'a str,
}

async fn info(State(s): State<Arc<Shared>>) -> Response {
    Json(InfoResponse {
        v: 1,
        name: &s.name,
        app_version: &s.app_version,
    })
    .into_response()
}

#[derive(Deserialize)]
struct PairRequest {
    code: String,
    device_name: String,
}

#[derive(Serialize)]
struct PairResponse {
    device_id: String,
    token: String,
}

fn error(status: StatusCode, msg: &str) -> Response {
    (status, Json(serde_json::json!({ "error": msg }))).into_response()
}

async fn pair(State(s): State<Arc<Shared>>, body: Bytes) -> Response {
    let Ok(req) = serde_json::from_slice::<PairRequest>(&body) else {
        return error(StatusCode::BAD_REQUEST, "malformed pairing request");
    };
    if !s.codes.lock().expect("codes lock").redeem(&req.code) {
        return error(StatusCode::UNAUTHORIZED, "pairing code is wrong or expired");
    }
    let name: String = req.device_name.chars().take(64).collect();
    let device_id = format!("d_{}", random_b64(9));
    let token = random_b64(32);
    if let Err(e) = s
        .store
        .lock()
        .expect("store lock")
        .add_device(device_id.clone(), name.clone(), &token)
    {
        tracing::error!("saving paired device failed: {e}");
        return error(StatusCode::INTERNAL_SERVER_ERROR, "could not save pairing");
    }
    let _ = s.events.send(Event::Paired { device_name: name });
    Json(PairResponse { device_id, token }).into_response()
}

#[derive(Serialize)]
struct DropResponse {
    result: DropResult,
    desktop_ms: u64,
    width: u32,
    height: u32,
    /// Where it was pasted, if the phone sent a camera frame and it could be located.
    #[serde(skip_serializing_if = "Option::is_none")]
    located: Option<Location>,
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

fn authenticate(s: &Shared, headers: &HeaderMap) -> Option<(String, bool)> {
    let store = s.store.lock().expect("store lock");
    let device = bearer(headers).and_then(|t| store.authenticate(t))?;
    Some((device.name.clone(), store.settings().auto_paste))
}

#[derive(Serialize)]
struct AimResponse {
    /// Markers are on screen now.
    markers: bool,
    /// The desktop will try to find the phone's view in a screenshot first.
    matching: bool,
}

fn matching_available(s: &Shared) -> bool {
    s.overlay.is_some() && s.capture.is_some() && screen_match::net().is_some()
}

/// Screenshots every monitor and extracts features in the background; the drop waits
/// for the result.
fn start_screen_prep(s: &Arc<Shared>) {
    let (Some(overlay), Some(capture)) = (s.overlay.clone(), s.capture.clone()) else {
        return;
    };
    let (tx, rx) = watch::channel(None);
    *s.screens.lock().expect("screens lock") = Some(rx);
    tokio::task::spawn_blocking(move || {
        let monitors = overlay.monitors();
        let set = screen_match::prepare(capture.as_ref(), &monitors);
        let _ = tx.send(set.map(Arc::new));
    });
}

/// The screen features from /v1/aim/start if fresh, otherwise new ones.
async fn screen_set(s: &Arc<Shared>) -> Option<Arc<ScreenSet>> {
    if !matching_available(s) {
        return None;
    }
    let rx = s.screens.lock().expect("screens lock").clone();
    let ready = match rx {
        Some(mut rx) => {
            let waited = tokio::time::timeout(std::time::Duration::from_secs(5), rx.wait_for(|v| v.is_some())).await;
            match waited {
                Ok(Ok(v)) => v.clone(),
                _ => None,
            }
        }
        None => None,
    };
    if let Some(set) = ready.filter(|set| set.taken.elapsed() < SCREENS_MAX_AGE) {
        return Some(set);
    }
    let (overlay, capture) = (s.overlay.clone()?, s.capture.clone()?);
    tokio::task::spawn_blocking(move || screen_match::prepare(capture.as_ref(), &overlay.monitors()).map(Arc::new))
        .await
        .ok()
        .flatten()
}

/// Shows the markers on every monitor and remembers them; false if there is no overlay.
fn show_markers(s: &Arc<Shared>) -> bool {
    let Some(overlay) = s.overlay.clone() else {
        return false;
    };
    let monitors = overlay.monitors();
    if monitors.is_empty() {
        return false;
    }
    let markers = locate::markers::layout(&monitors);
    overlay.show(&markers, &monitors);
    *s.aim.lock().expect("aim lock") = Some((markers, monitors));
    // Take the markers down if the phone never sends the drop.
    let shared = s.clone();
    tokio::runtime::Handle::current().spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
        hide_markers(&shared);
    });
    true
}

/// The phone has a cutout and is about to point at the screen. With image matching,
/// take screenshots now (no flash); without it, show the markers.
async fn aim_start(State(s): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if authenticate(&s, &headers).is_none() {
        return error(StatusCode::UNAUTHORIZED, "unknown device; pair again");
    }
    if matching_available(&s) {
        hide_markers(&s);
        start_screen_prep(&s);
        return Json(AimResponse {
            markers: false,
            matching: true,
        })
        .into_response();
    }
    if s.overlay.is_none() {
        return Json(AimResponse {
            markers: false,
            matching: false,
        })
        .into_response();
    }
    let shared = s.clone();
    let rt = tokio::runtime::Handle::current();
    let shown = tokio::task::spawn_blocking(move || {
        let _guard = rt.enter();
        show_markers(&shared)
    })
    .await
    .unwrap_or(false);
    Json(AimResponse {
        markers: shown,
        matching: false,
    })
    .into_response()
}

async fn aim_cancel(State(s): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if authenticate(&s, &headers).is_none() {
        return error(StatusCode::UNAUTHORIZED, "unknown device; pair again");
    }
    hide_markers(&s);
    s.screens.lock().expect("screens lock").take();
    Json(serde_json::json!({})).into_response()
}

fn hide_markers(s: &Shared) {
    if s.aim.lock().expect("aim lock").take().is_some()
        && let Some(o) = &s.overlay
    {
        o.hide();
    }
}

/// What the phone sent: the cutout, and optionally the camera frame of the screen
/// with the reticle position in it.
struct DropInput {
    png: Bytes,
    frame: Option<Bytes>,
    point: Option<(f64, f64)>,
}

async fn read_drop(req: Request) -> Result<DropInput, Response> {
    let is_multipart = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("multipart/form-data"));
    if !is_multipart {
        let body = axum::body::to_bytes(req.into_body(), MAX_BODY)
            .await
            .map_err(|_| error(StatusCode::PAYLOAD_TOO_LARGE, "body too large"))?;
        return Ok(DropInput {
            png: body,
            frame: None,
            point: None,
        });
    }
    let mut mp = Multipart::from_request(req, &())
        .await
        .map_err(|_| error(StatusCode::BAD_REQUEST, "malformed multipart body"))?;
    let (mut png, mut frame, mut point) = (None, None, None);
    loop {
        let field = match mp.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => return Err(error(e.status(), "malformed multipart body")),
        };
        let name = field.name().unwrap_or_default().to_string();
        let data = field
            .bytes()
            .await
            .map_err(|e| error(e.status(), "malformed multipart body"))?;
        match name.as_str() {
            "cutout" => png = Some(data),
            "frame" => frame = Some(data),
            "point" => {
                let text = std::str::from_utf8(&data).unwrap_or("");
                let mut it = text.split(',').map(|v| v.trim().parse::<f64>());
                if let (Some(Ok(x)), Some(Ok(y))) = (it.next(), it.next()) {
                    point = Some((x, y));
                }
            }
            _ => {}
        }
    }
    let png = png.ok_or_else(|| error(StatusCode::BAD_REQUEST, "missing cutout part"))?;
    Ok(DropInput { png, frame, point })
}

/// Finds where the frame's reticle points on screen: with the markers if they are on
/// show, otherwise by matching against the screenshots.
fn locate_frame(
    frame: &[u8],
    point: Option<(f64, f64)>,
    aim: Option<&(Vec<Marker>, Vec<Monitor>)>,
    screens: Option<&ScreenSet>,
) -> Option<Location> {
    let img = image::load_from_memory(frame).ok()?.to_luma8();
    let point = point.unwrap_or((img.width() as f64 / 2.0, img.height() as f64 / 2.0));
    match (aim, screens) {
        (Some((markers, monitors)), _) => locate::with_markers(&img, point, markers, monitors),
        (None, Some(set)) => screen_match::with_screens(&img, point, set),
        (None, None) => None,
    }
}

/// What a drop request led to.
enum Outcome {
    Delivered(DropResult, u32, u32, Option<Location>),
    /// Matching found nothing; markers are now on screen and the phone should send a
    /// fresh frame.
    NeedMarkers(u32, u32),
}

async fn drop_image(State(s): State<Arc<Shared>>, req: Request) -> Response {
    let started = Instant::now();
    let headers = req.headers().clone();
    let Some((device_name, auto_paste)) = authenticate(&s, &headers) else {
        return error(StatusCode::UNAUTHORIZED, "unknown device; pair again");
    };
    let phone_ms = headers
        .get("x-usb-capture-ms")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let input = match read_drop(req).await {
        Ok(i) => i,
        Err(resp) => return resp,
    };

    let aim = s.aim.lock().expect("aim lock").clone();
    let screens = if input.frame.is_some() && aim.is_none() {
        screen_set(&s).await
    } else {
        None
    };
    let sink = s.sink.clone();
    let shared = s.clone();
    let rt = tokio::runtime::Handle::current();
    let outcome = tokio::task::spawn_blocking(move || -> Result<Outcome, Error> {
        let _guard = rt.enter();
        let rgba = decode_png(&input.png)?;
        let (w, h) = (rgba.width, rgba.height);
        let located = input
            .frame
            .as_deref()
            .and_then(|f| locate_frame(f, input.point, aim.as_ref(), screens.as_deref()));
        if located.is_none() && input.frame.is_some() && aim.is_none() && show_markers(&shared) {
            return Ok(Outcome::NeedMarkers(w, h));
        }
        // Markers must be gone before the click, or the click lands on them.
        hide_markers(&shared);
        shared.screens.lock().expect("screens lock").take();
        let at = located.map(|l| ClickAt {
            x: l.x,
            y: l.y,
            scale: l.scale,
        });
        Ok(Outcome::Delivered(sink.deliver(rgba, auto_paste, at)?, w, h, located))
    })
    .await;

    let (result, width, height, located) = match outcome {
        Ok(Ok(Outcome::Delivered(r, w, h, l))) => (r, w, h, l),
        Ok(Ok(Outcome::NeedMarkers(width, height))) => {
            return Json(serde_json::json!({
                "result": "need_markers",
                "desktop_ms": started.elapsed().as_millis() as u64,
                "width": width,
                "height": height,
            }))
            .into_response();
        }
        Ok(Err(Error::NotPng)) => return error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "cutout is not a PNG"),
        Ok(Err(e)) => {
            tracing::error!("drop failed: {e}");
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "could not place image on the clipboard",
            );
        }
        Err(e) => {
            tracing::error!("drop task panicked: {e}");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
        }
    };
    let desktop_ms = started.elapsed().as_millis() as u64;
    let _ = s.events.send(Event::Dropped {
        device_name,
        result,
        width,
        height,
        desktop_ms,
        phone_ms,
        located,
    });
    Json(DropResponse {
        result,
        desktop_ms,
        width,
        height,
        located,
    })
    .into_response()
}
