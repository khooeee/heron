use store::ClickHouse;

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
