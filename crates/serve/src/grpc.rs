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
        let request = request.into_inner();
        let store = self.store.clone();
        let result = tokio::task::spawn_blocking(move || accept_request(&store, &request))
            .await
            .map_err(|err| Status::internal(err.to_string()))?;
        match result {
            Ok(()) => Ok(Response::new(ExportMetricsServiceResponse {
                partial_success: None,
            })),
            Err(Fail::Busy) => Err(Status::resource_exhausted("ingest buffer is full")),
            Err(Fail::Bad(err)) => Err(Status::invalid_argument(err)),
            Err(Fail::Internal(err)) => Err(Status::internal(err)),
        }
    }
}
