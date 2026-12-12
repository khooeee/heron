use serde::{Deserialize, Serialize};

use super::ComparisonQuery;
use crate::client::Http;
use crate::rows::json_rows;
use crate::Error;

const MAX_HOSTS: usize = 10;

#[derive(Default, Deserialize, Serialize)]
pub(super) struct HostContext {
    pub(super) hosts: Vec<HostComparison>,
    pub(super) hosts_truncated: bool,
}

#[derive(Deserialize, Serialize)]
pub struct HostComparison {
    pub host: String,
    pub baseline: HostWindow,
    pub recent: HostWindow,
}

#[derive(Deserialize, Serialize)]
pub struct HostWindow {
    pub turns: u64,
    pub p95_duration_ns: Option<i64>,
    pub cpu_busy: Samples,
    pub memory_used_bytes: Samples,
}

impl HostWindow {
    fn new(turns: u64, p95_duration_ns: Option<i64>, window_ns: i64) -> Self {
        Self {
            turns,
            p95_duration_ns,
            cpu_busy: Samples::empty(window_ns),
            memory_used_bytes: Samples::empty(window_ns),
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct Samples {
    pub samples: u64,
    pub average: Option<f64>,
    pub peak: Option<f64>,
    first_sample_ns: Option<i64>,
    last_sample_ns: Option<i64>,
    pub max_gap_ns: i64,
}

impl Samples {
    fn empty(window_ns: i64) -> Self {
        Self {
            samples: 0,
            average: None,
            peak: None,
            first_sample_ns: None,
            last_sample_ns: None,
            max_gap_ns: window_ns,
        }
    }
}

#[derive(Deserialize)]
struct HostTurns {
    host: String,
    baseline_turns: u64,
    baseline_p95_ns: Option<i64>,
    recent_turns: u64,
    recent_p95_ns: Option<i64>,
}

#[derive(Deserialize)]
struct MetricRow {
    host: String,
    is_recent: u8,
    is_cpu: u8,
    #[serde(flatten)]
    samples: Samples,
}

const HOST_TURNS: &str = "
    SELECT turn_host AS host,
           countIf(completed_ns < {split_ns:Int64}) AS baseline_turns,
           toInt64(quantileTDigestOrNullIf(0.95)(turn_duration_ns, completed_ns < {split_ns:Int64})) AS baseline_p95_ns,
           countIf(completed_ns >= {split_ns:Int64}) AS recent_turns,
           toInt64(quantileTDigestOrNullIf(0.95)(turn_duration_ns, completed_ns >= {split_ns:Int64})) AS recent_p95_ns
    FROM completed_turns
    WHERE turn_host NOT IN ('', 'unknown')
    GROUP BY host
    ORDER BY count() DESC, host";

// Average CPU cores per timestamp after coalescing repeats of each time series.
// The gap includes the start and end of the window as well as gaps between samples.
const METRICS: &str = "
    WITH fromUnixTimestamp64Nano({baseline_start_ns:Int64}, 'UTC') AS window_start,
         fromUnixTimestamp64Nano({recent_end_ns:Int64}, 'UTC') AS window_end,
         readings AS (
             SELECT host, metric, ts, attrs, avg(value) AS series_value
             FROM metrics
             WHERE host IN (SELECT arrayJoin(JSONExtract({hosts:String}, 'Array(String)')))
               AND ts >= window_start AND ts < window_end
               AND (
                   (metric = 'system.cpu.utilization' AND unit = '1' AND value BETWEEN 0 AND 1
                    AND hasAny(splitByChar(',', attrs), ['state=idle', 'cpu.mode=idle']))
                   OR
                   (metric = 'system.memory.usage' AND unit = 'By' AND isFinite(value) AND value >= 0
                    AND hasAny(splitByChar(',', attrs), ['state=used', 'system.memory.state=used']))
               )
             GROUP BY host, metric, ts, attrs
         ),
         samples_per_ts AS (
             SELECT host, metric, toUnixTimestamp64Nano(ts) AS ts_ns,
                    ts_ns >= {split_ns:Int64} AS is_recent,
                    if(metric = 'system.cpu.utilization', 1 - avg(series_value), avg(series_value)) AS reading
             FROM readings
             GROUP BY host, metric, ts
         ),
         samples_with_gaps AS (
             SELECT *, lagInFrame(ts_ns, 1, toInt64(0)) OVER (
                 PARTITION BY host, metric, is_recent ORDER BY ts_ns
                 ROWS BETWEEN 1 PRECEDING AND CURRENT ROW
             ) AS previous_ns
             FROM samples_per_ts
         )
    SELECT host, metric = 'system.cpu.utilization' AS is_cpu, is_recent,
           count() AS samples, avg(reading) AS average, max(reading) AS peak,
           min(ts_ns) AS first_sample_ns, max(ts_ns) AS last_sample_ns,
           greatest(
               max(ts_ns - greatest(previous_ns, if(is_recent, {split_ns:Int64}, {baseline_start_ns:Int64}))),
               if(is_recent, {recent_end_ns:Int64}, {split_ns:Int64}) - last_sample_ns
           ) AS max_gap_ns
    FROM samples_with_gaps
    GROUP BY host, metric, is_recent
    FORMAT JSONEachRow";

pub(super) async fn compare(
    http: &Http,
    turns_cte: &str,
    params: &[(&str, &str)],
    query: &ComparisonQuery,
) -> Result<HostContext, Error> {
    let limit = MAX_HOSTS + 1;
    let sql = format!("{turns_cte}{HOST_TURNS}\nLIMIT {limit}\nFORMAT JSONEachRow");
    let body = http.run(params, sql).await?;
    let mut turns = json_rows::<HostTurns>(&body)?;
    let hosts_truncated = turns.len() > MAX_HOSTS;
    turns.truncate(MAX_HOSTS);
    if turns.is_empty() {
        return Ok(HostContext::default());
    }

    let host_names: Vec<&str> = turns.iter().map(|row| row.host.as_str()).collect();
    let host_names = serde_json::to_string(&host_names)?;
    let mut metric_params = params.to_vec();
    metric_params.push(("param_hosts", &host_names));
    let body = http.run(&metric_params, METRICS).await?;
    let rows = json_rows::<MetricRow>(&body)?;
    let baseline_ns = query.split_ns - query.baseline_start_ns;
    let recent_ns = query.recent_end_ns - query.split_ns;
    let mut hosts: Vec<HostComparison> = turns
        .into_iter()
        .map(|row| HostComparison {
            host: row.host,
            baseline: HostWindow::new(row.baseline_turns, row.baseline_p95_ns, baseline_ns),
            recent: HostWindow::new(row.recent_turns, row.recent_p95_ns, recent_ns),
        })
        .collect();
    for row in rows {
        let Some(host) = hosts.iter_mut().find(|host| host.host == row.host) else {
            continue;
        };
        let window = if row.is_recent == 0 {
            &mut host.baseline
        } else {
            &mut host.recent
        };
        if row.is_cpu != 0 {
            window.cpu_busy = row.samples;
        } else {
            window.memory_used_bytes = row.samples;
        }
    }
    Ok(HostContext {
        hosts,
        hosts_truncated,
    })
}
