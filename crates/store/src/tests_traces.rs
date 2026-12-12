//! Spans and logs round-trip through ClickHouse. Needs `HERON_TEST_CLICKHOUSE_URL`.

mod turns;

use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue};
use opentelemetry_proto::tonic::logs::v1::{LogRecord, ResourceLogs, ScopeLogs};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_proto::tonic::trace::v1::status::StatusCode;
use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Span, Status};

use crate::tests::{drop_database, now_ns, test_clickhouse};
use crate::{LogsQuery, Store, Table, TracesQuery};

const MS: u64 = 1_000_000;

fn kv(key: &str, value: &str) -> KeyValue {
    KeyValue {
        key: key.into(),
        value: Some(AnyValue {
            value: Some(Value::StringValue(value.into())),
        }),
        key_strindex: 0,
    }
}

fn resource(service: &str) -> Option<Resource> {
    Some(Resource {
        attributes: vec![kv("service.name", service)],
        ..Default::default()
    })
}

struct SpanSpec {
    trace: u8,
    id: u8,
    parent: u8,
    name: &'static str,
    start: u64,
    duration: u64,
    error: bool,
}

fn span(spec: &SpanSpec) -> Span {
    Span {
        trace_id: vec![spec.trace; 16],
        span_id: vec![spec.id; 8],
        parent_span_id: if spec.parent == 0 {
            vec![]
        } else {
            vec![spec.parent; 8]
        },
        name: spec.name.into(),
        start_time_unix_nano: spec.start,
        end_time_unix_nano: spec.start + spec.duration,
        attributes: vec![kv("http.route", "/checkout")],
        status: spec.error.then(|| Status {
            message: "card declined".into(),
            code: StatusCode::Error as i32,
        }),
        ..Default::default()
    }
}

fn spans(service: &str, specs: &[SpanSpec]) -> arrow::array::RecordBatch {
    let request = ExportTraceServiceRequest {
        resource_spans: vec![ResourceSpans {
            resource: resource(service),
            scope_spans: vec![ScopeSpans {
                spans: specs.iter().map(span).collect(),
                ..Default::default()
            }],
            schema_url: String::new(),
        }],
    };
    otlp::decode_spans(&request).unwrap().batch
}

fn log(
    service: &str,
    ts: u64,
    severity: i32,
    body: &str,
    trace: u8,
    span: u8,
) -> arrow::array::RecordBatch {
    let record = LogRecord {
        time_unix_nano: ts,
        severity_number: severity,
        body: Some(AnyValue {
            value: Some(Value::StringValue(body.into())),
        }),
        trace_id: vec![trace; 16],
        span_id: vec![span; 8],
        ..Default::default()
    };
    let request = ExportLogsServiceRequest {
        resource_logs: vec![ResourceLogs {
            resource: resource(service),
            scope_logs: vec![ScopeLogs {
                log_records: vec![record],
                ..Default::default()
            }],
            schema_url: String::new(),
        }],
    };
    otlp::decode_logs(&request).unwrap().batch
}

#[tokio::test]
async fn traces_and_logs_link_by_trace_id() {
    let Some(config) = test_clickhouse() else {
        return;
    };
    let store = Store::new(config.clone()).unwrap();
    store.migrate().await.unwrap();
    let t = now_ns() as u64;
    let checkout = |id, parent, name, start, duration, error| SpanSpec {
        trace: 0xaa,
        id,
        parent,
        name,
        start,
        duration,
        error,
    };
    store
        .append(
            Table::Spans,
            spans(
                "web",
                &[checkout(1, 0, "GET /checkout", t, 100 * MS, false)],
            ),
        )
        .await
        .unwrap();
    store
        .append(
            Table::Spans,
            spans(
                "payments",
                &[checkout(2, 1, "charge", t + 10 * MS, 50 * MS, true)],
            ),
        )
        .await
        .unwrap();
    let home = SpanSpec {
        trace: 0xbb,
        id: 3,
        parent: 0,
        name: "GET /home",
        start: t + 200 * MS,
        duration: 5 * MS,
        error: false,
    };
    store
        .append(Table::Spans, spans("web", &[home]))
        .await
        .unwrap();
    store
        .append(
            Table::Logs,
            log("payments", t + 20 * MS, 17, "card declined", 0xaa, 2),
        )
        .await
        .unwrap();
    store
        .append(Table::Logs, log("web", t + 1, 9, "server Started", 0, 0))
        .await
        .unwrap();

    let all = TracesQuery {
        limit: 10,
        ..TracesQuery::default()
    };
    let listed = store.traces(all.clone()).await.unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].name, "GET /home");
    let checkout_trace = &listed[1];
    assert_eq!(checkout_trace.trace_id, "aa".repeat(16));
    assert_eq!(
        (
            checkout_trace.service.as_str(),
            checkout_trace.name.as_str()
        ),
        ("web", "GET /checkout")
    );
    assert_eq!((checkout_trace.spans, checkout_trace.errors), (2, 1));
    assert_eq!(checkout_trace.duration_ns, (100 * MS) as i64);

    let errors = store
        .traces(TracesQuery {
            errors_only: true,
            ..all.clone()
        })
        .await
        .unwrap();
    assert_eq!(errors.len(), 1);
    let payments = store
        .traces(TracesQuery {
            service: Some("payments".into()),
            ..all.clone()
        })
        .await
        .unwrap();
    assert_eq!(payments.len(), 1);
    let slow = store
        .traces(TracesQuery {
            min_duration_ns: (50 * MS) as i64,
            ..all
        })
        .await
        .unwrap();
    assert_eq!(slow.len(), 1);

    let trace = store.trace(&"AA".repeat(16)).await.unwrap();
    assert_eq!(trace.spans.len(), 2);
    assert_eq!(trace.spans[0].name, "GET /checkout");
    assert_eq!(trace.spans[1].parent_span_id, "01".repeat(8));
    assert_eq!(trace.spans[1].status, "error");
    assert_eq!(trace.logs.len(), 1);
    assert_eq!(trace.logs[0].span_id, "02".repeat(8));
    let limited = store
        .trace_with_limits(&"aa".repeat(16), 1, 1)
        .await
        .unwrap();
    assert_eq!(limited.spans.len(), 1);
    assert_eq!(limited.logs, trace.logs);

    let base = LogsQuery {
        limit: 10,
        ..LogsQuery::default()
    };
    let all_logs = store.logs(base.clone()).await.unwrap();
    assert_eq!(all_logs.len(), 2);
    assert_eq!(all_logs[0].body, "server Started");
    let errors = store
        .logs(LogsQuery {
            min_severity: 17,
            ..base.clone()
        })
        .await
        .unwrap();
    assert_eq!(errors.len(), 1);
    let grep = store
        .logs(LogsQuery {
            grep: Some("STARTED".into()),
            ..base.clone()
        })
        .await
        .unwrap();
    assert_eq!(grep[0].service, "web");
    let web = store
        .logs(LogsQuery {
            service: Some("payments".into()),
            ..base
        })
        .await
        .unwrap();
    assert_eq!(web[0].severity, "ERROR");

    let route = store
        .sql("SELECT DISTINCT attrs['http.route'], resource['service.name'] FROM spans WHERE name = 'charge' FORMAT TSV")
        .await
        .unwrap();
    assert_eq!(route, "/checkout\tpayments\n");
    drop_database(&config).await;
}
