use std::io::Read;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::post;
use axum::Router;
use flate2::read::GzDecoder;
use otlp::ExportMetricsServiceResponse;
use prost::Message;
use store::Store;

use crate::auth::authorize;
use crate::ingest::{accept, Fail, Signal};

const MAX_BODY: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct App {
    pub store: Store,
    pub token: Option<Arc<str>>,
}

pub fn router(store: Store, token: Option<Arc<str>>) -> Router {
    Router::new()
        .route("/v1/metrics", post(metrics))
        .route("/v1/traces", post(traces))
        .route("/v1/logs", post(logs))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(App { store, token })
}

async fn metrics(State(app): State<App>, headers: HeaderMap, body: Bytes) -> Response {
    ingest(app, Signal::Metrics, headers, body).await
}

async fn traces(State(app): State<App>, headers: HeaderMap, body: Bytes) -> Response {
    ingest(app, Signal::Traces, headers, body).await
}

async fn logs(State(app): State<App>, headers: HeaderMap, body: Bytes) -> Response {
    ingest(app, Signal::Logs, headers, body).await
}

async fn ingest(app: App, signal: Signal, headers: HeaderMap, body: Bytes) -> Response {
    let header = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    if !authorize(app.token.as_deref(), header) {
        return text(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if content_type.contains("json") {
        return text(StatusCode::UNSUPPORTED_MEDIA_TYPE, "protobuf is required");
    }
    let bytes = match decode_body(&headers, &body) {
        Ok(bytes) => bytes,
        Err(status) => return text(status, "could not read body"),
    };
    match accept(&app.store, signal, bytes).await {
        Ok(()) => protobuf_ok(),
        Err(Fail::Unavailable(err)) => {
            eprintln!("heron ingest: clickhouse unavailable: {err}");
            let mut response = text(StatusCode::SERVICE_UNAVAILABLE, "storage is unavailable");
            response.headers_mut().insert(
                header::RETRY_AFTER,
                axum::http::HeaderValue::from_static("5"),
            );
            response
        }
        Err(Fail::Bad(err)) => text(StatusCode::BAD_REQUEST, &err),
        Err(Fail::Internal(err)) => {
            eprintln!("heron ingest: {err}");
            text(StatusCode::INTERNAL_SERVER_ERROR, "could not store metrics")
        }
    }
}

fn decode_body(headers: &HeaderMap, body: &[u8]) -> Result<Vec<u8>, StatusCode> {
    let encoding = headers
        .get(header::CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if encoding.is_empty() || encoding.eq_ignore_ascii_case("identity") {
        return if body.len() > MAX_BODY {
            Err(StatusCode::PAYLOAD_TOO_LARGE)
        } else {
            Ok(body.to_vec())
        };
    }
    if !encoding.eq_ignore_ascii_case("gzip") {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let mut decoded = Vec::new();
    let mut reader = GzDecoder::new(body).take(MAX_BODY as u64 + 1);
    reader
        .read_to_end(&mut decoded)
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    if decoded.len() > MAX_BODY {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    Ok(decoded)
}

/// Every OTLP export response with no partial success encodes to the same empty message.
fn protobuf_ok() -> Response {
    let body = ExportMetricsServiceResponse {
        partial_success: None,
    }
    .encode_to_vec();
    Response::builder()
        .header(header::CONTENT_TYPE, "application/x-protobuf")
        .body(Body::from(body))
        .unwrap_or_else(|_| text(StatusCode::INTERNAL_SERVER_ERROR, "response"))
}

fn text(status: StatusCode, message: &str) -> Response {
    Response::builder()
        .status(status)
        .body(Body::from(message.to_string()))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}
