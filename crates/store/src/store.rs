use arrow::array::RecordBatch;

use crate::client::Http;
use crate::insert::{arrow_stream, INSERT};
use crate::{history, schema, ClickHouse, Error, HistoryQuery, HistoryRow};

/// Heron's metrics table in ClickHouse. Cheap to clone; clones share one connection pool.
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

    /// Creates the database and metrics table if they are missing.
    pub async fn migrate(&self) -> Result<(), Error> {
        schema::migrate(&self.http).await
    }

    /// Returns once ClickHouse has written the rows. ClickHouse batches small inserts
    /// from many senders itself (`async_insert`), so each export can be sent as it arrives.
    pub async fn append(&self, batch: RecordBatch) -> Result<(), Error> {
        if batch.num_rows() == 0 {
            return Ok(());
        }
        let body = arrow_stream(&batch)?;
        let params = [
            ("query", INSERT),
            ("async_insert", "1"),
            ("wait_for_async_insert", "1"),
        ];
        self.http.run(&params, body).await?;
        Ok(())
    }

    pub async fn history(&self, query: HistoryQuery) -> Result<Vec<HistoryRow>, Error> {
        history::history(&self.http, &query).await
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
