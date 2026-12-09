use arrow::array::{Array, AsArray, Int64Array, MapArray, StringArray};
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_proto::tonic::trace::v1::status::StatusCode;
use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Span, Status};

use crate::{decode_spans, spans_schema, ExportTraceServiceRequest};

fn kv(key: &str, value: &str) -> KeyValue {
    KeyValue {
        key: key.into(),
        value: Some(AnyValue {
            value: Some(Value::StringValue(value.into())),
        }),
        key_strindex: 0,
    }
}

fn span(id: u8, parent: u8, start: u64, end: u64, error: bool) -> Span {
    Span {
        trace_id: vec![0xab; 16],
        span_id: vec![id; 8],
        parent_span_id: if parent == 0 { vec![] } else { vec![parent; 8] },
        name: format!("op{id}"),
        kind: 2,
        start_time_unix_nano: start,
        end_time_unix_nano: end,
        attributes: vec![kv("http.route", "/checkout")],
        status: error.then(|| Status {
            message: "boom".into(),
            code: StatusCode::Error as i32,
        }),
        ..Default::default()
    }
}

fn request(spans: Vec<Span>, resource: Vec<KeyValue>) -> ExportTraceServiceRequest {
    ExportTraceServiceRequest {
        resource_spans: vec![ResourceSpans {
            resource: Some(Resource {
                attributes: resource,
                ..Default::default()
            }),
            scope_spans: vec![ScopeSpans {
                spans,
                ..Default::default()
            }],
            schema_url: String::new(),
        }],
    }
}

fn text(batch: &arrow::array::RecordBatch, name: &str, row: usize) -> String {
    let column = batch.column_by_name(name).unwrap();
    column
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap()
        .value(row)
        .to_string()
}

#[test]
fn spans_keep_ids_timing_status_and_attributes() {
    let decoded = decode_spans(&request(
        vec![
            span(1, 0, 1_000, 5_000, false),
            span(2, 1, 2_000, 3_000, true),
        ],
        vec![kv("service.name", "checkout"), kv("host.name", "m5air")],
    ))
    .unwrap();
    let batch = decoded.batch;
    assert_eq!(batch.schema(), spans_schema());
    assert_eq!(batch.num_rows(), 2);
    assert_eq!(text(&batch, "trace_id", 0), "ab".repeat(16));
    assert_eq!(text(&batch, "span_id", 1), "02".repeat(8));
    assert_eq!(text(&batch, "parent_span_id", 0), "");
    assert_eq!(text(&batch, "parent_span_id", 1), "01".repeat(8));
    assert_eq!(text(&batch, "service", 0), "checkout");
    assert_eq!(text(&batch, "host", 0), "m5air");
    assert_eq!(text(&batch, "kind", 0), "server");
    assert_eq!(text(&batch, "status", 0), "unset");
    assert_eq!(text(&batch, "status", 1), "error");
    assert_eq!(text(&batch, "status_message", 1), "boom");
    let duration = batch
        .column_by_name("duration_ns")
        .unwrap()
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(duration.value(0), 4_000);
    let attrs = batch
        .column_by_name("attrs")
        .unwrap()
        .as_any()
        .downcast_ref::<MapArray>()
        .unwrap();
    let entries = attrs.value(0);
    assert_eq!(entries.column(0).as_string::<i32>().value(0), "http.route");
    assert_eq!(entries.column(1).as_string::<i32>().value(0), "/checkout");
}

#[test]
fn spans_without_ids_or_start_are_skipped() {
    let mut no_trace = span(1, 0, 1_000, 2_000, false);
    no_trace.trace_id = vec![0; 16];
    let no_start = span(2, 0, 0, 2_000, false);
    let decoded = decode_spans(&request(vec![no_trace, no_start], vec![])).unwrap();
    assert_eq!(decoded.batch.num_rows(), 0);
    assert_eq!(decoded.skipped, 2);
}

#[test]
fn missing_service_uses_the_otel_default() {
    let decoded = decode_spans(&request(vec![span(1, 0, 1, 2, false)], vec![])).unwrap();
    assert_eq!(text(&decoded.batch, "service", 0), "unknown_service");
    assert!(decoded
        .batch
        .column_by_name("resource")
        .unwrap()
        .is_valid(0));
}
