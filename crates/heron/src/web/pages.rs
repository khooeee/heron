use std::fmt::Write;

use axum::response::Html;
use store::{Alert, Samples, Trace, Window, WindowComparison};

use crate::format::{duration, timestamp};
use crate::trace::{format_trace, trace_id};

pub(super) fn alerts(alerts: &[Alert]) -> Html<String> {
    let mut body = String::from("<h1>Latency alerts</h1>");
    if alerts.is_empty() {
        body.push_str("<section class=empty><h2>No alerts recorded</h2><p>Start the receiver with <code>heron serve --alert-service birdsong</code> to monitor Birdsong turns.</p></section>");
    } else {
        body.push_str("<div class=table-wrap><table><thead><tr><th>Service</th><th>Status</th><th>Baseline p95</th><th>Recent p95</th><th>Opened</th></tr></thead><tbody>");
        for alert in alerts {
            let _ = write!(body, "<tr><th scope=row><a href=\"/alerts/{}\">{}</a></th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&alert.id), escape(&alert.service), status(alert), duration(alert.baseline_p95_ns),
                duration(alert.recent_p95_ns), time(alert.opened_ns));
        }
        body.push_str("</tbody></table></div>");
    }
    page("Latency alerts", &body)
}

pub(super) fn alert(alert: &Alert, comparison: &WindowComparison) -> Html<String> {
    let mut body = format!(
        "<div class=heading><h1>{} latency alert</h1>{}</div><p class=muted>Opened {}",
        escape(&alert.service),
        status(alert),
        time(alert.opened_ns)
    );
    if let Some(recovered) = alert.resolved_ns {
        let _ = write!(body, " · Recovered {}", time(recovered));
    }
    body.push_str("</p><section><h2>Saved comparison</h2><div class=windows>");
    window_card(&mut body, "Baseline", &comparison.baseline);
    window_card(&mut body, "Recent", &comparison.recent);
    body.push_str("</div></section>");
    host_metrics(&mut body, comparison);
    tool_slowdowns(&mut body, comparison);
    page("Latency alert", &body)
}

fn window_card(body: &mut String, name: &str, window: &Window) {
    let error_rate = window.stats.error_rate.map_or_else(|| "—".into(), percent);
    let _ = write!(body, "<article><h3>{name}</h3><p class=muted>{} to {}</p><dl><div><dt>p95 turn duration</dt><dd>{}</dd></div><div><dt>Completed turns</dt><dd>{}</dd></div><div><dt>Failed turns</dt><dd>{error_rate}</dd></div></dl>",
        time(window.start_ns), time(window.end_ns), optional_duration(window.stats.p95_duration_ns), window.stats.turns);
    if let Some(id) = &window.stats.slowest_trace_id {
        if let Ok(id) = trace_id(id) {
            let _ = write!(
                body,
                "<a href=\"/traces/{id}\">Open slowest trace <span aria-hidden=true>→</span></a>"
            );
        }
    }
    body.push_str("</article>");
}

fn host_metrics(body: &mut String, comparison: &WindowComparison) {
    body.push_str("<section><h2>Host metrics</h2>");
    if comparison.hosts().is_empty() {
        body.push_str("<p class=muted>No turns had a recorded host.</p></section>");
        return;
    }
    body.push_str("<div class=table-wrap><table><thead><tr><th>Host</th><th>Window</th><th>Turns</th><th>Turn p95</th><th>CPU busy</th><th>Memory used</th></tr></thead>");
    for host in comparison.hosts() {
        let _ = write!(
            body,
            "<tbody><tr><th rowspan=2 scope=rowgroup>{}</th>",
            escape(&host.host)
        );
        for (name, window) in [("Baseline", &host.baseline), ("Recent", &host.recent)] {
            if name == "Recent" {
                body.push_str("<tr>");
            }
            let _ = write!(
                body,
                "<th scope=row>{name}</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                window.turns,
                optional_duration(window.p95_duration_ns),
                sample_cell(&window.cpu_busy, percent),
                sample_cell(&window.memory_used_bytes, gib)
            );
        }
        body.push_str("</tbody>");
    }
    body.push_str("</table></div>");
    if comparison.hosts_truncated() {
        body.push_str("<p class=muted>Showing the ten hosts with the most completed turns.</p>");
    }
    body.push_str("</section>");
}

