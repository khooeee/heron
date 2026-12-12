use std::net::SocketAddr;
use std::path::PathBuf;

use crate::Error;

#[derive(Clone)]
pub struct ServeConfig {
    pub http: SocketAddr,
    pub grpc: SocketAddr,
    pub token: Option<String>,
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
}

pub fn validate(config: &ServeConfig) -> Result<(), Error> {
    if config
        .token
        .as_ref()
        .is_some_and(|token| token.is_empty() || token.chars().any(char::is_whitespace))
    {
        return Err(Error::Config("token must be one non-empty word".into()));
    }
    match (&config.tls_cert, &config.tls_key) {
        (Some(_), Some(_)) | (None, None) => {}
        _ => return Err(Error::Config("tls cert and key are set together".into())),
    }
    let remote = !config.http.ip().is_loopback() || !config.grpc.ip().is_loopback();
    if remote && config.token.is_none() {
        return Err(Error::Config(
            "a token is required when listening beyond localhost".into(),
        ));
    }
    if remote && config.tls_cert.is_none() {
        return Err(Error::Config(
            "tls is required when listening beyond localhost".into(),
        ));
    }
    Ok(())
}
