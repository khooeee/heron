//! Decode OpenTelemetry exports (metrics, traces, logs) into one Arrow batch each.

mod attrs;
mod decoded;
mod ids;
mod logs;
mod map;
mod metrics;
mod severity;
mod spans;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_logs;
#[cfg(test)]
mod tests_spans;

pub use decoded::{DecodeError, Decoded};
pub use logs::{decode_logs, logs_schema};
pub use metrics::{decode_metrics, metrics_schema};
pub use spans::{decode_spans, spans_schema};

pub use opentelemetry_proto::tonic::collector::logs::v1::{
    logs_service_server::{LogsService, LogsServiceServer},
    ExportLogsServiceRequest, ExportLogsServiceResponse,
};
pub use opentelemetry_proto::tonic::collector::metrics::v1::{
    metrics_service_server::{MetricsService, MetricsServiceServer},
    ExportMetricsServiceRequest, ExportMetricsServiceResponse,
};
pub use opentelemetry_proto::tonic::collector::trace::v1::{
    trace_service_server::{TraceService, TraceServiceServer},
    ExportTraceServiceRequest, ExportTraceServiceResponse,
};
