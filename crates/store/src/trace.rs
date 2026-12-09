use serde::Deserialize;

use crate::client::Http;
use crate::logs::{logs, LogRow, LogsQuery};
use crate::rows::{json_rows, JSON_ROWS};
use crate::Error;

const MAX_SPANS: usize = 10_000;
const MAX_LOGS: usize = 10_000;

/// Every span of one request, plus the log lines written inside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    pub spans: Vec<SpanRow>,
    pub logs: Vec<LogRow>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SpanRow {
    pub span_id: String,
    pub parent_span_id: String,
    pub service: String,
    pub name: String,
    pub kind: String,
    pub start_ns: i64,
    pub duration_ns: i64,
    pub status: String,
    pub status_message: String,
}

const SQL: &str = "SELECT
    span_id, parent_span_id, service, name, kind,
    toUnixTimestamp64Nano(ts) AS start_ns, duration_ns, status, status_message
FROM spans
WHERE trace_id = {trace:String}
ORDER BY ts, span_id";

/// Spans and logs ordered by time. `trace_id` is lowercase hex.
pub async fn trace(http: &Http, trace_id: &str) -> Result<Trace, Error> {
    let sql = format!("{SQL}\nLIMIT {MAX_SPANS}\nFORMAT JSONEachRow");
    let params = [("param_trace", trace_id), JSON_ROWS];
    let body = http.run(&params, sql).await?;
    let spans = json_rows::<SpanRow>(&body)?;
    let logs = logs(
        http,
        &LogsQuery {
            trace_id: Some(trace_id.to_string()),
            limit: MAX_LOGS,
            ..LogsQuery::default()
        },
    )
    .await?;
    Ok(Trace { spans, logs })
}
