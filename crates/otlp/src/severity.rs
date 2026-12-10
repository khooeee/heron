/// OTLP severity numbers run 1–24 in six bands of four: TRACE, DEBUG, INFO, WARN, ERROR, FATAL.
/// Senders may set only the number or only the text, so each fills in the other.
pub fn severity(number: i32, text: &str) -> (u8, String) {
    let text = text.trim();
    let number = match u8::try_from(number) {
        Ok(n @ 1..=24) => n,
        _ => number_from_text(text),
    };
    let name = if text.is_empty() {
        band_name(number).to_string()
    } else {
        text.chars()
            .take(32)
            .collect::<String>()
            .to_ascii_uppercase()
    };
    (number, name)
}

fn number_from_text(text: &str) -> u8 {
    let upper = text.to_ascii_uppercase();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| upper.starts_with(prefix));
    if starts(&["TRACE"]) {
        1
    } else if starts(&["DEBUG"]) {
        5
    } else if starts(&["INFO", "NOTICE"]) {
        9
    } else if starts(&["WARN"]) {
        13
    } else if starts(&["ERR"]) {
        17
    } else if starts(&["FATAL", "CRIT", "ALERT", "EMERG", "PANIC"]) {
        21
    } else {
        0
    }
}

fn band_name(number: u8) -> &'static str {
    match number {
        1..=4 => "TRACE",
        5..=8 => "DEBUG",
        9..=12 => "INFO",
        13..=16 => "WARN",
        17..=20 => "ERROR",
        21..=24 => "FATAL",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::severity;

    #[test]
    fn number_or_text_fills_the_other() {
        assert_eq!(severity(17, ""), (17, "ERROR".into()));
        assert_eq!(severity(0, "warning"), (13, "WARNING".into()));
        assert_eq!(severity(10, "Info"), (10, "INFO".into()));
        assert_eq!(severity(0, ""), (0, String::new()));
    }
}
