use store::Store;

use crate::args::AlertsArgs;
use crate::format::{clock, duration, one_line};

pub async fn run(args: AlertsArgs) -> Result<(), String> {
    let store = Store::new(args.clickhouse.into_config()).map_err(|err| err.to_string())?;
    let alerts = store
        .alerts(usize::from(args.limit))
        .await
        .map_err(|err| err.to_string())?;
    if alerts.is_empty() {
        println!("no latency alerts");
        return Ok(());
    }
    println!(
        "{:<18}  {:<18}  {:<14}  {:>10}  {:>10}  ALERT ID",
        "OPENED (UTC)", "RECOVERED (UTC)", "SERVICE", "BASE P95", "RECENT P95"
    );
    for alert in alerts {
        let recovered = alert.resolved_ns.map_or_else(|| "active".into(), clock);
        println!(
            "{:<18}  {:<18}  {:<14}  {:>10}  {:>10}  {}",
            clock(alert.opened_ns),
            recovered,
            one_line(&alert.service),
            duration(alert.baseline_p95_ns),
            duration(alert.recent_p95_ns),
            alert.id
        );
    }
    Ok(())
}
