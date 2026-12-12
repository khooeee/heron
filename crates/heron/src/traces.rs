use store::{Store, TraceSummary, TracesQuery};

use crate::args::TracesArgs;
use crate::duration::{nanos, parse_duration, since_ns};
use crate::format::{clip, clock, duration};

pub async fn run(args: TracesArgs) -> Result<(), String> {
    let min_duration_ns = match &args.min_duration {
        Some(text) => nanos(parse_duration(text)?),
        None => 0,
    };
    let store = Store::new(args.clickhouse.into_config()).map_err(|err| err.to_string())?;
    let rows = store
        .traces(TracesQuery {
            since_ns: since_ns(&args.since)?,
            service: args.service.filter(|service| !service.is_empty()),
            errors_only: args.errors,
            min_duration_ns,
            limit: args.limit,
            completed_turns_only: false,
        })
        .await
        .map_err(|err| err.to_string())?;
    print!("{}", format_traces(&rows));
    Ok(())
}

/// Newest first. The full trace ID is last so it can be copied into `heron trace`.
fn format_traces(rows: &[TraceSummary]) -> String {
    if rows.is_empty() {
        return "no traces\n".to_string();
    }
    let mut lines = vec![format!(
        "{:<18}  {:>9}  {:>5}  {:>3}  {:<16}  {:<32}  {}",
        "START (UTC)", "DURATION", "SPANS", "ERR", "SERVICE", "ROOT", "TRACE ID"
    )];
    for row in rows {
        let errors = if row.errors == 0 {
            String::new()
        } else {
            row.errors.to_string()
        };
        lines.push(format!(
            "{:<18}  {:>9}  {:>5}  {:>3}  {:<16}  {:<32}  {}",
            clock(row.start_ns),
            duration(row.duration_ns),
            row.spans,
            errors,
            clip(&row.service, 16),
            clip(&row.name, 32),
            row.trace_id,
        ));
    }
    lines.push(String::new());
    lines.join("\n")
}
