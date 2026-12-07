use chrono::{DateTime, TimeZone, Utc};
use store::HistoryRow;

pub fn format_rows(rows: &[HistoryRow]) -> String {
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
            format_time(row.last_ts_ns),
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

fn format_time(ts_ns: i64) -> String {
    let seconds = ts_ns.div_euclid(1_000_000_000);
    let nanos = ts_ns.rem_euclid(1_000_000_000) as u32;
    Utc.timestamp_opt(seconds, nanos)
        .single()
        .map(|time: DateTime<Utc>| time.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_else(|| ts_ns.to_string())
}

fn clip(text: &str, width: usize) -> String {
    if text.len() <= width {
        return text.to_string();
    }
    let mut end = width.saturating_sub(1);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}
