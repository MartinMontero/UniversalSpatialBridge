//! The HTTPS API the phone talks to (see shared-proto/PROTOCOL.md).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::pairing::{PairingCodes, random_b64};
use crate::sink::{DropResult, DropSink, decode_png};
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
}

pub(crate) fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/v1/info", get(info))
        .route("/v1/pair", post(pair))
        .route("/v1/drop", post(drop_image))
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
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

async fn drop_image(State(s): State<Arc<Shared>>, headers: HeaderMap, body: Bytes) -> Response {
    let started = Instant::now();
    let (device_name, auto_paste) = {
        let store = s.store.lock().expect("store lock");
        let Some(device) = bearer(&headers).and_then(|t| store.authenticate(t)) else {
            return error(StatusCode::UNAUTHORIZED, "unknown device; pair again");
        };
        (device.name.clone(), store.settings().auto_paste)
    };
    let phone_ms = headers
        .get("x-usb-capture-ms")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());

    let sink = s.sink.clone();
    let outcome = tokio::task::spawn_blocking(move || -> Result<(DropResult, u32, u32), Error> {
        let rgba = decode_png(&body)?;
        let (w, h) = (rgba.width, rgba.height);
        Ok((sink.deliver(rgba, auto_paste)?, w, h))
    })
    .await;

    let (result, width, height) = match outcome {
        Ok(Ok(v)) => v,
        Ok(Err(Error::NotPng)) => return error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "body is not a PNG"),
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
    });
    Json(DropResponse {
        result,
        desktop_ms,
        width,
        height,
    })
    .into_response()
}
