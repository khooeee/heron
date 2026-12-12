use serve::ServeConfig;
use store::Store;

use crate::alert_rule::AlertRule;
use crate::args::{listen_addr, token, ServeArgs};

pub async fn run(args: ServeArgs) -> Result<(), String> {
    let rule = args
        .alert_service
        .map(|service| AlertRule::new(service, args.alert_window.as_deref()))
        .transpose()?;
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
    serve::validate(&config).map_err(|err| err.to_string())?;
    let worker = rule.map(|rule| tokio::spawn(rule.run(store.clone())));
    let result = serve::run(config, store).await;
    if let Some(worker) = worker {
        worker.abort();
    }
    result.map_err(|err| err.to_string())
}
