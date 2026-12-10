//! Tests marked `needs ClickHouse` run when `HERON_TEST_CLICKHOUSE_URL` is set. Each
//! uses its own throwaway database and drops it at the end.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use arrow::array::{Float64Array, Int64Array, RecordBatch, StringArray};
use arrow::datatypes::{DataType, TimeUnit};
use arrow::ipc::reader::StreamReader;

use crate::client::Http;
use crate::insert::arrow_stream;
use crate::{ClickHouse, Error, HistoryQuery, Store, Table};

pub(crate) fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64
}

fn rows(points: &[(&str, &str, i64, f64)]) -> RecordBatch {
    RecordBatch::try_new(
        otlp::metrics_schema(),
        vec![
            Arc::new(Int64Array::from_iter_values(points.iter().map(|p| p.2))),
            Arc::new(StringArray::from_iter_values(points.iter().map(|p| p.0))),
            Arc::new(StringArray::from_iter_values(points.iter().map(|p| p.1))),
            Arc::new(StringArray::from_iter_values(
                points.iter().map(|_| "gauge"),
            )),
            Arc::new(StringArray::from_iter_values(points.iter().map(|_| "By"))),
            Arc::new(StringArray::from_iter_values(
                points.iter().map(|_| "state=used"),
            )),
            Arc::new(Float64Array::from_iter_values(points.iter().map(|p| p.3))),
        ],
    )
    .unwrap()
}

fn all() -> HistoryQuery {
    HistoryQuery {
        since_ns: 0,
        host: None,
        limit: 100,
    }
}

/// A fresh database on the test server, or `None` when no server is configured.
pub(crate) fn test_clickhouse() -> Option<ClickHouse> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let Ok(url) = std::env::var("HERON_TEST_CLICKHOUSE_URL") else {
        eprintln!("skipped: set HERON_TEST_CLICKHOUSE_URL to run ClickHouse tests");
        return None;
    };
    Some(ClickHouse {
        url,
        user: std::env::var("HERON_TEST_CLICKHOUSE_USER").unwrap_or_else(|_| "default".into()),
        password: std::env::var("HERON_TEST_CLICKHOUSE_PASSWORD").unwrap_or_default(),
        database: format!(
            "heron_test_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ),
    })
}

pub(crate) async fn drop_database(config: &ClickHouse) {
    let http = Http::new(config.clone()).unwrap();
    let sql = format!("DROP DATABASE IF EXISTS `{}`", config.database);
    http.run_on_server(sql).await.unwrap();
}

#[test]
fn database_must_be_a_plain_identifier() {
    for bad in ["", "1heron", "heron; DROP", "he`ron"] {
        let config = ClickHouse {
            database: bad.into(),
            ..ClickHouse::default()
        };
        assert!(Store::new(config).is_err(), "{bad:?} was accepted");
    }
    assert!(Store::new(ClickHouse::default()).is_ok());
}

#[test]
fn ts_is_sent_as_utc_nanoseconds() {
    let bytes = arrow_stream(&rows(&[("mac", "m", 1_700_000_000_123_456_789, 1.0)])).unwrap();
    let mut reader = StreamReader::try_new(bytes.as_slice(), None).unwrap();
    let batch = reader.next().unwrap().unwrap();
    let ts = batch.schema().field_with_name("ts").unwrap().clone();
    assert_eq!(
        ts.data_type(),
        &DataType::Timestamp(TimeUnit::Nanosecond, Some("UTC".into()))
    );
    let values = batch
        .column(0)
        .as_any()
        .downcast_ref::<arrow::array::TimestampNanosecondArray>()
        .unwrap();
    assert_eq!(values.value(0), 1_700_000_000_123_456_789);
}

#[tokio::test]
async fn unreachable_clickhouse_is_retryable() {
    let store = Store::new(ClickHouse {
        url: "http://127.0.0.1:1".into(),
        ..ClickHouse::default()
    })
    .unwrap();
    let err = store
        .append(Table::Metrics, rows(&[("mac", "m", now_ns(), 1.0)]))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Unavailable(_)), "{err}");
}

#[tokio::test]
async fn history_summarizes_each_series() {
    // needs ClickHouse
    let Some(config) = test_clickhouse() else {
        return;
    };
    let store = Store::new(config.clone()).unwrap();
    store.migrate().await.unwrap();
    store.migrate().await.unwrap();
    let start = now_ns();
    store
        .append(
            Table::Metrics,
            rows(&[
                ("mac.local", "system.memory.usage", start, 1.0),
                ("mac.local", "system.memory.usage", start + 1_000, 3.0),
                ("linux.local", "system.memory.usage", start + 1_000, 5.0),
            ]),
        )
        .await
        .unwrap();
    store
        .append(
            Table::Metrics,
            rows(&[("mac.local", "system.memory.usage", start + 500, 2.0)]),
        )
        .await
        .unwrap();

    let all_rows = store.history(all()).await.unwrap();
    assert_eq!(all_rows.len(), 2);
    let mac = all_rows.iter().find(|row| row.host == "mac.local").unwrap();
    assert_eq!(mac.samples, 3);
    assert_eq!((mac.min, mac.avg, mac.max), (1.0, 2.0, 3.0));
    assert_eq!(mac.last, 3.0);
    assert_eq!(mac.last_ts_ns, start + 1_000);
    assert_eq!(mac.attrs, "state=used");

    let linux = store
        .history(HistoryQuery {
            host: Some("linux.local".into()),
            ..all()
        })
        .await
        .unwrap();
    assert_eq!(linux.len(), 1);
    assert_eq!(linux[0].last, 5.0);

    let later = store
        .history(HistoryQuery {
            since_ns: start + 2_000,
            ..all()
        })
        .await
        .unwrap();
    assert!(later.is_empty());
    drop_database(&config).await;
}

#[tokio::test]
async fn sql_reads_but_does_not_write() {
    // needs ClickHouse
    let Some(config) = test_clickhouse() else {
        return;
    };
    let store = Store::new(config.clone()).unwrap();
    store.migrate().await.unwrap();
    store
        .append(
            Table::Metrics,
            rows(&[("mac.local", "system.cpu.time", now_ns(), 7.0)]),
        )
        .await
        .unwrap();

    let text = store
        .sql("SELECT host, value FROM metrics FORMAT TSV")
        .await
        .unwrap();
    assert_eq!(text, "mac.local\t7\n");
    let table = store.sql("SELECT count() FROM metrics").await.unwrap();
    assert!(table.contains("count()"), "{table}");

    let write = store.sql("TRUNCATE TABLE metrics").await.unwrap_err();
    assert!(matches!(write, Error::ClickHouse(_)), "{write}");
    drop_database(&config).await;
}
