use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use arrow::array::{Int64Builder, RecordBatch, StringBuilder, UInt8Builder};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::logs::v1::LogRecord;

use crate::attrs::{body_text, host_from, service_from};
use crate::ids::hex_id;
use crate::map::{map_type, MapColumn};
use crate::severity::severity;
use crate::{DecodeError, Decoded};

const MAX_BODY: usize = 64 * 1024;

/// One row per log record. `ts` is Unix nanoseconds. `severity_number` is OTLP's 1–24
/// scale (0 when unknown). `trace_id` and `span_id` are lowercase hex, empty when the
/// record was not written inside a span.
pub fn logs_schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("ts", DataType::Int64, false),
        Field::new("service", DataType::Utf8, false),
        Field::new("host", DataType::Utf8, false),
        Field::new("severity", DataType::Utf8, false),
        Field::new("severity_number", DataType::UInt8, false),
        Field::new("body", DataType::Utf8, false),
        Field::new("trace_id", DataType::Utf8, false),
        Field::new("span_id", DataType::Utf8, false),
        Field::new("attrs", map_type(), false),
        Field::new("resource", map_type(), false),
    ]))
}

/// A record without an event time uses the time it was observed, then the time it arrived.
pub fn decode_logs(request: &ExportLogsServiceRequest) -> Result<Decoded, DecodeError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX))
        .unwrap_or(0);
    let mut cols = Columns::default();
    for resource_logs in &request.resource_logs {
        let resource = resource_logs
            .resource
            .as_ref()
            .map(|resource| resource.attributes.as_slice())
            .unwrap_or_default();
        let source = Source {
            service: service_from(resource),
            host: host_from(resource),
            resource,
            now,
        };
        for scope in &resource_logs.scope_logs {
            for record in &scope.log_records {
                cols.push(&source, record);
            }
        }
    }
    Ok(Decoded {
        batch: cols.finish()?,
        skipped: 0,
    })
}

struct Source<'a> {
    service: String,
    host: String,
    resource: &'a [KeyValue],
    now: u64,
}

#[derive(Default)]
struct Columns {
    ts: Int64Builder,
    service: StringBuilder,
    host: StringBuilder,
    severity: StringBuilder,
    severity_number: UInt8Builder,
    body: StringBuilder,
    trace_id: StringBuilder,
    span_id: StringBuilder,
    attrs: MapColumn,
    resource: MapColumn,
}

impl Columns {
    fn push(&mut self, source: &Source<'_>, record: &LogRecord) {
        let ts = [record.time_unix_nano, record.observed_time_unix_nano]
            .into_iter()
            .find(|ts| *ts != 0)
            .unwrap_or(source.now);
        let (number, name) = severity(record.severity_number, &record.severity_text);
        let body = record
            .body
            .as_ref()
            .map(|body| body_text(body, MAX_BODY))
            .unwrap_or_default();
        self.ts.append_value(i64::try_from(ts).unwrap_or(i64::MAX));
        self.service.append_value(&source.service);
        self.host.append_value(&source.host);
        self.severity.append_value(name);
        self.severity_number.append_value(number);
        self.body.append_value(body);
        self.trace_id.append_value(hex_id(&record.trace_id));
        self.span_id.append_value(hex_id(&record.span_id));
        self.attrs.append(&record.attributes);
        self.resource.append(source.resource);
    }

    fn finish(mut self) -> Result<RecordBatch, DecodeError> {
        Ok(RecordBatch::try_new(
            logs_schema(),
            vec![
                Arc::new(self.ts.finish()),
                Arc::new(self.service.finish()),
                Arc::new(self.host.finish()),
                Arc::new(self.severity.finish()),
                Arc::new(self.severity_number.finish()),
                Arc::new(self.body.finish()),
                Arc::new(self.trace_id.finish()),
                Arc::new(self.span_id.finish()),
                Arc::new(self.attrs.finish()),
                Arc::new(self.resource.finish()),
            ],
        )?)
    }
}
