use serde::Deserialize;

use crate::client::Http;
use crate::Error;

#[derive(Debug, Clone)]
pub struct HistoryQuery {
    pub since_ns: i64,
    pub host: Option<String>,
    pub limit: usize,
}

/// One series (host, metric, and attributes) summarized over the window.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRow {
    pub host: String,
    pub metric: String,
    pub kind: String,
    pub unit: String,
    pub attrs: String,
    pub samples: u64,
    pub min: f64,
    pub avg: f64,
    pub max: f64,
    pub last: f64,
    pub last_ts_ns: i64,
}

/// `host` and `since` are bound as query parameters, never spliced into the SQL.
const SQL: &str = "SELECT
    host, metric, kind, unit, attrs,
    count() AS samples,
    min(value) AS min_value,
    avg(value) AS avg_value,
    max(value) AS max_value,
    argMax(value, ts) AS last_value,
    toUnixTimestamp64Nano(max(ts)) AS last_ts
FROM metrics
WHERE ts >= fromUnixTimestamp64Nano({since:Int64}, 'UTC')
  AND ({host:String} = '' OR host = {host:String})
GROUP BY host, metric, kind, unit, attrs
ORDER BY host, metric, kind, attrs";

/// ClickHouse writes NaN and infinity as null in JSON.
#[derive(Deserialize)]
struct Raw {
    host: String,
    metric: String,
    kind: String,
    unit: String,
    attrs: String,
    samples: u64,
    min_value: Option<f64>,
    avg_value: Option<f64>,
    max_value: Option<f64>,
    last_value: Option<f64>,
    last_ts: i64,
}

pub async fn history(http: &Http, query: &HistoryQuery) -> Result<Vec<HistoryRow>, Error> {
    let limit = query.limit.clamp(1, 10_000);
    let sql = format!("{SQL}\nLIMIT {limit}\nFORMAT JSONEachRow");
    let since = query.since_ns.to_string();
    let host = query.host.as_deref().unwrap_or_default();
    let params = [
        ("param_since", since.as_str()),
        ("param_host", host),
        ("output_format_json_quote_64bit_integers", "0"),
    ];
    let body = http.run(&params, sql).await?;
    parse(&body)
}

fn parse(body: &[u8]) -> Result<Vec<HistoryRow>, Error> {
    let mut rows = Vec::new();
    for line in body.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        let raw: Raw = serde_json::from_slice(line)?;
        rows.push(HistoryRow {
            host: raw.host,
            metric: raw.metric,
            kind: raw.kind,
            unit: raw.unit,
            attrs: raw.attrs,
            samples: raw.samples,
            min: raw.min_value.unwrap_or_default(),
            avg: raw.avg_value.unwrap_or_default(),
            max: raw.max_value.unwrap_or_default(),
            last: raw.last_value.unwrap_or_default(),
            last_ts_ns: raw.last_ts,
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json_each_row() {
        let body = br#"{"host":"m5air","metric":"system.memory.usage","kind":"gauge","unit":"By","attrs":"state=used","samples":3,"min_value":1,"avg_value":2,"max_value":3,"last_value":null,"last_ts":42}
"#;
        let rows = parse(body).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].samples, 3);
        assert_eq!(rows[0].max, 3.0);
        assert_eq!(rows[0].last, 0.0);
        assert_eq!(rows[0].last_ts_ns, 42);
    }
}
