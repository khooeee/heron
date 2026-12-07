use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "heron",
    about = "Store OpenTelemetry host metrics and show them by machine"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Receive metrics and store them.
    Serve(ServeArgs),
    /// Show CPU and memory history by host.
    History(HistoryArgs),
    /// Run one SQL statement against stored metrics.
    Query(QueryArgs),
}

#[derive(Debug, clap::Args)]
pub struct ServeArgs {
    /// Directory for the write-ahead log and Parquet files.
    #[arg(long, default_value = "heron-data")]
    pub data: PathBuf,
    /// Address to bind. Loopback needs no token. Any other address needs a token and TLS.
    #[arg(long, default_value = "127.0.0.1")]
    pub listen: String,
    #[arg(long, default_value_t = 4318)]
    pub http_port: u16,
    #[arg(long, default_value_t = 4317)]
    pub grpc_port: u16,
    /// Bearer token. Defaults to the HERON_TOKEN environment variable.
    #[arg(long)]
    pub token: Option<String>,
    #[arg(long)]
    pub tls_cert: Option<PathBuf>,
    #[arg(long)]
    pub tls_key: Option<PathBuf>,
    /// How long to keep hour files. Examples: 30s, 15m, 1h, 7d.
    #[arg(long, default_value = "7d")]
    pub retain: String,
    /// Flush the write-ahead log on this interval.
    #[arg(long, default_value = "60s")]
    pub flush: String,
    /// Cap on unflushed data, in megabytes.
    #[arg(long, default_value_t = 32)]
    pub buffer_mb: usize,
}

#[derive(Debug, clap::Args)]
pub struct HistoryArgs {
    #[arg(long, default_value = "heron-data")]
    pub data: PathBuf,
    #[arg(long)]
    pub host: Option<String>,
    /// How far back to read. Examples: 15m, 1h, 7d.
    #[arg(long, default_value = "1h")]
    pub since: String,
    #[arg(long, default_value_t = 100)]
    pub limit: usize,
}

#[derive(Debug, clap::Args)]
pub struct QueryArgs {
    #[arg(long, default_value = "heron-data")]
    pub data: PathBuf,
    #[arg(long)]
    pub sql: String,
}

pub fn listen_addr(ip: &str, port: u16) -> Result<SocketAddr, String> {
    let ip: IpAddr = ip
        .parse()
        .map_err(|_| format!("listen address {ip} must be an IP, for example 127.0.0.1"))?;
    Ok(SocketAddr::new(ip, port))
}

pub fn token(flag: Option<String>) -> Option<String> {
    flag.or_else(|| std::env::var("HERON_TOKEN").ok())
        .filter(|token| !token.is_empty())
}
