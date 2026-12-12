use std::time::{Duration, SystemTime, UNIX_EPOCH};

const UNITS: &str = "ms, s, m, h, or d";

pub fn parse_duration(text: &str) -> Result<Duration, String> {
    let text = text.trim();
    let split = text
        .find(|ch: char| !ch.is_ascii_digit())
        .ok_or_else(|| format!("duration {text} needs a unit: {UNITS}"))?;
    let (number, unit) = text.split_at(split);
    let value: u64 = number
        .parse()
        .map_err(|_| format!("duration {text} is not a number"))?;
    let duration = match unit {
        "ms" => Duration::from_millis(value),
        "s" => Duration::from_secs(value),
        "m" => Duration::from_secs(value.saturating_mul(60)),
        "h" => Duration::from_secs(value.saturating_mul(60 * 60)),
        "d" => Duration::from_secs(value.saturating_mul(24 * 60 * 60)),
        _ => return Err(format!("duration {text} needs a unit: {UNITS}")),
    };
    if duration.is_zero() {
        return Err("duration must be non-zero".into());
    }
    Ok(duration)
}

/// The Unix time in nanoseconds that is `window` (for example `1h`) before now.
pub fn since_ns(window: &str) -> Result<i64, String> {
    let window = nanos(parse_duration(window)?);
    Ok(now_ns().saturating_sub(window))
}

pub fn nanos(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}

pub fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(nanos)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_units() {
        assert_eq!(parse_duration("250ms").unwrap(), Duration::from_millis(250));
        assert_eq!(parse_duration("30s").unwrap(), Duration::from_secs(30));
        assert_eq!(parse_duration("2h").unwrap(), Duration::from_secs(7200));
        assert_eq!(
            parse_duration("7d").unwrap(),
            Duration::from_secs(7 * 24 * 60 * 60)
        );
        assert!(parse_duration("0s").is_err());
        assert!(parse_duration("15").is_err());
    }
}
