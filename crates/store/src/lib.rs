//! Durable host-metric storage: a write-ahead log, hourly Parquet files, and SQL.

mod batch;
mod error;
mod flush;
mod manifest;
mod parquet;
mod query;
mod sync;
mod wal;

pub use error::Error;

#[cfg(test)]
mod tests;

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use arrow::array::RecordBatch;
use fs2::FileExt;

use flush::prepare_open;
use manifest::Manifest;

#[derive(Debug, Clone)]
pub struct Options {
    pub retain: Duration,
    pub max_buffer_bytes: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            retain: Duration::from_secs(7 * 24 * 60 * 60),
            max_buffer_bytes: 32 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HistoryQuery {
    pub since_ns: i64,
    pub host: Option<String>,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRow {
    pub host: String,
    pub metric: String,
    pub kind: String,
    pub unit: String,
    pub attrs: String,
    pub samples: u64,
    pub min: f64,
    pub avg: f64,
    pub max: f64,
    pub last: f64,
    pub last_ts_ns: i64,
}

#[derive(Clone)]
pub struct Store {
    inner: Arc<Mutex<Inner>>,
}

pub(crate) struct Inner {
    dir: PathBuf,
    manifest: Manifest,
    mem: Vec<RecordBatch>,
    mem_bytes: usize,
    max_buffer_bytes: usize,
    retain: Duration,
    writable: bool,
    _lock: Option<File>,
}

impl Store {
    pub fn open(dir: impl Into<PathBuf>, options: Options) -> Result<Self, Error> {
        Self::open_with(dir.into(), options, true)
    }

    pub fn open_read(dir: impl Into<PathBuf>) -> Result<Self, Error> {
        let dir = dir.into();
        if !dir.exists() {
            return Ok(Self {
                inner: Arc::new(Mutex::new(Inner {
                    dir,
                    manifest: Manifest::default(),
                    mem: Vec::new(),
                    mem_bytes: 0,
                    max_buffer_bytes: 0,
                    retain: Duration::from_secs(7 * 24 * 60 * 60),
                    writable: false,
                    _lock: None,
                })),
            });
        }
        Self::open_with(dir, Options::default(), false)
    }

    pub fn append(&self, batch: RecordBatch) -> Result<(), Error> {
        if batch.num_rows() == 0 {
            return Ok(());
        }
        let mut inner = self.lock()?;
        if !inner.writable {
            return Err(Error::Message("store is read-only".into()));
        }
        let size = batch.get_array_memory_size();
        if inner.mem_bytes.saturating_add(size) > inner.max_buffer_bytes {
            return Err(Error::Busy);
        }
        let seq = inner.manifest.next_seq;
        wal::write(&inner.dir, seq, &batch)?;
        inner.manifest.next_seq = seq.saturating_add(1);
        inner.mem.push(batch);
        inner.mem_bytes = inner.mem_bytes.saturating_add(size);
        Ok(())
    }

    pub fn flush(&self) -> Result<(), Error> {
        let mut inner = self.lock()?;
        flush::flush(&mut inner)
    }

    pub async fn history(&self, query: HistoryQuery) -> Result<Vec<HistoryRow>, Error> {
        let (dir, parts, mem) = self.snapshot()?;
        query::history(&dir, &parts, &mem, &query).await
    }

    pub async fn sql(&self, statement: &str) -> Result<Vec<RecordBatch>, Error> {
        let (dir, parts, mem) = self.snapshot()?;
        query::sql_query(&dir, &parts, &mem, statement).await
    }

    fn snapshot(&self) -> Result<(PathBuf, Vec<String>, Vec<RecordBatch>), Error> {
        let inner = self.lock()?;
        Ok((
            inner.dir.clone(),
            inner.manifest.parts.clone(),
            inner.mem.clone(),
        ))
    }

    fn lock(&self) -> Result<MutexGuard<'_, Inner>, Error> {
        self.inner.lock().map_err(|_| Error::Poison)
    }

    fn open_with(dir: PathBuf, options: Options, writable: bool) -> Result<Self, Error> {
        std::fs::create_dir_all(&dir)?;
        let lock = if writable {
            Some(lock_dir(&dir)?)
        } else {
            None
        };
        let manifest = manifest::load(&dir)?;
        let mut inner = Inner {
            dir,
            manifest,
            mem: Vec::new(),
            mem_bytes: 0,
            max_buffer_bytes: options.max_buffer_bytes.max(1),
            retain: options.retain,
            writable,
            _lock: lock,
        };
        prepare_open(&mut inner)?;
        Ok(Self {
            inner: Arc::new(Mutex::new(inner)),
        })
    }
}

fn lock_dir(dir: &Path) -> Result<File, Error> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("LOCK"))?;
    match file.try_lock_exclusive() {
        Ok(()) => Ok(file),
        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => Err(Error::Locked),
        Err(err) => Err(err.into()),
    }
}
