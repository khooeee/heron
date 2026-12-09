use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use store::ClickHouse;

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
pub struct QueryArgs {
    #[command(flatten)]
    pub clickhouse: ClickHouseArgs,
    /// One read-only ClickHouse statement. Tables live in the --clickhouse-database.
    #[arg(long)]
    pub sql: String,
}

/// Where metrics are stored. Each flag can also come from its environment variable.
#[derive(Debug, clap::Args)]
pub struct ClickHouseArgs {
    /// ClickHouse HTTP endpoint.
    #[arg(
        long = "clickhouse-url",
        env = "HERON_CLICKHOUSE_URL",
        default_value = "http://localhost:8123"
    )]
    pub url: String,
    #[arg(
        long = "clickhouse-user",
        env = "HERON_CLICKHOUSE_USER",
        default_value = "default"
    )]
    pub user: String,
    /// Prefer the environment variable; flags show up in the process list.
    #[arg(
        long = "clickhouse-password",
        env = "HERON_CLICKHOUSE_PASSWORD",
        default_value = "",
        hide_env_values = true
    )]
    pub password: String,
    /// Created on `heron serve` if it does not exist.
    #[arg(
        long = "clickhouse-database",
        env = "HERON_CLICKHOUSE_DATABASE",
        default_value = "heron"
    )]
    pub database: String,
}

impl ClickHouseArgs {
    pub fn into_config(self) -> ClickHouse {
        ClickHouse {
            url: self.url,
            user: self.user,
            password: self.password,
            database: self.database,
        }
    }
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
