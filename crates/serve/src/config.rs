use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use crate::Error;

#[derive(Clone)]
pub struct ServeConfig {
    pub http: SocketAddr,
    pub grpc: SocketAddr,
    pub token: Option<String>,
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
    pub flush_every: Duration,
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
    if config.flush_every.is_zero() {
        return Err(Error::Config("flush interval must be non-zero".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;

    fn config(ip: Ipv4Addr) -> ServeConfig {
        ServeConfig {
            http: SocketAddr::new(IpAddr::V4(ip), 4318),
            grpc: SocketAddr::new(IpAddr::V4(ip), 4317),
            token: None,
            tls_cert: None,
            tls_key: None,
            flush_every: Duration::from_secs(5),
        }
    }

    #[test]
    fn localhost_needs_no_token() {
        assert!(validate(&config(Ipv4Addr::LOCALHOST)).is_ok());
    }

    #[test]
    fn public_bind_requires_token_and_tls() {
        let mut config = config(Ipv4Addr::UNSPECIFIED);
        assert!(validate(&config).is_err());
        config.token = Some("secret".into());
        assert!(validate(&config).is_err());
        config.tls_cert = Some("cert.pem".into());
        config.tls_key = Some("key.pem".into());
        assert!(validate(&config).is_ok());
    }
}
