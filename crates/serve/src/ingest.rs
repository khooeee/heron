use otlp::{
    decode_logs, decode_metrics, decode_spans, Decoded, ExportLogsServiceRequest,
    ExportMetricsServiceRequest, ExportTraceServiceRequest,
};
use prost::Message;
use store::{Store, Table};

#[derive(Debug)]
pub enum Fail {
    /// ClickHouse is down or overloaded. The sender should retry.
    Unavailable(String),
    Bad(String),
    Internal(String),
}

/// The OTLP signal an export carries. Each has its own route, request type, and table.
#[derive(Debug, Clone, Copy)]
pub enum Signal {
    Metrics,
    Traces,
    Logs,
}

impl Signal {
    fn table(self) -> Table {
        match self {
            Signal::Metrics => Table::Metrics,
            Signal::Traces => Table::Spans,
            Signal::Logs => Table::Logs,
        }
    }
}

/// An OTLP/HTTP protobuf body.
pub async fn accept(store: &Store, signal: Signal, bytes: Vec<u8>) -> Result<(), Fail> {
    let decoded = off_thread(move || {
        Ok(match signal {
            Signal::Metrics => decode_metrics(&parse::<ExportMetricsServiceRequest>(&bytes)?)?,
            Signal::Traces => decode_spans(&parse::<ExportTraceServiceRequest>(&bytes)?)?,
            Signal::Logs => decode_logs(&parse::<ExportLogsServiceRequest>(&bytes)?)?,
        })
    })
    .await?;
    insert(store, signal, decoded).await
}

/// An OTLP/gRPC request, already parsed by tonic. `decode` is one of the `otlp` decoders.
pub async fn accept_request<R, D>(
    store: &Store,
    signal: Signal,
    request: R,
    decode: D,
) -> Result<(), Fail>
where
    R: Send + 'static,
    D: FnOnce(&R) -> Result<Decoded, otlp::DecodeError> + Send + 'static,
{
    let decoded = off_thread(move || Ok(decode(&request)?)).await?;
    insert(store, signal, decoded).await
}

fn parse<R: Message + Default>(bytes: &[u8]) -> Result<R, Bad> {
    R::decode(bytes).map_err(|err| Bad(err.to_string()))
}

/// A malformed export. Carries the reason back to the sender.
struct Bad(String);

impl From<otlp::DecodeError> for Bad {
    fn from(err: otlp::DecodeError) -> Self {
        Bad(err.to_string())
    }
}

/// Decoding a large export is CPU work; keep it off the async runtime's thread.
async fn off_thread<F>(work: F) -> Result<Decoded, Fail>
where
    F: FnOnce() -> Result<Decoded, Bad> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| Fail::Internal(err.to_string()))?
        .map_err(|Bad(reason)| Fail::Bad(reason))
}

/// The sender is acknowledged only after ClickHouse has written the rows.
async fn insert(store: &Store, signal: Signal, decoded: Decoded) -> Result<(), Fail> {
    store
        .append(signal.table(), decoded.batch)
        .await
        .map_err(|err| match err {
            store::Error::Unavailable(message) => Fail::Unavailable(message),
            other => Fail::Internal(other.to_string()),
        })
}
