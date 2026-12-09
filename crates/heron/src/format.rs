use chrono::{TimeZone, Utc};

/// `2026-12-09T05:03:12Z`.
pub fn timestamp(ts_ns: i64) -> String {
    utc(ts_ns, "%Y-%m-%dT%H:%M:%SZ")
}

/// `12-09 05:03:12.020`, in UTC, for lists where milliseconds matter.
pub fn clock(ts_ns: i64) -> String {
    utc(ts_ns, "%m-%d %H:%M:%S%.3f")
}

fn utc(ts_ns: i64, pattern: &str) -> String {
    let seconds = ts_ns.div_euclid(1_000_000_000);
    let nanos = ts_ns.rem_euclid(1_000_000_000) as u32;
    Utc.timestamp_opt(seconds, nanos)
        .single()
        .map(|time| time.format(pattern).to_string())
        .unwrap_or_else(|| ts_ns.to_string())
}

/// `850µs`, `12.3ms`, `4.20s`, `3m05s`.
pub fn duration(ns: i64) -> String {
    let ns = ns.max(0) as f64;
    if ns < 1e6 {
        format!("{:.0}µs", ns / 1e3)
    } else if ns < 1e9 {
        format!("{:.1}ms", ns / 1e6)
    } else if ns < 60e9 {
        format!("{:.2}s", ns / 1e9)
    } else {
        let seconds = (ns / 1e9) as u64;
        format!("{}m{:02}s", seconds / 60, seconds % 60)
    }
}

/// Cuts `text` to `width` characters, marking the cut with `…`.
pub fn clip(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let kept: String = text.chars().take(width.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// One line per log body, so a multi-line message does not break the table.
pub fn one_line(text: &str) -> String {
    text.trim_end().replace('\n', " ⏎ ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_pick_a_readable_unit() {
        assert_eq!(duration(850_000), "850µs");
        assert_eq!(duration(12_300_000), "12.3ms");
        assert_eq!(duration(4_200_000_000), "4.20s");
        assert_eq!(duration(185_000_000_000), "3m05s");
    }

    #[test]
    fn clip_counts_characters() {
        assert_eq!(clip("héllo", 5), "héllo");
        assert_eq!(clip("héllo world", 5), "héll…");
    }
}
