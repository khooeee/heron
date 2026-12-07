use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue};
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::number_data_point::Value as PointValue;
use opentelemetry_proto::tonic::metrics::v1::{
    AggregationTemporality, Gauge, Histogram, HistogramDataPoint, Metric, NumberDataPoint,
    ResourceMetrics, ScopeMetrics, Sum,
};
use opentelemetry_proto::tonic::resource::v1::Resource;

use crate::{decode_metrics, ExportMetricsServiceRequest};

fn kv(key: &str, value: &str) -> KeyValue {
    KeyValue {
        key: key.to_string(),
        value: Some(AnyValue {
            value: Some(Value::StringValue(value.to_string())),
        }),
        key_strindex: 0,
    }
}

fn point(ts: u64, value: f64, attrs: Vec<KeyValue>) -> NumberDataPoint {
    NumberDataPoint {
        attributes: attrs,
        start_time_unix_nano: 0,
        time_unix_nano: ts,
        exemplars: vec![],
        flags: 0,
        value: Some(PointValue::AsDouble(value)),
    }
}

fn resource(
    host: &str,
    metric: &str,
    unit: &str,
    value: f64,
    attrs: Vec<KeyValue>,
) -> ResourceMetrics {
    ResourceMetrics {
        resource: Some(Resource {
            attributes: vec![kv("host.name", host)],
            dropped_attributes_count: 0,
            entity_refs: vec![],
        }),
        scope_metrics: vec![ScopeMetrics {
            scope: None,
            metrics: vec![Metric {
                name: metric.to_string(),
                description: String::new(),
                unit: unit.to_string(),
                metadata: vec![],
                data: Some(Data::Gauge(Gauge {
                    data_points: vec![point(1_700_000_000_000_000_000, value, attrs)],
                })),
            }],
            schema_url: String::new(),
        }],
        schema_url: String::new(),
    }
}

#[test]
fn decodes_two_hosts_and_skips_histograms() {
    let mut request = ExportMetricsServiceRequest {
        resource_metrics: vec![
            resource(
                "mac.local",
                "system.memory.usage",
                "By",
                8_000_000_000.0,
                vec![kv("state", "used")],
            ),
            resource(
                "linux.local",
                "system.cpu.utilization",
                "1",
                0.25,
                vec![kv("cpu", "cpu0"), kv("state", "user")],
            ),
        ],
    };
    request.resource_metrics[0].scope_metrics[0]
        .metrics
        .push(Metric {
            name: "http.server.duration".to_string(),
            description: String::new(),
            unit: "s".to_string(),
            metadata: vec![],
            data: Some(Data::Histogram(Histogram {
                data_points: vec![HistogramDataPoint::default()],
                aggregation_temporality: 0,
            })),
        });

    let decoded = decode_metrics(&request).unwrap();
    assert_eq!(decoded.skipped, 1);
    assert_eq!(decoded.batch.num_rows(), 2);
    let hosts = decoded.batch.column_by_name("host").unwrap();
    let hosts = hosts
        .as_any()
        .downcast_ref::<arrow::array::StringArray>()
        .unwrap();
    assert_eq!(hosts.value(0), "mac.local");
    assert_eq!(hosts.value(1), "linux.local");
    let attrs = decoded.batch.column_by_name("attrs").unwrap();
    let attrs = attrs
        .as_any()
        .downcast_ref::<arrow::array::StringArray>()
        .unwrap();
    assert_eq!(attrs.value(1), "cpu=cpu0,state=user");
}

#[test]
fn cumulative_sum_kind() {
    let request = ExportMetricsServiceRequest {
        resource_metrics: vec![ResourceMetrics {
            resource: None,
            scope_metrics: vec![ScopeMetrics {
                scope: None,
                metrics: vec![Metric {
                    name: "system.cpu.time".to_string(),
                    description: String::new(),
                    unit: "s".to_string(),
                    metadata: vec![],
                    data: Some(Data::Sum(Sum {
                        data_points: vec![point(10, 3.0, vec![])],
                        aggregation_temporality: AggregationTemporality::Cumulative as i32,
                        is_monotonic: true,
                    })),
                }],
                schema_url: String::new(),
            }],
            schema_url: String::new(),
        }],
    };
    let decoded = decode_metrics(&request).unwrap();
    let kind = decoded.batch.column_by_name("kind").unwrap();
    let kind = kind
        .as_any()
        .downcast_ref::<arrow::array::StringArray>()
        .unwrap();
    assert_eq!(kind.value(0), "cumulative");
    let host = decoded.batch.column_by_name("host").unwrap();
    let host = host
        .as_any()
        .downcast_ref::<arrow::array::StringArray>()
        .unwrap();
    assert_eq!(host.value(0), "unknown");
}
