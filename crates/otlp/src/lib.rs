//! Decode OpenTelemetry metrics into one Arrow batch per export.

mod attrs;
mod decode;

#[cfg(test)]
mod tests;

pub use decode::{decode_metrics, schema, Decoded};

pub use opentelemetry_proto::tonic::collector::metrics::v1::{
    metrics_service_server::{MetricsService, MetricsServiceServer},
    ExportMetricsServiceRequest, ExportMetricsServiceResponse,
};
