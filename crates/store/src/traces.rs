use serde::{Deserialize, Serialize};

use crate::client::Http;
use crate::rows::{json_rows, JSON_ROWS};
use crate::Error;

#[derive(Debug, Clone, Default)]
pub struct TracesQuery {
    pub since_ns: i64,
    /// Keep traces with at least one span from this service.
    pub service: Option<String>,
    /// Keep traces with at least one failed span.
    pub errors_only: bool,
    pub min_duration_ns: i64,
    pub limit: usize,
    /// Require a root agent span from the requested service.
    pub completed_turns_only: bool,
}

/// One request: its root operation, how long it took end to end, and how many spans failed.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct TraceSummary {
    pub trace_id: String,
    pub start_ns: i64,
    pub duration_ns: i64,
    pub service: String,
    pub name: String,
    pub spans: u64,
    pub errors: u64,
}

/// The root is the span without a parent. When the root has not arrived (or was not
/// sent), the earliest span stands in. Aliases differ from column names on purpose:
/// ClickHouse would otherwise substitute them inside the aggregates.
const TRACE_SUMMARY: &str = "
    toUnixTimestamp64Nano(min(ts)) AS start_ns,
    max(toUnixTimestamp64Nano(ts) + duration_ns) - start_ns AS trace_duration_ns,
    if(countIf(parent_span_id = '') > 0,
       argMinIf(service, ts, parent_span_id = ''), argMin(service, ts)) AS root_service,
    if(countIf(parent_span_id = '') > 0,
       argMinIf(name, ts, parent_span_id = ''), argMin(name, ts)) AS root_name";

pub(crate) const AGENT_ROOT: &str = "parent_span_id = ''
    AND (attrs['gen_ai.operation.name'] = 'invoke_agent'
         OR name = 'invoke_agent' OR startsWith(name, 'invoke_agent '))";

const TURN_SUMMARY: &str = "
    toUnixTimestamp64Nano(minIf(ts, turn_root)) AS start_ns,
    argMinIf(duration_ns, ts, turn_root) AS trace_duration_ns,
    argMinIf(service, ts, turn_root) AS root_service,
    argMinIf(name, ts, turn_root) AS root_name";

const TRACE_COUNTS: &str = "
    count() AS span_count,
    countIf(status = 'error') AS error_count
FROM spans
WHERE ts >= fromUnixTimestamp64Nano({since:Int64}, 'UTC')
GROUP BY trace_id
HAVING ({service:String} = '' OR countIf(service = {service:String}) > 0)
   AND ({errors:UInt8} = 0 OR error_count > 0)
   AND trace_duration_ns >= {min_duration:Int64}";

#[derive(Deserialize)]
struct Raw {
    trace_id: String,
    start_ns: i64,
    trace_duration_ns: i64,
    root_service: String,
    root_name: String,
    span_count: u64,
    error_count: u64,
}

/// Newest first.
pub async fn traces(http: &Http, query: &TracesQuery) -> Result<Vec<TraceSummary>, Error> {
    let limit = query.limit.clamp(1, 10_000);
    let turn_root = format!(
        "WITH ({AGENT_ROOT} AND ({{service:String}} = '' OR service = {{service:String}})) AS turn_root"
    );
    let (root, summary, filter, recency) = if query.completed_turns_only {
        (
            turn_root.as_str(),
            TURN_SUMMARY,
            "AND countIf(turn_root) > 0",
            "start_ns + trace_duration_ns",
        )
    } else {
        ("", TRACE_SUMMARY, "", "start_ns")
    };
    let sql = format!(
        "{root}\nSELECT trace_id, {summary}, {TRACE_COUNTS}\n{filter}
         ORDER BY {recency} DESC, trace_id\nLIMIT {limit}\nFORMAT JSONEachRow"
    );
    let since = query.since_ns.to_string();
    let min_duration = query.min_duration_ns.to_string();
    let params = [
        ("param_since", since.as_str()),
        (
            "param_service",
            query.service.as_deref().unwrap_or_default(),
        ),
        ("param_errors", if query.errors_only { "1" } else { "0" }),
        ("param_min_duration", min_duration.as_str()),
        JSON_ROWS,
    ];
    let body = http.run(&params, sql).await?;
    let rows = json_rows::<Raw>(&body)?
        .into_iter()
        .map(|raw| TraceSummary {
            trace_id: raw.trace_id,
            start_ns: raw.start_ns,
            duration_ns: raw.trace_duration_ns,
            service: raw.root_service,
            name: raw.root_name,
            spans: raw.span_count,
            errors: raw.error_count,
        })
        .collect();
    Ok(rows)
}
