use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Message(String),
    /// ClickHouse could not be reached or is overloaded. The sender should retry.
    #[error("clickhouse is unavailable: {0}")]
    Unavailable(String),
    /// ClickHouse rejected the request. Retrying will not help.
    #[error("clickhouse: {0}")]
    ClickHouse(String),
    #[error(transparent)]
    Arrow(#[from] arrow::error::ArrowError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}
