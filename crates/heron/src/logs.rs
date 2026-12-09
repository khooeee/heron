use store::{LogRow, LogsQuery, Store};

use crate::args::LogsArgs;
use crate::duration::since_ns;
use crate::format::{clip, clock, one_line};

pub async fn run(args: LogsArgs) -> Result<(), String> {
    let min_severity = match &args.severity {
        Some(name) => severity_floor(name)?,
        None => 0,
    };
    let trace_id = match &args.trace {
        Some(id) => Some(crate::trace::trace_id(id)?),
        None => None,
    };
    let store = Store::new(args.clickhouse.into_config()).map_err(|err| err.to_string())?;
    let rows = store
        .logs(LogsQuery {
            since_ns: since_ns(&args.since)?,
            service: args.service.filter(|service| !service.is_empty()),
            min_severity,
            grep: args.grep.filter(|text| !text.is_empty()),
            trace_id,
            limit: args.limit,
        })
        .await
        .map_err(|err| err.to_string())?;
    print!("{}", format_logs(&rows));
    Ok(())
}

/// OTLP severity numbers come in bands of four; each name is the bottom of its band.
fn severity_floor(name: &str) -> Result<u8, String> {
    match name.to_ascii_lowercase().as_str() {
        "trace" => Ok(1),
        "debug" => Ok(5),
        "info" => Ok(9),
        "warn" | "warning" => Ok(13),
        "error" => Ok(17),
        "fatal" => Ok(21),
        _ => Err(format!(
            "severity {name} must be trace, debug, info, warn, error, or fatal"
        )),
    }
}

/// Oldest first, like a log file. Lines written inside a request end with its trace ID.
fn format_logs(rows: &[LogRow]) -> String {
    if rows.is_empty() {
        return "no log lines\n".to_string();
    }
    let mut lines = Vec::with_capacity(rows.len() + 1);
    for row in rows {
        let mut line = format!(
            "{:<18}  {:<5}  {:<16}  {}",
            clock(row.ts_ns),
            clip(&row.severity, 5),
            clip(&row.service, 16),
            one_line(&row.body),
        );
        if !row.trace_id.is_empty() {
            line.push_str(&format!("  trace={}", row.trace_id));
        }
        lines.push(line);
    }
    lines.push(String::new());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_names_map_to_band_floors() {
        assert_eq!(severity_floor("WARN"), Ok(13));
        assert_eq!(severity_floor("error"), Ok(17));
        assert!(severity_floor("loud").is_err());
    }
}
