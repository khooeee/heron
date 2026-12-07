use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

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
use store::{HistoryQuery, Options, Store};
use tokio::sync::{oneshot, watch};

use crate::{run_until, ServeConfig};

fn now_ns() -> u64 {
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
        flush_every: Duration::from_secs(60),
    }
}

struct Running {
    http: SocketAddr,
    grpc: SocketAddr,
    stop: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

async fn start(dir: &std::path::Path, token: Option<&str>) -> Running {
    let store = Store::open(
        dir,
        Options {
            max_buffer_bytes: 8 * 1024 * 1024,
            ..Options::default()
        },
    )
    .unwrap();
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

async fn stop(running: Running) {
    let _ = running.stop.send(true);
    running.task.await.unwrap();
}

#[tokio::test]
async fn http_ingest_is_queryable_and_requires_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let running = start(dir.path(), Some("secret")).await;
    let http = running.http;
    let client = reqwest::Client::new();
    let url = format!("http://{http}/v1/metrics");
    let missing = client
        .post(&url)
        .header("content-type", "application/x-protobuf")
        .body(payload("mac.local", "system.memory.usage", 1000.0))
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), reqwest::StatusCode::UNAUTHORIZED);

    let ok = client
        .post(&url)
        .header("content-type", "application/x-protobuf")
        .header("authorization", "Bearer secret")
        .body(payload("mac.local", "system.memory.usage", 2048.0))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), reqwest::StatusCode::OK);
    drop(ok);
    drop(client);
    stop(running).await;

    let store = Store::open_read(dir.path()).unwrap();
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
}

#[tokio::test]
async fn grpc_ingest_records_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let running = start(dir.path(), None).await;
    let grpc = running.grpc;
    let channel = tonic::transport::Channel::from_shared(format!("http://{grpc}"))
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut client = MetricsServiceClient::new(channel);
    let request = ExportMetricsServiceRequest::decode(
        payload("linux.local", "system.memory.usage", 4096.0).as_slice(),
    )
    .unwrap();
    client.export(request).await.unwrap();
    drop(client);
    stop(running).await;

    let store = Store::open_read(dir.path()).unwrap();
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
}
