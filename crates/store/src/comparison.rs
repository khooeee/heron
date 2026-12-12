use serde::{Deserialize, Serialize};

use crate::client::Http;
use crate::rows::{json_rows, JSON_ROWS};
use crate::traces::AGENT_ROOT;
use crate::Error;

mod hosts;

pub use hosts::{HostComparison, Samples};

pub struct ComparisonQuery {
    pub service: String,
    /// Earliest span start to scan, including turns that begin before the baseline window.
    pub scan_start_ns: i64,
    pub baseline_start_ns: i64,
    pub split_ns: i64,
    pub recent_end_ns: i64,
}

#[derive(Deserialize, Serialize)]
pub struct WindowComparison {
    service: String,
    pub baseline: Window,
    pub recent: Window,
    pub tool_slowdowns: Vec<ToolSlowdown>,
    #[serde(flatten)]
    host_context: hosts::HostContext,
}

impl WindowComparison {
    pub fn hosts(&self) -> &[HostComparison] {
        &self.host_context.hosts
    }

    pub fn hosts_truncated(&self) -> bool {
        self.host_context.hosts_truncated
    }
}

#[derive(Deserialize, Serialize)]
pub struct Window {
    pub start_ns: i64,
    pub end_ns: i64,
    #[serde(flatten)]
    pub stats: WindowStats,
}

#[derive(Default, Deserialize, Serialize)]
pub struct WindowStats {
    #[serde(skip_serializing, default)]
    is_recent: u8,
    pub turns: u64,
    unattributed_turns: u64,
    failed_turns: u64,
    pub error_rate: Option<f64>,
    pub p95_duration_ns: Option<i64>,
    pub slowest_trace_id: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct ToolSlowdown {
    pub tool: String,
    pub baseline_calls: u64,
    pub recent_calls: u64,
    pub baseline_p95_ns: i64,
    pub recent_p95_ns: i64,
    p95_increase_ns: i64,
    pub slowest_recent_trace_id: String,
}

#[derive(Default, Deserialize)]
pub struct TurnLatency {
    is_recent: u8,
    pub turns: u64,
    pub p95_duration_ns: Option<i64>,
}

#[derive(Default)]
pub struct LatencyComparison {
    pub baseline: TurnLatency,
    pub recent: TurnLatency,
}

const LATENCY: &str = "
    SELECT completed_ns >= {split_ns:Int64} AS is_recent,
           count() AS turns,
           toInt64(quantileTDigest(0.95)(turn_duration_ns)) AS p95_duration_ns
    FROM completed_turns
    GROUP BY is_recent
    FORMAT JSONEachRow";

const WINDOW_STATS: &str = "
    SELECT completed_ns >= {split_ns:Int64} AS is_recent,
           count() AS turns,
           countIf(turn_host IN ('', 'unknown')) AS unattributed_turns,
           countIf(trace_id IN (
               SELECT trace_id FROM spans
               WHERE status = 'error' AND ts >= scan_start AND ts < recent_end
                 AND trace_id IN (SELECT trace_id FROM completed_turns)
           )) AS failed_turns,
           failed_turns / turns AS error_rate,
           toInt64(quantileTDigest(0.95)(turn_duration_ns)) AS p95_duration_ns,
           argMax(trace_id, (turn_duration_ns, trace_id)) AS slowest_trace_id
    FROM completed_turns
    GROUP BY is_recent
    FORMAT JSONEachRow";

// One tool observation per span ID, even when a sender retried an accepted export.
const TOOL_SLOWDOWNS: &str = "
    SELECT tool,
           countIf(NOT is_recent) AS baseline_calls,
           countIf(is_recent) AS recent_calls,
           toInt64(quantileTDigestOrNullIf(0.95)(call_duration_ns, NOT is_recent)) AS baseline_p95_ns,
           toInt64(quantileTDigestOrNullIf(0.95)(call_duration_ns, is_recent)) AS recent_p95_ns,
           recent_p95_ns - baseline_p95_ns AS p95_increase_ns,
           argMaxIf(trace_id, (call_duration_ns, trace_id), is_recent) AS slowest_recent_trace_id
    FROM (
        SELECT calls.trace_id AS trace_id,
               argMin(if(attrs['gen_ai.tool.name'] != '', attrs['gen_ai.tool.name'],
                         if(startsWith(name, 'execute_tool '),
                            substring(name, length('execute_tool ') + 1), name)), ts) AS tool,
               max(duration_ns) AS call_duration_ns,
               any(completed_ns) >= {split_ns:Int64} AS is_recent
        FROM spans AS calls
        INNER JOIN completed_turns AS turns ON calls.trace_id = turns.trace_id
        WHERE ts >= scan_start AND ts < recent_end
          AND (attrs['gen_ai.operation.name'] = 'execute_tool'
               OR name = 'execute_tool' OR startsWith(name, 'execute_tool '))
        GROUP BY calls.trace_id, span_id
    )
    GROUP BY tool
    HAVING p95_increase_ns > 0
    ORDER BY p95_increase_ns DESC, tool
    LIMIT 10
    FORMAT JSONEachRow";

struct TurnQuery<'a> {
    service: &'a str,
    scan_start: String,
    baseline_start: String,
    split: String,
    recent_end: String,
}

