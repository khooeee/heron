//! Telemetry storage in ClickHouse: the schema, Arrow inserts, and queries.

mod client;
mod config;
mod error;
mod history;
mod insert;
mod logs;
mod rows;
mod schema;
mod store;
mod table;
mod trace;
mod traces;

pub use config::ClickHouse;
pub use error::Error;
pub use history::{HistoryQuery, HistoryRow};
pub use logs::{LogRow, LogsQuery};
pub use store::Store;
pub use table::Table;
pub use trace::{SpanRow, Trace};
pub use traces::{TraceSummary, TracesQuery};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_traces;
