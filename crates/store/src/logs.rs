use serde::{Deserialize, Serialize};

use crate::client::Http;
use crate::rows::{json_rows, JSON_ROWS};
use crate::Error;

#[derive(Debug, Clone, Default)]
pub struct LogsQuery {
    pub since_ns: i64,
    pub service: Option<String>,
    /// Lowest OTLP severity number to keep: 9 INFO, 13 WARN, 17 ERROR. Zero keeps all.
    pub min_severity: u8,
    /// Case-insensitive substring of the body.
    pub grep: Option<String>,
    pub trace_id: Option<String>,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct LogRow {
    pub ts_ns: i64,
    pub service: String,
    pub severity: String,
    pub body: String,
    pub trace_id: String,
    pub span_id: String,
}

/// Every filter value is bound as a query parameter.
const SQL: &str = "SELECT
    toUnixTimestamp64Nano(ts) AS ts_ns, service, severity, body, trace_id, span_id
FROM logs
WHERE ts >= fromUnixTimestamp64Nano({since:Int64}, 'UTC')
  AND ({service:String} = '' OR service = {service:String})
  AND severity_number >= {min_severity:UInt8}
  AND ({grep:String} = '' OR positionCaseInsensitiveUTF8(body, {grep:String}) > 0)
  AND ({trace:String} = '' OR trace_id = {trace:String})
ORDER BY ts DESC";

/// The most recent matches, returned oldest first so they read like a log file.
pub async fn logs(http: &Http, query: &LogsQuery) -> Result<Vec<LogRow>, Error> {
    let limit = query.limit.clamp(1, 10_000);
    let sql = format!("{SQL}\nLIMIT {limit}\nFORMAT JSONEachRow");
    let since = query.since_ns.to_string();
    let min_severity = query.min_severity.to_string();
    let params = [
        ("param_since", since.as_str()),
        (
            "param_service",
            query.service.as_deref().unwrap_or_default(),
        ),
        ("param_min_severity", min_severity.as_str()),
        ("param_grep", query.grep.as_deref().unwrap_or_default()),
        ("param_trace", query.trace_id.as_deref().unwrap_or_default()),
        JSON_ROWS,
    ];
    let body = http.run(&params, sql).await?;
    let mut rows = json_rows::<LogRow>(&body)?;
    rows.reverse();
    Ok(rows)
}