fn tool_slowdowns(body: &mut String, comparison: &WindowComparison) {
    if comparison.tool_slowdowns.is_empty() {
        return;
    }
    body.push_str("<section><h2>Tool slowdowns</h2><div class=table-wrap><table><thead><tr><th>Tool</th><th>Baseline p95</th><th>Recent p95</th><th>Example</th></tr></thead><tbody>");
    for tool in &comparison.tool_slowdowns {
        let link = trace_id(&tool.slowest_recent_trace_id).map_or_else(
            |_| "—".into(),
            |id| format!("<a href=\"/traces/{id}\">Open trace</a>"),
        );
        let _ = write!(body, "<tr><th scope=row>{}</th><td>{} <span class=muted>({} calls)</span></td><td>{} <span class=muted>({} calls)</span></td><td>{link}</td></tr>",
            escape(&tool.tool), duration(tool.baseline_p95_ns), tool.baseline_calls, duration(tool.recent_p95_ns), tool.recent_calls);
    }
    body.push_str("</tbody></table></div></section>");
}

fn sample_cell(samples: &Samples, format: fn(f64) -> String) -> String {
    let gap = duration(samples.max_gap_ns);
    match (samples.average, samples.peak) {
        (Some(avg), Some(peak)) => format!(
            "{} avg · {} peak<span class=coverage>{} samples · max gap {gap}</span>",
            format(avg),
            format(peak),
            samples.samples
        ),
        _ => format!("<span class=muted>No samples</span><span class=coverage>Gap {gap}</span>"),
    }
}

pub(super) fn trace(id: &str, trace: &Trace, truncated: bool) -> Html<String> {
    let summary = if truncated {
        "Showing up to 100 spans and 30 recent logs."
    } else {
        ""
    };
    let body = format!(
        "<h1>Trace</h1><p><code>{}</code></p><p class=muted>{summary}</p><pre tabindex=0>{}</pre>",
        escape(id),
        escape(&format_trace(id, trace))
    );
    page("Trace", &body)
}

pub(super) fn message(title: &str, detail: &str) -> Html<String> {
    page(
        title,
        &format!("<h1>{}</h1><p>{}</p>", escape(title), escape(detail)),
    )
}

fn status(alert: &Alert) -> &'static str {
    if alert.resolved_ns.is_some() {
        "<span class=\"status recovered\">Recovered</span>"
    } else {
        "<span class=\"status active\">Active</span>"
    }
}

fn optional_duration(value: Option<i64>) -> String {
    value.map_or_else(|| "—".into(), duration)
}

fn percent(value: f64) -> String {
    format!("{:.1}%", value * 100.0)
}

fn gib(bytes: f64) -> String {
    format!("{:.2} GiB", bytes / 1_073_741_824.0)
}

fn time(ns: i64) -> String {
    let iso = timestamp(ns);
    format!(
        "<time datetime=\"{iso}\">{} UTC</time>",
        iso.trim_end_matches('Z').replace('T', " ")
    )
}

fn page(title: &str, body: &str) -> Html<String> {
    Html(format!("<!doctype html><html lang=en><head><meta charset=utf-8><meta name=viewport content=\"width=device-width, initial-scale=1\"><title>{} · Heron</title><link rel=stylesheet href=/style.css></head><body><header><nav aria-label=\"Main navigation\"><a class=brand href=/ aria-label=\"Heron alerts\">Heron</a><a href=/>Alerts</a></nav></header><main>{body}</main></body></html>", escape(title)))
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            '\n' | '\t' => escaped.push(ch),
            ch if ch.is_control() => escaped.push('\u{fffd}'),
            ch => escaped.push(ch),
        }
    }
    escaped
}
