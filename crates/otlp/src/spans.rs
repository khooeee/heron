use std::sync::Arc;

use arrow::array::{Int64Builder, RecordBatch, StringBuilder};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::trace::v1::span::SpanKind;
use opentelemetry_proto::tonic::trace::v1::status::StatusCode;
use opentelemetry_proto::tonic::trace::v1::Span;

use crate::attrs::{host_from, service_from, truncate};
use crate::ids::hex_id;
use crate::map::{map_type, MapColumn};
use crate::{DecodeError, Decoded};

const MAX_TEXT: usize = 1024;

/// One row per span. `ts` is the start in Unix nanoseconds; IDs are lowercase hex and a
/// root span has an empty `parent_span_id`. Events and links are not kept.
pub fn spans_schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("ts", DataType::Int64, false),
        Field::new("trace_id", DataType::Utf8, false),
        Field::new("span_id", DataType::Utf8, false),
        Field::new("parent_span_id", DataType::Utf8, false),
        Field::new("service", DataType::Utf8, false),
        Field::new("host", DataType::Utf8, false),
        Field::new("name", DataType::Utf8, false),
        Field::new("kind", DataType::Utf8, false),
        Field::new("duration_ns", DataType::Int64, false),
        Field::new("status", DataType::Utf8, false),
        Field::new("status_message", DataType::Utf8, false),
        Field::new("attrs", map_type(), false),
        Field::new("resource", map_type(), false),
    ]))
}

pub fn decode_spans(request: &ExportTraceServiceRequest) -> Result<Decoded, DecodeError> {
    let mut cols = Columns::default();
    for resource_spans in &request.resource_spans {
        let resource = resource_spans
            .resource
            .as_ref()
            .map(|resource| resource.attributes.as_slice())
            .unwrap_or_default();
        let source = Source {
            service: service_from(resource),
            host: host_from(resource),
            resource,
        };
        for scope in &resource_spans.scope_spans {
            for span in &scope.spans {
                cols.push(&source, span);
            }
        }
    }
    let skipped = cols.skipped;
    Ok(Decoded {
        batch: cols.finish()?,
        skipped,
    })
}

struct Source<'a> {
    service: String,
    host: String,
    resource: &'a [KeyValue],
}

#[derive(Default)]
struct Columns {
    ts: Int64Builder,
    trace_id: StringBuilder,
    span_id: StringBuilder,
    parent_span_id: StringBuilder,
    service: StringBuilder,
    host: StringBuilder,
    name: StringBuilder,
    kind: StringBuilder,
    duration_ns: Int64Builder,
    status: StringBuilder,
    status_message: StringBuilder,
    attrs: MapColumn,
    resource: MapColumn,
    skipped: usize,
}

impl Columns {
    fn push(&mut self, source: &Source<'_>, span: &Span) {
        let trace_id = hex_id(&span.trace_id);
        let span_id = hex_id(&span.span_id);
        if trace_id.is_empty() || span_id.is_empty() || span.start_time_unix_nano == 0 {
            self.skipped += 1;
            return;
        }
        let duration = span
            .end_time_unix_nano
            .saturating_sub(span.start_time_unix_nano);
        let (status, message) = status(span);
        self.ts
            .append_value(i64::try_from(span.start_time_unix_nano).unwrap_or(i64::MAX));
        self.trace_id.append_value(trace_id);
        self.span_id.append_value(span_id);
        self.parent_span_id
            .append_value(hex_id(&span.parent_span_id));
        self.service.append_value(&source.service);
        self.host.append_value(&source.host);
        self.name.append_value(truncate(&span.name, MAX_TEXT));
        self.kind.append_value(kind(span.kind));
        self.duration_ns
            .append_value(i64::try_from(duration).unwrap_or(i64::MAX));
        self.status.append_value(status);
        self.status_message
            .append_value(truncate(message, MAX_TEXT));
        self.attrs.append(&span.attributes);
        self.resource.append(source.resource);
    }

    fn finish(mut self) -> Result<RecordBatch, DecodeError> {
        Ok(RecordBatch::try_new(
            spans_schema(),
            vec![
                Arc::new(self.ts.finish()),
                Arc::new(self.trace_id.finish()),
                Arc::new(self.span_id.finish()),
                Arc::new(self.parent_span_id.finish()),
                Arc::new(self.service.finish()),
                Arc::new(self.host.finish()),
                Arc::new(self.name.finish()),
                Arc::new(self.kind.finish()),
                Arc::new(self.duration_ns.finish()),
                Arc::new(self.status.finish()),
                Arc::new(self.status_message.finish()),
                Arc::new(self.attrs.finish()),
                Arc::new(self.resource.finish()),
            ],
        )?)
    }
}

fn kind(kind: i32) -> &'static str {
    match SpanKind::try_from(kind) {
        Ok(SpanKind::Internal) => "internal",
        Ok(SpanKind::Server) => "server",
        Ok(SpanKind::Client) => "client",
        Ok(SpanKind::Producer) => "producer",
        Ok(SpanKind::Consumer) => "consumer",
        _ => "unspecified",
    }
}

fn status(span: &Span) -> (&'static str, &str) {
    let Some(status) = span.status.as_ref() else {
        return ("unset", "");
    };
    let code = match StatusCode::try_from(status.code) {
        Ok(StatusCode::Ok) => "ok",
        Ok(StatusCode::Error) => "error",
        _ => "unset",
    };
    (code, &status.message)
}
