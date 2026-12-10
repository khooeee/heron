//! OTLP ingest over HTTP and gRPC.

mod auth;
mod config;
mod grpc;
mod http;
mod ingest;
mod run;

pub use auth::authorize;
pub use config::{validate, ServeConfig};
pub use run::{run, run_until};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Config(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Listen(String),
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_traces;
