use crate::client::Http;
use crate::Error;

/// One row per data point. Sorted so one host's metric is contiguous on disk,
/// partitioned by day so expired days drop as whole parts.
const TABLE: &str = "CREATE TABLE IF NOT EXISTS metrics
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

/// Creates the database and table if they are missing. Existing tables are left as they are.
pub async fn migrate(http: &Http) -> Result<(), Error> {
    let database = format!("CREATE DATABASE IF NOT EXISTS `{}`", http.database());
    http.run_on_server(database).await?;
    http.run(&[], TABLE).await?;
    Ok(())
}
