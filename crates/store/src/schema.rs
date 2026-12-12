use crate::client::Http;
use crate::Error;

/// One row per data point. Sorted so one host's metric is contiguous on disk.
const METRICS: &str = "CREATE TABLE IF NOT EXISTS metrics
(
    ts DateTime64(9, 'UTC') CODEC(DoubleDelta, ZSTD),
    host LowCardinality(String),
    metric LowCardinality(String),
    kind LowCardinality(String),
    unit LowCardinality(String),
    attrs LowCardinality(String),
    value Float64 CODEC(Gorilla, ZSTD)
)
ENGINE = MergeTree
PARTITION BY toDate(ts)
ORDER BY (host, metric, attrs, ts)
TTL toDateTime(ts) + INTERVAL 7 DAY
SETTINGS ttl_only_drop_parts = 1";

// Alert snapshots have their own history, including after the source spans expire.
const ALERT_EVENTS: &str = "CREATE TABLE IF NOT EXISTS alert_events
(
    service LowCardinality(String),
    event_ns Int64 CODEC(Delta, ZSTD),
    is_open UInt8,
    comparison String CODEC(ZSTD)
)
ENGINE = MergeTree
ORDER BY (service, event_ns)";

/// One row per span, sorted by service and operation. The bloom filter lets a lookup by
/// trace ID skip most of the table.
const SPANS: &str = "CREATE TABLE IF NOT EXISTS spans
(
    ts DateTime64(9, 'UTC') CODEC(Delta, ZSTD),
    trace_id String CODEC(ZSTD),
    span_id String CODEC(ZSTD),
    parent_span_id String CODEC(ZSTD),
    service LowCardinality(String),
    host LowCardinality(String),
    name LowCardinality(String),
    kind LowCardinality(String),
    duration_ns Int64 CODEC(T64, ZSTD),
    status LowCardinality(String),
    status_message String CODEC(ZSTD),
    attrs Map(LowCardinality(String), String) CODEC(ZSTD),
    resource Map(LowCardinality(String), String) CODEC(ZSTD),
    INDEX trace_id_bloom trace_id TYPE bloom_filter(0.001) GRANULARITY 1
)
ENGINE = MergeTree
PARTITION BY toDate(ts)
ORDER BY (service, name, ts)
TTL toDateTime(ts) + INTERVAL 7 DAY
SETTINGS ttl_only_drop_parts = 1";

/// One row per log record, sorted by service and time.
const LOGS: &str = "CREATE TABLE IF NOT EXISTS logs
(
    ts DateTime64(9, 'UTC') CODEC(Delta, ZSTD),
    service LowCardinality(String),
    host LowCardinality(String),
    severity LowCardinality(String),
    severity_number UInt8,
    body String CODEC(ZSTD),
    trace_id String CODEC(ZSTD),
    span_id String CODEC(ZSTD),
    attrs Map(LowCardinality(String), String) CODEC(ZSTD),
    resource Map(LowCardinality(String), String) CODEC(ZSTD),
    INDEX trace_id_bloom trace_id TYPE bloom_filter(0.001) GRANULARITY 1
)
ENGINE = MergeTree
PARTITION BY toDate(ts)
ORDER BY (service, ts)
TTL toDateTime(ts) + INTERVAL 7 DAY
SETTINGS ttl_only_drop_parts = 1";

/// Creates the database and tables if they are missing. Existing tables are left as they are.
pub async fn migrate(http: &Http) -> Result<(), Error> {
    let database = format!("CREATE DATABASE IF NOT EXISTS `{}`", http.database());
    http.run_on_server(database).await?;
    for table in [METRICS, SPANS, LOGS, ALERT_EVENTS] {
        http.run(&[], table).await?;
    }
    Ok(())
}
