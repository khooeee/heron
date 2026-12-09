use std::error::Error as _;
use std::time::Duration;

use reqwest::{Body, Client, RequestBuilder, StatusCode};

use crate::{ClickHouse, Error};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// ClickHouse exception codes that clear up on their own: timeouts, network
/// errors, too many queries, memory limits, and too many parts.
const RETRYABLE_CODES: &[&str] = &["159", "202", "209", "210", "241", "252"];

/// ClickHouse's HTTP interface. Each call is one statement.
#[derive(Clone)]
pub struct Http {
    client: Client,
    config: ClickHouse,
}

impl Http {
    pub fn new(config: ClickHouse) -> Result<Self, Error> {
        config.validate()?;
        let client = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|err| Error::Message(chain(&err)))?;
        Ok(Self { client, config })
    }

    pub fn database(&self) -> &str {
        &self.config.database
    }

    /// Runs a statement with Heron's database as the default.
    pub async fn run(
        &self,
        params: &[(&str, &str)],
        body: impl Into<Body>,
    ) -> Result<Vec<u8>, Error> {
        let request = self
            .request(params, body)
            .query(&[("database", self.config.database.as_str())]);
        self.send(request).await
    }

    /// Runs a statement without selecting a database, for creating it.
    pub async fn run_on_server(&self, body: impl Into<Body>) -> Result<Vec<u8>, Error> {
        self.send(self.request(&[], body)).await
    }

    fn request(&self, params: &[(&str, &str)], body: impl Into<Body>) -> RequestBuilder {
        self.client
            .post(&self.config.url)
            .header("X-ClickHouse-User", &self.config.user)
            .header("X-ClickHouse-Key", &self.config.password)
            // Buffer the result so a failure mid-query still returns an error status.
            .query(&[("wait_end_of_query", "1")])
            .query(params)
            .body(body)
    }

    async fn send(&self, request: RequestBuilder) -> Result<Vec<u8>, Error> {
        let response = request.send().await.map_err(|err| self.unreachable(&err))?;
        let status = response.status();
        let code = response
            .headers()
            .get("X-ClickHouse-Exception-Code")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response
            .bytes()
            .await
            .map_err(|err| self.unreachable(&err))?;
        if status.is_success() {
            return Ok(bytes.to_vec());
        }
        let message = String::from_utf8_lossy(&bytes).trim().to_string();
        if retryable(status, code.as_deref()) {
            Err(Error::Unavailable(message))
        } else {
            Err(Error::ClickHouse(message))
        }
    }

    fn unreachable(&self, err: &reqwest::Error) -> Error {
        Error::Unavailable(format!("{}: {}", self.config.url, chain(err)))
    }
}

fn retryable(status: StatusCode, code: Option<&str>) -> bool {
    matches!(
        status,
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT
    ) || code.is_some_and(|code| RETRYABLE_CODES.contains(&code))
}

/// reqwest's own message only says the request failed. The cause is in the source chain.
/// The URL is left out because it carries the SQL.
fn chain(err: &reqwest::Error) -> String {
    let text = err.to_string();
    let head = text.split(" for url (").next().unwrap_or_default();
    let mut parts = vec![head.to_string()];
    let mut source = err.source();
    while let Some(cause) = source {
        parts.push(cause.to_string());
        source = cause.source();
    }
    parts.join(": ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overload_and_outage_are_retryable() {
        assert!(retryable(StatusCode::SERVICE_UNAVAILABLE, None));
        assert!(retryable(StatusCode::INTERNAL_SERVER_ERROR, Some("252")));
        assert!(!retryable(StatusCode::INTERNAL_SERVER_ERROR, Some("60")));
        assert!(!retryable(StatusCode::BAD_REQUEST, None));
    }
}
