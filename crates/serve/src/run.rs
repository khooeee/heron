use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum_server::tls_rustls::RustlsConfig;
use axum_server::Handle;
use store::Store;
use tokio::net::TcpListener;
use tokio::sync::{oneshot, watch};
use tokio_stream::wrappers::TcpListenerStream;
use tonic::transport::{Identity, Server, ServerTlsConfig};

use crate::config::validate;
use crate::grpc;
use crate::http;
use crate::Error;
use crate::ServeConfig;

pub async fn run(config: ServeConfig, store: Store) -> Result<(), Error> {
    let (tx, rx) = watch::channel(false);
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = tx.send(true);
    });
    run_until(config, store, rx, None).await
}

pub async fn run_until(
    config: ServeConfig,
    store: Store,
    mut shutdown: watch::Receiver<bool>,
    bound: Option<oneshot::Sender<(SocketAddr, SocketAddr)>>,
) -> Result<(), Error> {
    validate(&config)?;
    if config.tls_cert.is_some() {
        install_ring();
    }
    let token = config.token.as_deref().map(Arc::<str>::from);
    let app = http::router(store.clone(), token.clone());
    let (http_addr, http_task) = bind_http(&config, app, shutdown.clone()).await?;
    let (grpc_addr, grpc_task) = bind_grpc(&config, store.clone(), token, shutdown.clone()).await?;
    eprintln!("heron http={http_addr} grpc={grpc_addr}");
    if let Some(bound) = bound {
        let _ = bound.send((http_addr, grpc_addr));
    }
    let flusher = spawn_flusher(store.clone(), config.flush_every, shutdown.clone());
    wait_stopped(&mut shutdown).await;
    flusher.abort();
    let _ = http_task.await;
    let _ = grpc_task.await;
    tokio::task::spawn_blocking(move || store.flush())
        .await
        .map_err(|err| Error::Listen(err.to_string()))?
        .map_err(Error::Store)?;
    Ok(())
}

async fn bind_http(
    config: &ServeConfig,
    app: Router,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>), Error> {
    if let (Some(cert), Some(key)) = (&config.tls_cert, &config.tls_key) {
        let tls = RustlsConfig::from_pem_file(cert, key)
            .await
            .map_err(|err| Error::Config(format!("could not load tls material: {err}")))?;
        let handle = Handle::new();
        let listen = handle.clone();
        let stop = handle.clone();
        let addr = config.http;
        let task = tokio::spawn(async move {
            let server = axum_server::bind_rustls(addr, tls)
                .handle(handle)
                .serve(app.into_make_service());
            tokio::pin!(server);
            tokio::select! {
                result = &mut server => {
                    if let Err(err) = result {
                        eprintln!("heron http: {err}");
                    }
                }
                _ = wait_stopped(&mut shutdown) => stop.shutdown(),
            }
        });
        let bound = listen
            .listening()
            .await
            .ok_or_else(|| Error::Listen("http bind failed".into()))?;
        return Ok((bound, task));
    }
    let listener = TcpListener::bind(config.http).await?;
    let addr = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let server = axum::serve(listener, app).with_graceful_shutdown(async move {
            wait_stopped(&mut shutdown).await;
        });
        if let Err(err) = server.await {
            eprintln!("heron http: {err}");
        }
    });
    Ok((addr, task))
}

async fn bind_grpc(
    config: &ServeConfig,
    store: Store,
    token: Option<Arc<str>>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>), Error> {
    let listener = TcpListener::bind(config.grpc).await?;
    let addr = listener.local_addr()?;
    let service = grpc::service(store, token);
    let mut builder = Server::builder();
    if let (Some(cert), Some(key)) = (&config.tls_cert, &config.tls_key) {
        let identity = Identity::from_pem(std::fs::read(cert)?, std::fs::read(key)?);
        builder = builder
            .tls_config(ServerTlsConfig::new().identity(identity))
            .map_err(|err| Error::Config(format!("could not configure grpc tls: {err}")))?;
    }
    let router = builder.add_service(service);
    let task = tokio::spawn(async move {
        let server =
            router.serve_with_incoming_shutdown(TcpListenerStream::new(listener), async move {
                wait_stopped(&mut shutdown).await;
            });
        if let Err(err) = server.await {
            eprintln!("heron grpc: {err}");
        }
    });
    Ok((addr, task))
}

fn spawn_flusher(
    store: Store,
    every: std::time::Duration,
    mut shutdown: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    let store = store.clone();
                    let _ = tokio::task::spawn_blocking(move || store.flush()).await;
                }
                _ = wait_stopped(&mut shutdown) => break,
            }
        }
    })
}

async fn wait_stopped(shutdown: &mut watch::Receiver<bool>) {
    loop {
        if *shutdown.borrow() {
            return;
        }
        if shutdown.changed().await.is_err() {
            return;
        }
    }
}

#[allow(deprecated)]
fn install_ring() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term =
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(signal) => signal,
                Err(_) => {
                    let _ = ctrl_c.await;
                    return;
                }
            };
        tokio::select! {
            _ = ctrl_c => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = ctrl_c.await;
    }
}
