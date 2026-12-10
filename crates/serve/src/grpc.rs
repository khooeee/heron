use std::sync::Arc;

use otlp::{
    decode_logs, decode_metrics, decode_spans, DecodeError, Decoded, ExportLogsServiceRequest,
    ExportLogsServiceResponse, ExportMetricsServiceRequest, ExportMetricsServiceResponse,
    ExportTraceServiceRequest, ExportTraceServiceResponse, LogsService, LogsServiceServer,
    MetricsService, MetricsServiceServer, TraceService, TraceServiceServer,
};
use store::Store;
use tonic::codec::CompressionEncoding;
use tonic::{Request, Response, Status};

use crate::auth::authorize;
use crate::ingest::{accept_request, Fail, Signal};

const MAX_BODY: usize = 8 * 1024 * 1024;

/// One handler for all three OTLP gRPC services.
#[derive(Clone)]
pub struct Ingest {
    pub store: Store,
    pub token: Option<Arc<str>>,
}

pub struct Services {
    pub metrics: MetricsServiceServer<Ingest>,
    pub traces: TraceServiceServer<Ingest>,
    pub logs: LogsServiceServer<Ingest>,
}

pub fn services(store: Store, token: Option<Arc<str>>) -> Services {
    let ingest = Ingest { store, token };
    Services {
        metrics: MetricsServiceServer::new(ingest.clone())
            .accept_compressed(CompressionEncoding::Gzip)
            .max_decoding_message_size(MAX_BODY),
        traces: TraceServiceServer::new(ingest.clone())
            .accept_compressed(CompressionEncoding::Gzip)
            .max_decoding_message_size(MAX_BODY),
        logs: LogsServiceServer::new(ingest)
            .accept_compressed(CompressionEncoding::Gzip)
            .max_decoding_message_size(MAX_BODY),
    }
}

impl Ingest {
    async fn export<R, D>(
        &self,
        signal: Signal,
        request: Request<R>,
        decode: D,
    ) -> Result<(), Status>
    where
        R: Send + 'static,
        D: FnOnce(&R) -> Result<Decoded, DecodeError> + Send + 'static,
    {
        let header = request
            .metadata()
            .get("authorization")
            .and_then(|value| value.to_str().ok());
        if !authorize(self.token.as_deref(), header) {
            return Err(Status::unauthenticated("unauthorized"));
        }
        match accept_request(&self.store, signal, request.into_inner(), decode).await {
            Ok(()) => Ok(()),
            Err(Fail::Unavailable(err)) => {
                eprintln!("heron ingest: clickhouse unavailable: {err}");
                Err(Status::unavailable("storage is unavailable"))
            }
            Err(Fail::Bad(err)) => Err(Status::invalid_argument(err)),
            Err(Fail::Internal(err)) => {
                eprintln!("heron ingest: {err}");
                Err(Status::internal("could not store data"))
            }
        }
    }
}

#[async_trait::async_trait]
impl MetricsService for Ingest {
    async fn export(
        &self,
        request: Request<ExportMetricsServiceRequest>,
    ) -> Result<Response<ExportMetricsServiceResponse>, Status> {
        Ingest::export(self, Signal::Metrics, request, decode_metrics).await?;
        Ok(Response::new(ExportMetricsServiceResponse::default()))
    }
}

#[async_trait::async_trait]
impl TraceService for Ingest {
    async fn export(
        &self,
        request: Request<ExportTraceServiceRequest>,
    ) -> Result<Response<ExportTraceServiceResponse>, Status> {
        Ingest::export(self, Signal::Traces, request, decode_spans).await?;
        Ok(Response::new(ExportTraceServiceResponse::default()))
    }
}

#[async_trait::async_trait]
impl LogsService for Ingest {
    async fn export(
        &self,
        request: Request<ExportLogsServiceRequest>,
    ) -> Result<Response<ExportLogsServiceResponse>, Status> {
        Ingest::export(self, Signal::Logs, request, decode_logs).await?;
        Ok(Response::new(ExportLogsServiceResponse::default()))
    }
}
