use arrow::array::{Int64Array, RecordBatch, StringArray, UInt8Array};
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue, KeyValueList};
use opentelemetry_proto::tonic::logs::v1::{LogRecord, ResourceLogs, ScopeLogs};
use opentelemetry_proto::tonic::resource::v1::Resource;

use crate::{decode_logs, logs_schema, ExportLogsServiceRequest};

fn string(text: &str) -> AnyValue {
    AnyValue {
        value: Some(Value::StringValue(text.into())),
    }
}

fn kv(key: &str, value: &str) -> KeyValue {
    KeyValue {
        key: key.into(),
        value: Some(string(value)),
        key_strindex: 0,
    }
}

fn request(records: Vec<LogRecord>) -> ExportLogsServiceRequest {
    ExportLogsServiceRequest {
        resource_logs: vec![ResourceLogs {
            resource: Some(Resource {
                attributes: vec![kv("service.name", "checkout")],
                ..Default::default()
            }),
            scope_logs: vec![ScopeLogs {
                log_records: records,
                ..Default::default()
            }],
            schema_url: String::new(),
        }],
    }
}

fn text(batch: &RecordBatch, name: &str, row: usize) -> String {
    batch
        .column_by_name(name)
        .unwrap()
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap()
        .value(row)
        .to_string()
}

fn ts(batch: &RecordBatch, row: usize) -> i64 {
    batch
        .column_by_name("ts")
        .unwrap()
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .value(row)
}

#[test]
fn records_keep_severity_body_and_trace_link() {
    let record = LogRecord {
        time_unix_nano: 1_000,
        severity_number: 17,
        body: Some(string("payment failed")),
        trace_id: vec![0xab; 16],
        span_id: vec![0x01; 8],
        attributes: vec![kv("user.id", "42")],
        ..Default::default()
    };
    let batch = decode_logs(&request(vec![record])).unwrap().batch;
    assert_eq!(batch.schema(), logs_schema());
    assert_eq!(ts(&batch, 0), 1_000);
    assert_eq!(text(&batch, "service", 0), "checkout");
    assert_eq!(text(&batch, "severity", 0), "ERROR");
    let numbers = batch
        .column_by_name("severity_number")
        .unwrap()
        .as_any()
        .downcast_ref::<UInt8Array>()
        .unwrap();
    assert_eq!(numbers.value(0), 17);
    assert_eq!(text(&batch, "body", 0), "payment failed");
    assert_eq!(text(&batch, "trace_id", 0), "ab".repeat(16));
    assert_eq!(text(&batch, "span_id", 0), "01".repeat(8));
}

#[test]
fn missing_times_fall_back_to_observed_then_now() {
    let observed = LogRecord {
        observed_time_unix_nano: 2_000,
        ..Default::default()
    };
    let neither = LogRecord::default();
    let batch = decode_logs(&request(vec![observed, neither]))
        .unwrap()
        .batch;
    assert_eq!(ts(&batch, 0), 2_000);
    assert!(ts(&batch, 1) > 1_700_000_000_000_000_000);
    assert_eq!(text(&batch, "trace_id", 1), "");
}

#[test]
fn structured_bodies_become_key_value_text() {
    let body = AnyValue {
        value: Some(Value::KvlistValue(KeyValueList {
            values: vec![kv("event", "login"), kv("user", "42")],
        })),
    };
    let record = LogRecord {
        time_unix_nano: 1,
        body: Some(body),
        severity_text: "warning".into(),
        ..Default::default()
    };
    let batch = decode_logs(&request(vec![record])).unwrap().batch;
    assert_eq!(text(&batch, "body", 0), "event=login user=42");
    assert_eq!(text(&batch, "severity", 0), "WARNING");
}
