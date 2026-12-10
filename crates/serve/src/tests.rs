use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};

use opentelemetry_proto::tonic::collector::metrics::v1::metrics_service_client::MetricsServiceClient;
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue};
use opentelemetry_proto::tonic::metrics::v1::number_data_point::Value as PointValue;
use opentelemetry_proto::tonic::metrics::v1::{
    Gauge, Metric, NumberDataPoint, ResourceMetrics, ScopeMetrics,
};
use opentelemetry_proto::tonic::resource::v1::Resource;
use prost::Message;
use store::{ClickHouse, HistoryQuery, Store};
use tokio::sync::{oneshot, watch};

use crate::{run_until, ServeConfig};

pub(crate) fn now_ns() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64
}

fn payload(host: &str, metric: &str, value: f64) -> Vec<u8> {
    ExportMetricsServiceRequest {
        resource_metrics: vec![ResourceMetrics {
            resource: Some(Resource {
                attributes: vec![KeyValue {
                    key: "host.name".into(),
                    value: Some(AnyValue {
                        value: Some(Value::StringValue(host.into())),
                    }),
                    key_strindex: 0,
                }],
                dropped_attributes_count: 0,
                entity_refs: vec![],
            }),
            scope_metrics: vec![ScopeMetrics {
                scope: None,
                metrics: vec![Metric {
                    name: metric.into(),
                    description: String::new(),
                    unit: "By".into(),
                    metadata: vec![],
                    data: Some(
                        opentelemetry_proto::tonic::metrics::v1::metric::Data::Gauge(Gauge {
                            data_points: vec![NumberDataPoint {
                                time_unix_nano: now_ns(),
                                value: Some(PointValue::AsDouble(value)),
                                ..Default::default()
                            }],
                        }),
                    ),
                }],
                schema_url: String::new(),
            }],
            schema_url: String::new(),
        }],
    }
    .encode_to_vec()
}

fn config(token: Option<&str>) -> ServeConfig {
    let ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
    ServeConfig {
        http: SocketAddr::new(ip, 0),
        grpc: SocketAddr::new(ip, 0),
        token: token.map(str::to_string),
        tls_cert: None,
        tls_key: None,
    }
}

/// A fresh database on the server in `HERON_TEST_CLICKHOUSE_URL`, or `None` when unset.
pub(crate) async fn test_store() -> Option<(Store, ClickHouse)> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let Ok(url) = std::env::var("HERON_TEST_CLICKHOUSE_URL") else {
        eprintln!("skipped: set HERON_TEST_CLICKHOUSE_URL to run ClickHouse tests");
        return None;
    };
    let config = ClickHouse {
        url,
        user: std::env::var("HERON_TEST_CLICKHOUSE_USER").unwrap_or_else(|_| "default".into()),
        password: std::env::var("HERON_TEST_CLICKHOUSE_PASSWORD").unwrap_or_default(),
        database: format!(
            "heron_serve_test_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ),
    };
    let store = Store::new(config.clone()).unwrap();
    store.migrate().await.unwrap();
    Some((store, config))
}

pub(crate) async fn drop_database(config: &ClickHouse) {
    reqwest::Client::new()
        .post(&config.url)
        .header("X-ClickHouse-User", &config.user)
        .header("X-ClickHouse-Key", &config.password)
        .body(format!("DROP DATABASE IF EXISTS `{}`", config.database))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}

/// A store whose ClickHouse is never listening.
pub(crate) fn offline_store() -> Store {
    Store::new(ClickHouse {
        url: "http://127.0.0.1:1".into(),
        ..ClickHouse::default()
    })
    .unwrap()
}

pub(crate) struct Running {
    pub(crate) http: SocketAddr,
    pub(crate) grpc: SocketAddr,
    stop: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

pub(crate) async fn start(store: Store, token: Option<&str>) -> Running {
    let token = token.map(str::to_string);
    let (bound_tx, bound_rx) = oneshot::channel();
    let (stop_tx, stop_rx) = watch::channel(false);
    let task = tokio::spawn(async move {
        run_until(config(token.as_deref()), store, stop_rx, Some(bound_tx))
            .await
            .unwrap();
    });
    let (http, grpc) = bound_rx.await.unwrap();
    Running {
        http,
        grpc,
        stop: stop_tx,
        task,
    }
}

pub(crate) async fn stop(running: Running) {
    let _ = running.stop.send(true);
    running.task.await.unwrap();
}

async fn post(http: SocketAddr, token: Option<&str>, body: Vec<u8>) -> reqwest::Response {
    let mut request = reqwest::Client::new()
        .post(format!("http://{http}/v1/metrics"))
        .header("content-type", "application/x-protobuf")
        .body(body);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    request.send().await.unwrap()
}

async fn grpc_client(grpc: SocketAddr) -> MetricsServiceClient<tonic::transport::Channel> {
    let channel = tonic::transport::Channel::from_shared(format!("http://{grpc}"))
        .unwrap()
        .connect()
        .await
        .unwrap();
    MetricsServiceClient::new(channel)
}

fn request(host: &str, value: f64) -> ExportMetricsServiceRequest {
    ExportMetricsServiceRequest::decode(payload(host, "system.memory.usage", value).as_slice())
        .unwrap()
}

#[tokio::test]
async fn http_ingest_requires_the_token() {
    let running = start(offline_store(), Some("secret")).await;
    let missing = post(running.http, None, payload("mac.local", "m", 1.0)).await;
    assert_eq!(missing.status(), reqwest::StatusCode::UNAUTHORIZED);
    let wrong = post(running.http, Some("nope"), payload("mac.local", "m", 1.0)).await;
    assert_eq!(wrong.status(), reqwest::StatusCode::UNAUTHORIZED);
    stop(running).await;
}

#[tokio::test]
async fn clickhouse_outage_asks_senders_to_retry() {
    let running = start(offline_store(), None).await;
    let response = post(running.http, None, payload("mac.local", "m", 1.0)).await;
    assert_eq!(response.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);
    assert!(response.headers().contains_key("retry-after"));

    let mut client = grpc_client(running.grpc).await;
    let status = client.export(request("mac.local", 1.0)).await.unwrap_err();
    assert_eq!(status.code(), tonic::Code::Unavailable);
    drop(client);
    stop(running).await;
}

#[tokio::test]
async fn http_ingest_is_queryable() {
    // needs ClickHouse
    let Some((store, clickhouse)) = test_store().await else {
        return;
    };
    let running = start(store.clone(), Some("secret")).await;
    let ok = post(
        running.http,
        Some("secret"),
        payload("mac.local", "system.memory.usage", 2048.0),
    )
    .await;
    assert_eq!(ok.status(), reqwest::StatusCode::OK);
    stop(running).await;

    let rows = store
        .history(HistoryQuery {
            since_ns: 0,
            host: Some("mac.local".into()),
            limit: 10,
        })
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].last, 2048.0);
    drop_database(&clickhouse).await;
}

#[tokio::test]
async fn grpc_ingest_records_the_host() {
    // needs ClickHouse
    let Some((store, clickhouse)) = test_store().await else {
        return;
    };
    let running = start(store.clone(), None).await;
    let mut client = grpc_client(running.grpc).await;
    client.export(request("linux.local", 4096.0)).await.unwrap();
    drop(client);
    stop(running).await;

    let rows = store
        .history(HistoryQuery {
            since_ns: 0,
            host: None,
            limit: 10,
        })
        .await
        .unwrap();
    assert_eq!(rows[0].host, "linux.local");
    assert_eq!(rows[0].last, 4096.0);
    drop_database(&clickhouse).await;
}
