mod alert_rule;
mod alerts;
mod args;
mod clickhouse_args;
mod duration;
mod format;
mod history;
mod logs;
mod mcp;
mod query;
mod serve;
mod trace;
mod traces;
mod web;

use std::process::ExitCode;

use args::{Cli, Command};
use clap::Parser;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Serve(args) => serve::run(args).await,
        Command::History(args) => history::run(args).await,
        Command::Traces(args) => traces::run(args).await,
        Command::Trace(args) => trace::run(args).await,
        Command::Logs(args) => logs::run(args).await,
        Command::Query(args) => query::run(args).await,
        Command::Mcp(args) => mcp::run(args).await,
        Command::Alerts(args) => alerts::run(args).await,
        Command::Web(args) => web::run(args).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("heron: {err}");
            ExitCode::FAILURE
        }
    }
}
