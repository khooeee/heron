use std::net::{Ipv4Addr, SocketAddr};

use axum::extract::{Path, Request, State};
use axum::http::{header, uri::Authority, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{routing::get, Router};
use store::Store;
use tokio::net::TcpListener;

use crate::args::WebArgs;
use crate::trace::trace_id;

mod pages;

pub async fn run(args: WebArgs) -> Result<(), String> {
    let store = Store::new(args.clickhouse.into_config()).map_err(|err| err.to_string())?;
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, args.port)))
        .await
        .map_err(|err| err.to_string())?;
    let addr = listener.local_addr().map_err(|err| err.to_string())?;
    let router = Router::new()
        .route("/", get(alerts))
        .route("/alerts/{id}", get(alert))
        .route("/traces/{id}", get(trace))
        .route("/style.css", get(styles))
        .fallback(not_found)
        .with_state(store)
        .layer(middleware::from_fn(local_only));
    eprintln!("heron web http://{addr}");
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|err| err.to_string())
}

async fn alerts(State(store): State<Store>) -> Response {
    match store.alerts(100).await {
        Ok(alerts) => pages::alerts(&alerts).into_response(),
        Err(err) => database_error(err),
    }
}

async fn alert(State(store): State<Store>, Path(id): Path<String>) -> Response {
    if !valid_alert_id(&id) {
        return not_found().await;
    }
    match store.alert(&id).await {
        Ok(Some((alert, snapshot))) => pages::alert(&alert, &snapshot).into_response(),
        Ok(None) => not_found().await,
        Err(err) => database_error(err),
    }
}

async fn trace(State(store): State<Store>, Path(id): Path<String>) -> Response {
    let Ok(id) = trace_id(&id) else {
        return not_found().await;
    };
    match store.trace_with_limits(&id, 101, 31).await {
        Ok(trace) if trace.spans.is_empty() && trace.logs.is_empty() => (
            StatusCode::NOT_FOUND,
            pages::message(
                "Trace unavailable",
                "Heron could not find spans or logs for this trace. Older telemetry expires.",
            ),
        )
            .into_response(),
        Ok(mut trace) => {
            let truncated = trace.spans.len() > 100 || trace.logs.len() > 30;
            trace.spans.truncate(100);
            if trace.logs.len() > 30 {
                trace.logs.remove(0);
            }
            pages::trace(&id, &trace, truncated).into_response()
        }
        Err(err) => database_error(err),
    }
}

fn valid_alert_id(id: &str) -> bool {
    let Some((service, slot)) = id.split_once('-') else {
        return false;
    };
    !service.is_empty()
        && service.len() <= 512
        && service.len().is_multiple_of(2)
        && service.bytes().all(|ch| ch.is_ascii_hexdigit())
        && !slot.is_empty()
        && slot.len() <= 19
        && slot.bytes().all(|ch| ch.is_ascii_digit())
}

async fn styles() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("web/styles.css"),
    )
}

async fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        pages::message(
            "Page unavailable",
            "Heron could not find this alert or page.",
        ),
    )
        .into_response()
}

fn database_error(err: store::Error) -> Response {
    eprintln!("heron web: {err}");
    (StatusCode::SERVICE_UNAVAILABLE, pages::message("Data unavailable", "Check ClickHouse and run heron serve against the same database to initialize its tables.")).into_response()
}

async fn local_only(request: Request, next: Next) -> Response {
    // A loopback listener also needs to reject hostnames supplied through DNS rebinding.
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<Authority>().ok());
    if !host.is_some_and(|host| matches!(host.host(), "127.0.0.1" | "localhost")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; style-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"));
    response
}
