use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::clickhouse_args::ClickHouseArgs;

#[derive(Debug, Parser)]
#[command(
    name = "heron",
    about = "Store OpenTelemetry metrics, traces, and logs in ClickHouse and show them"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Receive metrics, traces, and logs over OTLP and store them.
    Serve(ServeArgs),
    /// Show CPU and memory history by host.
    History(HistoryArgs),
    /// List recent requests, newest first.
    Traces(TracesArgs),
    /// Show one request's spans as a tree, with the log lines written inside each.
    Trace(TraceArgs),
    /// Show recent log lines, oldest first.
    Logs(LogsArgs),
    /// Run one read-only ClickHouse statement.
    Query(QueryArgs),
    /// Serve read-only agent investigation tools over MCP stdio.
    Mcp(ClickHouseArgs),
    /// Show latency alerts, newest first.
    Alerts(AlertsArgs),
    /// Serve the read-only alert and trace dashboard on loopback.
    Web(WebArgs),
}

#[derive(Debug, clap::Args)]
pub struct ServeArgs {
    #[command(flatten)]
    pub clickhouse: ClickHouseArgs,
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
    /// Evaluate a p95 latency alert for this service, such as birdsong.
    #[arg(long, env = "HERON_ALERT_SERVICE")]
    pub alert_service: Option<String>,
    /// Length of each comparison window. Defaults to 30m.
    #[arg(long, requires = "alert_service")]
    pub alert_window: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct AlertsArgs {
    #[command(flatten)]
    pub clickhouse: ClickHouseArgs,
    #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u16).range(1..=200))]
    pub limit: u16,
}

#[derive(Debug, clap::Args)]
pub struct WebArgs {
    #[command(flatten)]
    pub clickhouse: ClickHouseArgs,
    /// HTTP port on 127.0.0.1.
    #[arg(long, default_value_t = 8080)]
    pub port: u16,
}

#[derive(Debug, clap::Args)]
pub struct HistoryArgs {
    #[command(flatten)]
    pub clickhouse: ClickHouseArgs,
    #[arg(long)]
    pub host: Option<String>,
    /// How far back to read. Examples: 15m, 1h, 7d.
    #[arg(long, default_value = "1h")]
    pub since: String,
    #[arg(long, default_value_t = 100)]
    pub limit: usize,
}

#[derive(Debug, clap::Args)]
pub struct TracesArgs {
    #[command(flatten)]
    pub clickhouse: ClickHouseArgs,
    /// How far back to look. Examples: 15m, 1h, 7d.
    #[arg(long, default_value = "1h")]
    pub since: String,
    /// Only requests with a span from this service.
    #[arg(long)]
    pub service: Option<String>,
    /// Only requests with a failed span.
    #[arg(long)]
    pub errors: bool,
    /// Only requests at least this long. Examples: 250ms, 2s.
    #[arg(long)]
    pub min_duration: Option<String>,
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

#[derive(Debug, clap::Args)]
pub struct TraceArgs {
    #[command(flatten)]
    pub clickhouse: ClickHouseArgs,
    /// The trace ID from `heron traces` or `heron logs`: 32 hex characters.
    pub trace_id: String,
}

#[derive(Debug, clap::Args)]
pub struct LogsArgs {
    #[command(flatten)]
    pub clickhouse: ClickHouseArgs,
    /// How far back to look. Examples: 15m, 1h, 7d.
    #[arg(long, default_value = "1h")]
    pub since: String,
    #[arg(long)]
    pub service: Option<String>,
    /// Lowest severity to show: trace, debug, info, warn, error, or fatal.
    #[arg(long)]
    pub severity: Option<String>,
    /// Only lines whose body contains this text, ignoring case.
    #[arg(long)]
    pub grep: Option<String>,
    /// Only lines written inside this trace.
    #[arg(long)]
    pub trace: Option<String>,
    #[arg(long, default_value_t = 100)]
    pub limit: usize,
}

#[derive(Debug, clap::Args)]
pub struct QueryArgs {
    #[command(flatten)]
    pub clickhouse: ClickHouseArgs,
    /// One read-only ClickHouse statement against the metrics, spans, and logs tables.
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
