use otlp::{decode_metrics, ExportMetricsServiceRequest};
use prost::Message;
use store::Store;

#[derive(Debug)]
pub enum Fail {
    Busy,
    Bad(String),
    Internal(String),
}

pub fn accept(store: &Store, bytes: &[u8]) -> Result<(), Fail> {
    let request =
        ExportMetricsServiceRequest::decode(bytes).map_err(|err| Fail::Bad(err.to_string()))?;
    accept_request(store, &request)
}

pub fn accept_request(store: &Store, request: &ExportMetricsServiceRequest) -> Result<(), Fail> {
    let decoded = decode_metrics(request).map_err(|err| Fail::Bad(err.to_string()))?;
    if decoded.batch.num_rows() == 0 {
        return Ok(());
    }
    store.append(decoded.batch).map_err(|err| match err {
        store::Error::Busy => Fail::Busy,
        other => Fail::Internal(other.to_string()),
    })
}
