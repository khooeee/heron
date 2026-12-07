mod args;
mod duration;
mod history;

use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use args::{listen_addr, token, Cli, Command};
use clap::Parser;
use duration::parse_duration;
use serve::ServeConfig;
use store::{HistoryQuery, Options, Store};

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
            let store = Store::open(
                &args.data,
                Options {
                    retain: parse_duration(&args.retain)?,
                    max_buffer_bytes: args.buffer_mb.saturating_mul(1024 * 1024).max(1024 * 1024),
                },
            )
            .map_err(|err| err.to_string())?;
            let config = ServeConfig {
                http: listen_addr(&args.listen, args.http_port)?,
                grpc: listen_addr(&args.listen, args.grpc_port)?,
                token: token(args.token),
                tls_cert: args.tls_cert,
                tls_key: args.tls_key,
                flush_every: parse_duration(&args.flush)?,
            };
            eprintln!("heron data {}", args.data.display());
            serve::run(config, store)
                .await
                .map_err(|err| err.to_string())
        }
        Command::History(args) => {
            let store = Store::open_read(&args.data).map_err(|err| err.to_string())?;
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
            let store = Store::open_read(&args.data).map_err(|err| err.to_string())?;
            let batches = store.sql(&args.sql).await.map_err(|err| err.to_string())?;
            if batches.is_empty() {
                println!("(no rows)");
            }
            for batch in batches {
                println!("{batch:?}");
            }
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
