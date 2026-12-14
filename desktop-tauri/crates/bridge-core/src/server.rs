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
use tokio::sync::broadcast;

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
    /// Markers currently on screen (set by /v1/aim/start), with the monitors they
    /// were laid out for.
    pub aim: Mutex<Option<(Vec<Marker>, Vec<Monitor>)>>,
}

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
    markers: bool,
}

/// The phone has a cutout and is about to point at the screen: show the markers.
async fn aim_start(State(s): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if authenticate(&s, &headers).is_none() {
        return error(StatusCode::UNAUTHORIZED, "unknown device; pair again");
    }
    let Some(overlay) = s.overlay.clone() else {
        return Json(AimResponse { markers: false }).into_response();
    };
    let shared = s.clone();
    let shown = tokio::task::spawn_blocking(move || {
        let monitors = overlay.monitors();
        if monitors.is_empty() {
            return false;
        }
        let markers = locate::markers::layout(&monitors);
        overlay.show(&markers, &monitors);
        *shared.aim.lock().expect("aim lock") = Some((markers, monitors));
        true
    })
    .await
    .unwrap_or(false);
    if shown {
        // Take the markers down if the phone never sends the drop.
        let shared = s.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            hide_markers(&shared);
        });
    }
    Json(AimResponse { markers: shown }).into_response()
}

async fn aim_cancel(State(s): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if authenticate(&s, &headers).is_none() {
        return error(StatusCode::UNAUTHORIZED, "unknown device; pair again");
    }
    hide_markers(&s);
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

/// Finds where the frame's reticle points on screen, using the markers on show.
fn locate_frame(
    frame: &[u8],
    point: Option<(f64, f64)>,
    aim: Option<&(Vec<Marker>, Vec<Monitor>)>,
) -> Option<Location> {
    let img = image::load_from_memory(frame).ok()?.to_luma8();
    let point = point.unwrap_or((img.width() as f64 / 2.0, img.height() as f64 / 2.0));
    let (markers, monitors) = aim?;
    locate::with_markers(&img, point, markers, monitors)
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
    let sink = s.sink.clone();
    let shared = s.clone();
    let outcome = tokio::task::spawn_blocking(move || -> Result<(DropResult, u32, u32, Option<Location>), Error> {
        let rgba = decode_png(&input.png)?;
        let (w, h) = (rgba.width, rgba.height);
        let located = input
            .frame
            .as_deref()
            .and_then(|f| locate_frame(f, input.point, aim.as_ref()));
        // Markers must be gone before the click, or the click lands on them.
        hide_markers(&shared);
        let at = located.map(|l| ClickAt {
            x: l.x,
            y: l.y,
            scale: l.scale,
        });
        Ok((sink.deliver(rgba, auto_paste, at)?, w, h, located))
    })
    .await;

    let (result, width, height, located) = match outcome {
        Ok(Ok(v)) => v,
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
