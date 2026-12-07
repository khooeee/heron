use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use arrow::array::{Float64Array, Int64Array, RecordBatch, StringArray};

use crate::{HistoryQuery, Options, Store};

fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64
}

fn row(host: &str, metric: &str, ts: i64, value: f64) -> RecordBatch {
    RecordBatch::try_new(
        otlp::schema(),
        vec![
            Arc::new(Int64Array::from(vec![ts])),
            Arc::new(StringArray::from(vec![host])),
            Arc::new(StringArray::from(vec![metric])),
            Arc::new(StringArray::from(vec!["gauge"])),
            Arc::new(StringArray::from(vec!["By"])),
            Arc::new(StringArray::from(vec!["state=used"])),
            Arc::new(Float64Array::from(vec![value])),
        ],
    )
    .unwrap()
}

fn query_all() -> HistoryQuery {
    HistoryQuery {
        since_ns: 0,
        host: None,
        limit: 100,
    }
}

#[tokio::test]
async fn wal_survives_reopen_without_flush() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), Options::default()).unwrap();
    store
        .append(row("mac.local", "system.memory.usage", now_ns(), 10.0))
        .unwrap();
    drop(store);

    let store = Store::open(dir.path(), Options::default()).unwrap();
    let rows = store.history(query_all()).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].host, "mac.local");
    assert_eq!(rows[0].last, 10.0);
}

#[tokio::test]
async fn flush_keeps_one_copy_and_latest_value() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), Options::default()).unwrap();
    let start = now_ns();
    store
        .append(row("mac.local", "system.memory.usage", start, 1.0))
        .unwrap();
    store
        .append(row(
            "mac.local",
            "system.memory.usage",
            start + 1_000_000,
            2.0,
        ))
        .unwrap();
    store
        .append(row(
            "linux.local",
            "system.cpu.utilization",
            start + 1_000_000,
            0.5,
        ))
        .unwrap();
    store.flush().unwrap();
    drop(store);

    let wal = std::fs::read_dir(dir.path().join("wal")).unwrap();
    let arrow_files = wal
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "arrow"))
        .count();
    assert_eq!(arrow_files, 0);

    let store = Store::open_read(dir.path()).unwrap();
    let rows = store.history(query_all()).await.unwrap();
    assert_eq!(rows.len(), 2);
    let memory = rows.iter().find(|row| row.host == "mac.local").unwrap();
    assert_eq!(memory.samples, 2);
    assert_eq!(memory.min, 1.0);
    assert_eq!(memory.max, 2.0);
    assert_eq!(memory.last, 2.0);
    assert_eq!(memory.last_ts_ns, start + 1_000_000);
}

#[tokio::test]
async fn full_buffer_is_retryable_and_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(
        dir.path(),
        Options {
            max_buffer_bytes: 1,
            ..Options::default()
        },
    )
    .unwrap();
    let err = store
        .append(row("mac.local", "system.memory.usage", 10, 1.0))
        .unwrap_err();
    assert!(matches!(err, crate::Error::Busy));
    let rows = store.history(query_all()).await.unwrap();
    assert!(rows.is_empty());
}

#[tokio::test]
async fn second_writer_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let _first = Store::open(dir.path(), Options::default()).unwrap();
    let second = Store::open(dir.path(), Options::default());
    assert!(matches!(second, Err(crate::Error::Locked)));
}

#[tokio::test]
async fn retention_drops_old_hours() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(
        dir.path(),
        Options {
            retain: Duration::from_secs(24 * 60 * 60),
            ..Options::default()
        },
    )
    .unwrap();
    let old = now_ns() - 10 * 24 * 60 * 60 * 1_000_000_000;
    store
        .append(row("mac.local", "system.memory.usage", old, 1.0))
        .unwrap();
    store.flush().unwrap();
    let rows = store.history(query_all()).await.unwrap();
    assert!(rows.is_empty());

    let fresh = now_ns();
    store
        .append(row("mac.local", "system.memory.usage", fresh, 4.0))
        .unwrap();
    store.flush().unwrap();
    let rows = store.history(query_all()).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].last, 4.0);
}

#[tokio::test]
async fn writer_open_removes_orphan_parquet() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), Options::default()).unwrap();
    store
        .append(row("mac.local", "system.memory.usage", now_ns(), 1.0))
        .unwrap();
    store.flush().unwrap();
    std::fs::write(dir.path().join("parts").join("hour-extra.parquet"), b"nope").unwrap();
    drop(store);

    let store = Store::open(dir.path(), Options::default()).unwrap();
    assert!(!dir.path().join("parts").join("hour-extra.parquet").exists());
    let rows = store.history(query_all()).await.unwrap();
    assert_eq!(rows.len(), 1);
}
