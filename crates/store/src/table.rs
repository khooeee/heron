/// Heron's ClickHouse tables, one per OpenTelemetry signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    Metrics,
    Spans,
    Logs,
}

impl Table {
    pub fn name(self) -> &'static str {
        match self {
            Table::Metrics => "metrics",
            Table::Spans => "spans",
            Table::Logs => "logs",
        }
    }

    pub(crate) fn insert_sql(self) -> &'static str {
        match self {
            Table::Metrics => "INSERT INTO metrics FORMAT ArrowStream",
            Table::Spans => "INSERT INTO spans FORMAT ArrowStream",
            Table::Logs => "INSERT INTO logs FORMAT ArrowStream",
        }
    }
}
