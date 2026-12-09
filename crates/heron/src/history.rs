use store::{HistoryQuery, HistoryRow, Store};

use crate::args::HistoryArgs;
use crate::duration::since_ns;
use crate::format::{clip, timestamp};

pub async fn run(args: HistoryArgs) -> Result<(), String> {
    let store = Store::new(args.clickhouse.into_config()).map_err(|err| err.to_string())?;
    let rows = store
        .history(HistoryQuery {
            since_ns: since_ns(&args.since)?,
            host: args.host.filter(|host| !host.is_empty()),
            limit: args.limit,
        })
        .await
        .map_err(|err| err.to_string())?;
    print!("{}", format_rows(&rows));
    Ok(())
}

fn format_rows(rows: &[HistoryRow]) -> String {
    if rows.is_empty() {
        return "no samples\n".to_string();
    }
    let mut lines = vec![format!(
        "{:<16} {:<28} {:<12} {:>8} {:>12} {:>12} {:>12}  {}",
        "HOST", "METRIC", "ATTRS", "SAMPLES", "MIN", "AVG", "LAST", "LAST AT"
    )];
    for row in rows {
        lines.push(format!(
            "{:<16} {:<28} {:<12} {:>8} {:>12} {:>12} {:>12}  {}",
            clip(&row.host, 16),
            clip(&row.metric, 28),
            clip(&row.attrs, 12),
            row.samples,
            format_value(&row.metric, &row.unit, row.min),
            format_value(&row.metric, &row.unit, row.avg),
            format_value(&row.metric, &row.unit, row.last),
            timestamp(row.last_ts_ns),
        ));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn format_value(metric: &str, unit: &str, value: f64) -> String {
    if unit == "By" {
        return human_bytes(value);
    }
    if metric.contains("utilization") {
        return format!("{:.1}%", value * 100.0);
    }
    if unit.is_empty() {
        format!("{value:.4}")
    } else {
        format!("{value:.4}{unit}")
    }
}

fn human_bytes(value: f64) -> String {
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = value.abs();
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < units.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1}{}", units[unit])
}
