//! Host-metric storage in ClickHouse: the schema, Arrow inserts, and queries.

mod client;
mod config;
mod error;
mod history;
mod insert;
mod schema;
mod store;

pub use config::ClickHouse;
pub use error::Error;
pub use history::{HistoryQuery, HistoryRow};
pub use store::Store;

#[cfg(test)]
mod tests;