impl<'a> TurnQuery<'a> {
    fn new(query: &'a ComparisonQuery) -> Self {
        Self {
            service: &query.service,
            scan_start: query.scan_start_ns.to_string(),
            baseline_start: query.baseline_start_ns.to_string(),
            split: query.split_ns.to_string(),
            recent_end: query.recent_end_ns.to_string(),
        }
    }

    fn params(&self) -> [(&str, &str); 6] {
        [
            ("param_service", self.service),
            ("param_scan_start_ns", &self.scan_start),
            ("param_baseline_start_ns", &self.baseline_start),
            ("param_split_ns", &self.split),
            ("param_recent_end_ns", &self.recent_end),
            JSON_ROWS,
        ]
    }
}

fn completed_turns() -> String {
    // Take one agent root per trace and assign all its spans to the window where it ended.
    format!(
        "WITH fromUnixTimestamp64Nano({{scan_start_ns:Int64}}, 'UTC') AS scan_start,
              fromUnixTimestamp64Nano({{recent_end_ns:Int64}}, 'UTC') AS recent_end,
              completed_turns AS (
                  SELECT trace_id,
                         argMin(toUnixTimestamp64Nano(ts) + duration_ns, (ts, span_id)) AS completed_ns,
                         argMin(duration_ns, (ts, span_id)) AS turn_duration_ns,
                         argMin(host, (ts, span_id)) AS turn_host
                  FROM spans
                  WHERE service = {{service:String}} AND ts >= scan_start AND ts < recent_end
                    AND {AGENT_ROOT}
                  GROUP BY trace_id
                  HAVING completed_ns >= {{baseline_start_ns:Int64}}
                     AND completed_ns < {{recent_end_ns:Int64}}
              )"
    )
}

pub async fn latency(http: &Http, query: &ComparisonQuery) -> Result<LatencyComparison, Error> {
    let query = TurnQuery::new(query);
    let body = http
        .run(&query.params(), format!("{}{LATENCY}", completed_turns()))
        .await?;
    let mut comparison = LatencyComparison::default();
    for window in json_rows::<TurnLatency>(&body)? {
        if window.is_recent == 0 {
            comparison.baseline = window;
        } else {
            comparison.recent = window;
        }
    }
    Ok(comparison)
}

pub async fn compare(http: &Http, query: ComparisonQuery) -> Result<WindowComparison, Error> {
    let turn_query = TurnQuery::new(&query);
    let params = turn_query.params();
    let cte = completed_turns();
    let body = http.run(&params, format!("{cte}{WINDOW_STATS}")).await?;
    let mut baseline = Window {
        start_ns: query.baseline_start_ns,
        end_ns: query.split_ns,
        stats: WindowStats::default(),
    };
    let mut recent = Window {
        start_ns: query.split_ns,
        end_ns: query.recent_end_ns,
        stats: WindowStats::default(),
    };
    for stats in json_rows::<WindowStats>(&body)? {
        if stats.is_recent == 0 {
            baseline.stats = stats;
        } else {
            recent.stats = stats;
        }
    }
    let tool_slowdowns = if baseline.stats.turns > 0 && recent.stats.turns > 0 {
        let body = http.run(&params, format!("{cte}{TOOL_SLOWDOWNS}")).await?;
        json_rows(&body)?
    } else {
        Vec::new()
    };
    let host_context = if baseline.stats.turns > baseline.stats.unattributed_turns
        || recent.stats.turns > recent.stats.unattributed_turns
    {
        hosts::compare(http, &cte, &params, &query).await?
    } else {
        hosts::HostContext::default()
    };
    Ok(WindowComparison {
        service: query.service,
        baseline,
        recent,
        tool_slowdowns,
        host_context,
    })
}
