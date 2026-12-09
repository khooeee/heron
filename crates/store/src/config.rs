use crate::Error;

/// Where ClickHouse listens and which database holds Heron's tables.
#[derive(Debug, Clone)]
pub struct ClickHouse {
    /// HTTP endpoint, for example `http://localhost:8123`.
    pub url: String,
    pub user: String,
    pub password: String,
    pub database: String,
}

impl Default for ClickHouse {
    fn default() -> Self {
        Self {
            url: "http://localhost:8123".into(),
            user: "default".into(),
            password: String::new(),
            database: "heron".into(),
        }
    }
}

impl ClickHouse {
    /// The database name is spliced into DDL, so it must be a plain identifier.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        let name = &self.database;
        let plain = !name.is_empty()
            && name.len() <= 64
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !plain {
            return Err(Error::Message(format!(
                "database name {name:?} must be letters, digits, and underscores"
            )));
        }
        if !(self.url.starts_with("http://") || self.url.starts_with("https://")) {
            return Err(Error::Message(format!(
                "clickhouse url {:?} must start with http:// or https://",
                self.url
            )));
        }
        Ok(())
    }
}
