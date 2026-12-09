mod args;
mod duration;
mod history;

use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use args::{listen_addr, token, Cli, Command};
use clap::Parser;
use duration::parse_duration;
use serve::ServeConfig;
use store::{HistoryQuery, Store};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("heron: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    match Cli::parse().command {
        Command::Serve(args) => {
            let clickhouse = args.clickhouse.into_config();
            let target = format!("{} database {}", clickhouse.url, clickhouse.database);
            let store = Store::new(clickhouse).map_err(|err| err.to_string())?;
            store.migrate().await.map_err(|err| err.to_string())?;
            let config = ServeConfig {
                http: listen_addr(&args.listen, args.http_port)?,
                grpc: listen_addr(&args.listen, args.grpc_port)?,
                token: token(args.token),
                tls_cert: args.tls_cert,
                tls_key: args.tls_key,
            };
            eprintln!("heron clickhouse {target}");
            serve::run(config, store)
                .await
                .map_err(|err| err.to_string())
        }
        Command::History(args) => {
            let store = Store::new(args.clickhouse.into_config()).map_err(|err| err.to_string())?;
            let since = parse_duration(&args.since)?;
            let rows = store
                .history(HistoryQuery {
                    since_ns: now_ns()
                        .saturating_sub(i64::try_from(since.as_nanos()).unwrap_or(i64::MAX)),
                    host: args.host.filter(|host| !host.is_empty()),
                    limit: args.limit,
                })
                .await
                .map_err(|err| err.to_string())?;
            print!("{}", history::format_rows(&rows));
            Ok(())
        }
        Command::Query(args) => {
            let store = Store::new(args.clickhouse.into_config()).map_err(|err| err.to_string())?;
            let output = store.sql(&args.sql).await.map_err(|err| err.to_string())?;
            if output.is_empty() {
                println!("(no rows)");
            }
            print!("{output}");
            Ok(())
        }
    }
}

fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
