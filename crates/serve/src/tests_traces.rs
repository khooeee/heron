//! Traces and logs over OTLP/HTTP and gRPC.

use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::trace_service_client::TraceServiceClient;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue};
use opentelemetry_proto::tonic::logs::v1::{LogRecord, ResourceLogs, ScopeLogs};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Span};
use prost::Message;

use crate::tests::{drop_database, now_ns, offline_store, start, stop, test_store};

fn resource() -> Option<Resource> {
    Some(Resource {
        attributes: vec![KeyValue {
            key: "service.name".into(),
            value: Some(AnyValue {
                value: Some(Value::StringValue("checkout".into())),
            }),
            key_strindex: 0,
        }],
        ..Default::default()
    })
}

fn traces(trace: u8, name: &str) -> ExportTraceServiceRequest {
    let start = now_ns();
    ExportTraceServiceRequest {
        resource_spans: vec![ResourceSpans {
            resource: resource(),
            scope_spans: vec![ScopeSpans {
                spans: vec![Span {
                    trace_id: vec![trace; 16],
                    span_id: vec![1; 8],
                    name: name.into(),
                    start_time_unix_nano: start,
                    end_time_unix_nano: start + 1_000_000,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            schema_url: String::new(),
        }],
    }
}

fn logs(trace: u8, body: &str) -> ExportLogsServiceRequest {
    ExportLogsServiceRequest {
        resource_logs: vec![ResourceLogs {
            resource: resource(),
            scope_logs: vec![ScopeLogs {
                log_records: vec![LogRecord {
                    time_unix_nano: now_ns(),
                    severity_number: 9,
                    body: Some(AnyValue {
                        value: Some(Value::StringValue(body.into())),
                    }),
                    trace_id: vec![trace; 16],
                    span_id: vec![1; 8],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            schema_url: String::new(),
        }],
    }
}

async fn post(http: std::net::SocketAddr, path: &str, body: Vec<u8>) -> reqwest::StatusCode {
    reqwest::Client::new()
        .post(format!("http://{http}{path}"))
        .header("content-type", "application/x-protobuf")
        .body(body)
        .send()
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn clickhouse_outage_asks_trace_and_log_senders_to_retry() {
    let running = start(offline_store(), None).await;
    let unavailable = reqwest::StatusCode::SERVICE_UNAVAILABLE;
    assert_eq!(
        post(running.http, "/v1/traces", traces(1, "a").encode_to_vec()).await,
        unavailable
    );
    assert_eq!(
        post(running.http, "/v1/logs", logs(1, "a").encode_to_vec()).await,
        unavailable
    );
    let bad = post(running.http, "/v1/logs", b"not protobuf".to_vec()).await;
    assert_eq!(bad, reqwest::StatusCode::BAD_REQUEST);
    stop(running).await;
}

#[tokio::test]
async fn http_traces_and_logs_share_a_trace_id() {
    // needs ClickHouse
    let Some((store, clickhouse)) = test_store().await else {
        return;
    };
    let running = start(store.clone(), None).await;
    let ok = reqwest::StatusCode::OK;
    assert_eq!(
        post(
            running.http,
            "/v1/traces",
            traces(0xcd, "GET /cart").encode_to_vec()
        )
        .await,
        ok
    );
    assert_eq!(
        post(
            running.http,
            "/v1/logs",
            logs(0xcd, "cart loaded").encode_to_vec()
        )
        .await,
        ok
    );
    stop(running).await;

    let trace = store.trace(&"cd".repeat(16)).await.unwrap();
    assert_eq!(trace.spans.len(), 1);
    assert_eq!(trace.spans[0].name, "GET /cart");
    assert_eq!(trace.spans[0].service, "checkout");
    assert_eq!(trace.logs.len(), 1);
    assert_eq!(trace.logs[0].body, "cart loaded");
    drop_database(&clickhouse).await;
}

#[tokio::test]
async fn grpc_traces_are_stored() {
    // needs ClickHouse
    let Some((store, clickhouse)) = test_store().await else {
        return;
    };
    let running = start(store.clone(), None).await;
    let channel = tonic::transport::Channel::from_shared(format!("http://{}", running.grpc))
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut client = TraceServiceClient::new(channel);
    client.export(traces(0xef, "grpc span")).await.unwrap();
    drop(client);
    stop(running).await;

    let trace = store.trace(&"ef".repeat(16)).await.unwrap();
    assert_eq!(trace.spans[0].name, "grpc span");
    drop_database(&clickhouse).await;
}
