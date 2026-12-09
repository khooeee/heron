use std::sync::Arc;

use otlp::{
    ExportMetricsServiceRequest, ExportMetricsServiceResponse, MetricsService, MetricsServiceServer,
};
use store::Store;
use tonic::codec::CompressionEncoding;
use tonic::{Request, Response, Status};

use crate::auth::authorize;
use crate::ingest::{accept_request, Fail};

const MAX_BODY: usize = 8 * 1024 * 1024;

pub struct Ingest {
    pub store: Store,
    pub token: Option<Arc<str>>,
}

pub fn service(store: Store, token: Option<Arc<str>>) -> MetricsServiceServer<Ingest> {
    MetricsServiceServer::new(Ingest { store, token })
        .accept_compressed(CompressionEncoding::Gzip)
        .max_decoding_message_size(MAX_BODY)
}

#[async_trait::async_trait]
impl MetricsService for Ingest {
    async fn export(
        &self,
        request: Request<ExportMetricsServiceRequest>,
    ) -> Result<Response<ExportMetricsServiceResponse>, Status> {
        let header = request
            .metadata()
            .get("authorization")
            .and_then(|value| value.to_str().ok());
        if !authorize(self.token.as_deref(), header) {
            return Err(Status::unauthenticated("unauthorized"));
        }
        match accept_request(&self.store, request.into_inner()).await {
            Ok(()) => Ok(Response::new(ExportMetricsServiceResponse {
                partial_success: None,
            })),
            Err(Fail::Unavailable(err)) => {
                eprintln!("heron ingest: clickhouse unavailable: {err}");
                Err(Status::unavailable("storage is unavailable"))
            }
            Err(Fail::Bad(err)) => Err(Status::invalid_argument(err)),
            Err(Fail::Internal(err)) => {
                eprintln!("heron ingest: {err}");
                Err(Status::internal("could not store metrics"))
            }
        }
    }
}
