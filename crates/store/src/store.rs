use arrow::array::RecordBatch;

use crate::client::Http;
use crate::comparison::{compare, latency};
use crate::insert::arrow_stream;
use crate::logs::{logs, LogRow, LogsQuery};
use crate::trace::{trace, Trace, MAX_LOGS, MAX_SPANS};
use crate::traces::{traces, TraceSummary, TracesQuery};
use crate::{
    alerts, history, schema, Alert, AlertEvent, ClickHouse, ComparisonQuery, Error, HistoryQuery,
    HistoryRow, LatencyComparison, Table, WindowComparison,
};

/// Heron's tables in ClickHouse. Cheap to clone; clones share one connection pool.
#[derive(Clone)]
pub struct Store {
    http: Http,
}

impl Store {
    /// Builds the client. Does not contact ClickHouse.
    pub fn new(config: ClickHouse) -> Result<Self, Error> {
        Ok(Self {
            http: Http::new(config)?,
        })
    }

    /// Creates the database and tables if they are missing.
    pub async fn migrate(&self) -> Result<(), Error> {
        schema::migrate(&self.http).await
    }

    /// Returns once ClickHouse has written the rows. ClickHouse batches small inserts
    /// from many senders itself (`async_insert`), so each export can be sent as it arrives.
    pub async fn append(&self, table: Table, batch: RecordBatch) -> Result<(), Error> {
        if batch.num_rows() == 0 {
            return Ok(());
        }
        let body = arrow_stream(&batch)?;
        let params = [
            ("query", table.insert_sql()),
            ("async_insert", "1"),
            ("wait_for_async_insert", "1"),
        ];
        self.http.run(&params, body).await?;
        Ok(())
    }

    pub async fn history(&self, query: HistoryQuery) -> Result<Vec<HistoryRow>, Error> {
        history::history(&self.http, &query).await
    }

    /// Requests in the window, newest first.
    pub async fn traces(&self, query: TracesQuery) -> Result<Vec<TraceSummary>, Error> {
        traces(&self.http, &query).await
    }

    /// Compare completed turns and tool calls across two adjacent windows.
    pub async fn compare_windows(&self, query: ComparisonQuery) -> Result<WindowComparison, Error> {
        compare(&self.http, query).await
    }

    /// Only read root-span counts and latency for periodic alert evaluation.
    pub async fn compare_turn_latency(
        &self,
        query: &ComparisonQuery,
    ) -> Result<LatencyComparison, Error> {
        latency(&self.http, query).await
    }

    pub async fn alerts(&self, limit: usize) -> Result<Vec<Alert>, Error> {
        alerts::list(&self.http, limit).await
    }

    pub async fn alert(&self, id: &str) -> Result<Option<(Alert, WindowComparison)>, Error> {
        alerts::detail(&self.http, id).await
    }

    pub async fn latest_alert_event(&self, service: &str) -> Result<Option<AlertEvent>, Error> {
        alerts::latest(&self.http, service).await
    }

    /// A saved comparison opens an episode. An empty event marks recovery.
    pub async fn record_alert(
        &self,
        service: &str,
        event_ns: i64,
        comparison: Option<&WindowComparison>,
    ) -> Result<(), Error> {
        alerts::record(&self.http, service, event_ns, comparison).await
    }

    /// One request's spans and the log lines written inside it. `trace_id` is hex.
    pub async fn trace(&self, trace_id: &str) -> Result<Trace, Error> {
        self.trace_with_limits(trace_id, MAX_SPANS, MAX_LOGS).await
    }

    /// Read at most the given number of spans and most recent logs for a trace.
    pub async fn trace_with_limits(
        &self,
        trace_id: &str,
        span_limit: usize,
        log_limit: usize,
    ) -> Result<Trace, Error> {
        trace(
            &self.http,
            &trace_id.to_ascii_lowercase(),
            span_limit,
            log_limit,
        )
        .await
    }

    /// The most recent matching log lines, oldest first.
    pub async fn logs(&self, query: LogsQuery) -> Result<Vec<LogRow>, Error> {
        logs(&self.http, &query).await
    }

    /// Runs one read-only statement and returns ClickHouse's text output.
    /// Without a `FORMAT` clause, results print as a compact table.
    pub async fn sql(&self, statement: &str) -> Result<String, Error> {
        let params = [
            ("readonly", "2"),
            ("default_format", "PrettyCompactMonoBlock"),
        ];
        let body = self.http.run(&params, statement.to_string()).await?;
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}
