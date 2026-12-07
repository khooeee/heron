use arrow::array::{Float64Builder, Int64Builder, RecordBatch, StringBuilder};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::number_data_point::Value as PointValue;
use opentelemetry_proto::tonic::metrics::v1::{AggregationTemporality, NumberDataPoint};
use thiserror::Error;

use crate::attrs::{format_attrs, host_from};

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("could not build a metric batch: {0}")]
    Arrow(#[from] arrow::error::ArrowError),
}

#[derive(Debug)]
pub struct Decoded {
    pub batch: RecordBatch,
    pub skipped: usize,
}

pub fn schema() -> SchemaRef {
    std::sync::Arc::new(Schema::new(vec![
        Field::new("ts", DataType::Int64, false),
        Field::new("host", DataType::Utf8, false),
        Field::new("metric", DataType::Utf8, false),
        Field::new("kind", DataType::Utf8, false),
        Field::new("unit", DataType::Utf8, false),
        Field::new("attrs", DataType::Utf8, false),
        Field::new("value", DataType::Float64, false),
    ]))
}

pub fn decode_metrics(request: &ExportMetricsServiceRequest) -> Result<Decoded, DecodeError> {
    let mut cols = Columns::default();
    for resource_metrics in &request.resource_metrics {
        let host = resource_metrics
            .resource
            .as_ref()
            .map(|resource| host_from(&resource.attributes))
            .unwrap_or_else(|| "unknown".to_string());
        for scope in &resource_metrics.scope_metrics {
            for metric in &scope.metrics {
                push_metric(&mut cols, &host, &metric.name, &metric.unit, &metric.data);
            }
        }
    }
    let skipped = cols.skipped;
    Ok(Decoded {
        batch: cols.finish()?,
        skipped,
    })
}

struct Columns {
    ts: Int64Builder,
    host: StringBuilder,
    metric: StringBuilder,
    kind: StringBuilder,
    unit: StringBuilder,
    attrs: StringBuilder,
    value: Float64Builder,
    skipped: usize,
}

impl Default for Columns {
    fn default() -> Self {
        Self {
            ts: Int64Builder::new(),
            host: StringBuilder::new(),
            metric: StringBuilder::new(),
            kind: StringBuilder::new(),
            unit: StringBuilder::new(),
            attrs: StringBuilder::new(),
            value: Float64Builder::new(),
            skipped: 0,
        }
    }
}

impl Columns {
    fn push(&mut self, row: Point<'_>) {
        self.ts.append_value(row.ts);
        self.host.append_value(row.host);
        self.metric.append_value(row.metric);
        self.kind.append_value(row.kind);
        self.unit.append_value(row.unit);
        self.attrs.append_value(row.attrs);
        self.value.append_value(row.value);
    }

    fn finish(mut self) -> Result<RecordBatch, DecodeError> {
        let schema = schema();
        Ok(RecordBatch::try_new(
            schema,
            vec![
                std::sync::Arc::new(self.ts.finish()),
                std::sync::Arc::new(self.host.finish()),
                std::sync::Arc::new(self.metric.finish()),
                std::sync::Arc::new(self.kind.finish()),
                std::sync::Arc::new(self.unit.finish()),
                std::sync::Arc::new(self.attrs.finish()),
                std::sync::Arc::new(self.value.finish()),
            ],
        )?)
    }
}

fn push_metric(cols: &mut Columns, host: &str, name: &str, unit: &str, data: &Option<Data>) {
    match data {
        Some(Data::Gauge(gauge)) => {
            for point in &gauge.data_points {
                push_number(cols, host, name, "gauge", unit, point);
            }
        }
        Some(Data::Sum(sum)) => {
            let kind = sum_kind(sum.aggregation_temporality);
            for point in &sum.data_points {
                push_number(cols, host, name, kind, unit, point);
            }
        }
        Some(Data::Histogram(histogram)) => cols.skipped += histogram.data_points.len().max(1),
        Some(Data::ExponentialHistogram(histogram)) => {
            cols.skipped += histogram.data_points.len().max(1);
        }
        Some(Data::Summary(summary)) => cols.skipped += summary.data_points.len().max(1),
        None => cols.skipped += 1,
    }
}

fn push_number(
    cols: &mut Columns,
    host: &str,
    name: &str,
    kind: &str,
    unit: &str,
    point: &NumberDataPoint,
) {
    if point.time_unix_nano == 0 {
        cols.skipped += 1;
        return;
    }
    let Some(value) = point_value(point) else {
        cols.skipped += 1;
        return;
    };
    let ts = i64::try_from(point.time_unix_nano).unwrap_or(i64::MAX);
    let attrs = format_attrs(&point.attributes);
    cols.push(Point {
        ts,
        host,
        metric: name,
        kind,
        unit,
        attrs: &attrs,
        value,
    });
}

struct Point<'a> {
    ts: i64,
    host: &'a str,
    metric: &'a str,
    kind: &'a str,
    unit: &'a str,
    attrs: &'a str,
    value: f64,
}

fn point_value(point: &NumberDataPoint) -> Option<f64> {
    match point.value {
        Some(PointValue::AsDouble(value)) if value.is_finite() => Some(value),
        Some(PointValue::AsInt(value)) => Some(value as f64),
        _ => None,
    }
}

fn sum_kind(temporality: i32) -> &'static str {
    match AggregationTemporality::try_from(temporality) {
        Ok(AggregationTemporality::Delta) => "delta",
        Ok(AggregationTemporality::Cumulative) => "cumulative",
        _ => "sum",
    }
}
