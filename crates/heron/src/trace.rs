use std::collections::{HashMap, HashSet};

use store::{LogRow, SpanRow, Store, Trace};

use crate::args::TraceArgs;
use crate::format::{clip, duration, one_line};

pub async fn run(args: TraceArgs) -> Result<(), String> {
    let id = trace_id(&args.trace_id)?;
    let store = Store::new(args.clickhouse.into_config()).map_err(|err| err.to_string())?;
    let trace = store.trace(&id).await.map_err(|err| err.to_string())?;
    if trace.spans.is_empty() && trace.logs.is_empty() {
        return Err(format!("no spans or log lines for trace {id}"));
    }
    print!("{}", format_trace(&id, &trace));
    Ok(())
}

/// Trace IDs are 16 bytes, written as 32 hex characters.
pub fn trace_id(text: &str) -> Result<String, String> {
    let id = text.trim().to_ascii_lowercase();
    if id.len() != 32 || !id.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(format!("trace id {text} must be 32 hex characters"));
    }
    Ok(id)
}

/// Spans as a tree, each followed by the log lines written inside it. Offsets are from
/// the first span or log line. Log lines that name no known span come last.
pub(crate) fn format_trace(id: &str, trace: &Trace) -> String {
    let start = trace
        .spans
        .iter()
        .map(|span| span.start_ns)
        .chain(trace.logs.iter().map(|log| log.ts_ns))
        .min()
        .unwrap_or_default();
    let end = trace
        .spans
        .iter()
        .map(|span| span.start_ns.saturating_add(span.duration_ns))
        .max()
        .unwrap_or(start);
    let failed = trace
        .spans
        .iter()
        .filter(|span| span.status == "error")
        .count();
    let mut out = Lines::new(start);
    out.raw(format!(
        "trace {id}  ·  {} spans  ·  {}  ·  {failed} failed\n",
        trace.spans.len(),
        duration(end - start)
    ));
    out.raw(format!(
        "{:>10}  {:>9}  {:<16}  {}",
        "OFFSET", "DURATION", "SERVICE", "SPAN"
    ));

    let ids: HashSet<&str> = trace
        .spans
        .iter()
        .map(|span| span.span_id.as_str())
        .collect();
    let mut children: HashMap<&str, Vec<&SpanRow>> = HashMap::new();
    let mut roots = Vec::new();
    for span in &trace.spans {
        if ids.contains(span.parent_span_id.as_str()) {
            children.entry(&span.parent_span_id).or_default().push(span);
        } else {
            roots.push(span);
        }
    }
    let mut logs: HashMap<&str, Vec<&LogRow>> = HashMap::new();
    let mut loose = Vec::new();
    for log in &trace.logs {
        if ids.contains(log.span_id.as_str()) {
            logs.entry(&log.span_id).or_default().push(log);
        } else {
            loose.push(log);
        }
    }

    // Walk with an explicit stack so a deep trace cannot overflow it. Spans whose
    // parents form a cycle are never reached from a root, so they are walked last.
    let mut seen: HashSet<&str> = HashSet::new();
    let leftovers = trace
        .spans
        .iter()
        .filter(|span| ids.contains(span.parent_span_id.as_str()));
    for root in roots.into_iter().chain(leftovers) {
        let mut stack = vec![(root, 0)];
        while let Some((span, depth)) = stack.pop() {
            if !seen.insert(span.span_id.as_str()) {
                continue;
            }
            out.span(span, depth);
            for log in logs.get(span.span_id.as_str()).into_iter().flatten() {
                out.log(log, depth + 1);
            }
            for child in children
                .get(span.span_id.as_str())
                .into_iter()
                .flatten()
                .rev()
            {
                stack.push((child, depth + 1));
            }
        }
    }
    for log in loose {
        out.log(log, 0);
    }
    out.finish()
}

struct Lines {
    start: i64,
    lines: Vec<String>,
}

impl Lines {
    fn new(start: i64) -> Self {
        Self {
            start,
            lines: Vec::new(),
        }
    }

    fn raw(&mut self, line: String) {
        self.lines.push(line);
    }

    fn span(&mut self, span: &SpanRow, depth: usize) {
        let failure = match (span.status.as_str(), span.status_message.is_empty()) {
            ("error", true) => "  ✗ error".to_string(),
            ("error", false) => format!("  ✗ {}", one_line(&span.status_message)),
            _ => String::new(),
        };
        self.lines.push(format!(
            "{:>10}  {:>9}  {:<16}  {}{}{failure}",
            self.offset(span.start_ns),
            duration(span.duration_ns),
            clip(&span.service, 16),
            "  ".repeat(depth),
            span.name,
        ));
    }

    fn log(&mut self, log: &LogRow, depth: usize) {
        self.lines.push(format!(
            "{:>10}  {:>9}  {:<16}  {}· {} {}",
            self.offset(log.ts_ns),
            "",
            clip(&log.service, 16),
            "  ".repeat(depth),
            log.severity,
            one_line(&log.body),
        ));
    }

    fn offset(&self, ts_ns: i64) -> String {
        format!("+{}", duration(ts_ns - self.start))
    }

    fn finish(mut self) -> String {
        self.lines.push(String::new());
        self.lines.join("\n")
    }
}
