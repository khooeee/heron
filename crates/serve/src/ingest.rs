use otlp::{decode_metrics, Decoded, ExportMetricsServiceRequest};
use prost::Message;
use store::Store;

#[derive(Debug)]
pub enum Fail {
    /// ClickHouse is down or overloaded. The sender should retry.
    Unavailable(String),
    Bad(String),
    Internal(String),
}

pub async fn accept(store: &Store, bytes: Vec<u8>) -> Result<(), Fail> {
    let decoded = off_thread(move || {
        let request = ExportMetricsServiceRequest::decode(bytes.as_slice())
            .map_err(|err| Fail::Bad(err.to_string()))?;
        decode(&request)
    })
    .await?;
    insert(store, decoded).await
}

pub async fn accept_request(
    store: &Store,
    request: ExportMetricsServiceRequest,
) -> Result<(), Fail> {
    let decoded = off_thread(move || decode(&request)).await?;
    insert(store, decoded).await
}

fn decode(request: &ExportMetricsServiceRequest) -> Result<Decoded, Fail> {
    decode_metrics(request).map_err(|err| Fail::Bad(err.to_string()))
}

/// Decoding a large export is CPU work; keep it off the async runtime's thread.
async fn off_thread<F>(work: F) -> Result<Decoded, Fail>
where
    F: FnOnce() -> Result<Decoded, Fail> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| Fail::Internal(err.to_string()))?
}

/// The sender is acknowledged only after ClickHouse has written the rows.
async fn insert(store: &Store, decoded: Decoded) -> Result<(), Fail> {
    store.append(decoded.batch).await.map_err(|err| match err {
        store::Error::Unavailable(message) => Fail::Unavailable(message),
        other => Fail::Internal(other.to_string()),
    })
}
