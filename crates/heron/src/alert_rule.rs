use std::time::Duration;

use store::{ComparisonQuery, Store};
use tokio::time::{interval, MissedTickBehavior};

use crate::duration::{nanos, now_ns, parse_duration};

const CADENCE: Duration = Duration::from_secs(60);
const RETENTION: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MIN_TURNS: u64 = 5;
const MIN_INCREASE_NS: i64 = 1_000_000_000;

pub struct AlertRule {
    service: String,
    window_ns: i64,
}

impl AlertRule {
    pub fn new(service: String, window: Option<&str>) -> Result<Self, String> {
        if service.trim().is_empty() {
            return Err("alert service must be non-empty".into());
        }
        let window = parse_duration(window.unwrap_or("30m"))?;
        if window < CADENCE || window.saturating_mul(2) > RETENTION {
            return Err("alert window must be between 1m and 84h".into());
        }
        Ok(Self {
            service,
            window_ns: nanos(window),
        })
    }

    pub async fn run(self, store: Store) {
        let mut ticks = interval(CADENCE);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let cadence_ns = nanos(CADENCE);
        let mut last_slot = None;
        let mut last_breach = None;
        loop {
            ticks.tick().await;
            let slot = now_ns().div_euclid(cadence_ns) * cadence_ns;
            if last_slot.is_some_and(|previous| previous >= slot) {
                continue;
            }
            last_slot = Some(slot);
            let sustained = last_breach == Some(slot - cadence_ns);
            last_breach = match self.evaluate(&store, slot, sustained).await {
                Ok(true) => Some(slot),
                Ok(false) => None,
                Err(err) => {
                    eprintln!("heron alert evaluator: {err}");
                    None
                }
            };
        }
    }

    async fn evaluate(
        &self,
        store: &Store,
        slot: i64,
        sustained: bool,
    ) -> Result<bool, store::Error> {
        let split = slot - self.window_ns;
        let query = ComparisonQuery {
            service: self.service.clone(),
            scan_start_ns: slot - nanos(RETENTION),
            baseline_start_ns: split - self.window_ns,
            split_ns: split,
            recent_end_ns: slot,
        };
        let latency = store.compare_turn_latency(&query).await?;
        let Some(breached) = breach(
            latency.baseline.turns,
            latency.baseline.p95_duration_ns,
            latency.recent.turns,
            latency.recent.p95_duration_ns,
        ) else {
            return Ok(false);
        };
        let latest = store.latest_alert_event(&self.service).await?;
        if latest.as_ref().is_some_and(|event| event.event_ns >= slot) {
            return Ok(false);
        }
        let active = latest.is_some_and(|event| event.is_open != 0);
        if active && !breached {
            store.record_alert(&self.service, slot, None).await?;
        } else if !active && breached && sustained {
            let snapshot = store.compare_windows(query).await?;
            // A delayed export may change the window while fetching the full snapshot.
            if breach(
                snapshot.baseline.stats.turns,
                snapshot.baseline.stats.p95_duration_ns,
                snapshot.recent.stats.turns,
                snapshot.recent.stats.p95_duration_ns,
            ) != Some(true)
            {
                return Ok(false);
            }
            store
                .record_alert(&self.service, slot, Some(&snapshot))
                .await?;
        }
        Ok(breached)
    }
}

fn breach(
    baseline_turns: u64,
    baseline: Option<i64>,
    recent_turns: u64,
    recent: Option<i64>,
) -> Option<bool> {
    if baseline_turns < MIN_TURNS || recent_turns < MIN_TURNS {
        return None;
    }
    let baseline = i128::from(baseline?);
    let recent = i128::from(recent?);
    Some(recent - baseline >= i128::from(MIN_INCREASE_NS) && 2 * recent >= 3 * baseline)
}
