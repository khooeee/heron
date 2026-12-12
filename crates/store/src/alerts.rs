use serde::{Deserialize, Serialize};

use crate::client::Http;
use crate::rows::{json_rows, JSON_ROWS};
use crate::{Error, WindowComparison};

#[derive(Deserialize)]
pub struct Alert {
    pub id: String,
    pub service: String,
    pub opened_ns: i64,
    pub resolved_ns: Option<i64>,
    pub baseline_p95_ns: i64,
    pub recent_p95_ns: i64,
}

#[derive(Deserialize)]
pub struct AlertEvent {
    pub event_ns: i64,
    pub is_open: u8,
}

// Merge duplicate writes in a slot, then collapse consecutive events of the same
// kind so retries and overlapping evaluations still yield one alert per episode.
const EPISODES: &str = "WITH
    slots AS (
        SELECT service, event_ns, max(is_open) AS opened, max(comparison) AS snapshot
        FROM alert_events
        GROUP BY service, event_ns
    ),
    edges AS (
        SELECT *, lagInFrame(opened, 1, toUInt8(0)) OVER (
            PARTITION BY service ORDER BY event_ns ROWS BETWEEN 1 PRECEDING AND CURRENT ROW
        ) AS previous
        FROM slots
    ),
    episodes AS (
        SELECT *, leadInFrame(event_ns, 1, toInt64(0)) OVER (
            PARTITION BY service ORDER BY event_ns ROWS BETWEEN CURRENT ROW AND 1 FOLLOWING
        ) AS next_ns
        FROM edges WHERE opened != previous
    )
    SELECT concat(lower(hex(service)), '-', toString(event_ns)) AS id,
           service, event_ns AS opened_ns, nullIf(next_ns, 0) AS resolved_ns,
           JSONExtract(snapshot, 'baseline', 'p95_duration_ns', 'Int64') AS baseline_p95_ns,
           JSONExtract(snapshot, 'recent', 'p95_duration_ns', 'Int64') AS recent_p95_ns";

pub async fn list(http: &Http, limit: usize) -> Result<Vec<Alert>, Error> {
    let limit = limit.clamp(1, 200);
    let sql = format!(
        "{EPISODES}\nFROM episodes WHERE opened = 1\nORDER BY opened_ns DESC, id\nLIMIT {limit}\nFORMAT JSONEachRow"
    );
    let body = http.run(&[JSON_ROWS], sql).await?;
    json_rows(&body)
}

pub async fn detail(http: &Http, id: &str) -> Result<Option<(Alert, WindowComparison)>, Error> {
    #[derive(Deserialize)]
    struct Saved {
        #[serde(flatten)]
        alert: Alert,
        snapshot: String,
    }

    let sql = format!(
        "{EPISODES}, snapshot\nFROM episodes WHERE opened = 1 AND id = {{id:String}}\nLIMIT 1\nFORMAT JSONEachRow"
    );
    let body = http.run(&[("param_id", id), JSON_ROWS], sql).await?;
    json_rows::<Saved>(&body)?
        .into_iter()
        .next()
        .map(|saved| Ok((saved.alert, serde_json::from_str(&saved.snapshot)?)))
        .transpose()
}

pub async fn latest(http: &Http, service: &str) -> Result<Option<AlertEvent>, Error> {
    let sql = "SELECT event_ns, is_open FROM alert_events
               WHERE service = {service:String}
               ORDER BY event_ns DESC, is_open DESC LIMIT 1 FORMAT JSONEachRow";
    let body = http
        .run(&[("param_service", service), JSON_ROWS], sql)
        .await?;
    Ok(json_rows::<AlertEvent>(&body)?.into_iter().next())
}

pub async fn record(
    http: &Http,
    service: &str,
    event_ns: i64,
    comparison: Option<&WindowComparison>,
) -> Result<(), Error> {
    #[derive(Serialize)]
    struct Row<'a> {
        service: &'a str,
        event_ns: i64,
        is_open: u8,
        comparison: String,
    }

    let row = Row {
        service,
        event_ns,
        is_open: u8::from(comparison.is_some()),
        comparison: comparison
            .map(serde_json::to_string)
            .transpose()?
            .unwrap_or_default(),
    };
    let sql =
        "INSERT INTO alert_events (service, event_ns, is_open, comparison) FORMAT JSONEachRow";
    http.run(&[], format!("{sql}\n{}", serde_json::to_string(&row)?))
        .await?;
    Ok(())
}
