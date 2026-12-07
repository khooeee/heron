use std::path::Path;
use std::sync::Arc;

use arrow::array::RecordBatch;
use arrow::array::{Array, Float64Array, Int64Array, StringArray};
use datafusion::datasource::MemTable;
use datafusion::prelude::{ParquetReadOptions, SessionConfig, SessionContext};

use crate::batch::empty_batch;
use crate::Error;
use crate::HistoryQuery;
use crate::HistoryRow;

pub async fn history(
    dir: &Path,
    parts: &[String],
    mem: &[RecordBatch],
    query: &HistoryQuery,
) -> Result<Vec<HistoryRow>, Error> {
    let limit = query.limit.clamp(1, 10_000);
    let host = match &query.host {
        Some(host) => format!("AND host = '{}'", host.replace('\'', "''")),
        None => String::new(),
    };
    let sql = format!(
        "WITH filtered AS (
            SELECT host, metric, kind, unit, attrs, value, ts
            FROM metrics
            WHERE ts >= {since} {host}
        ),
        ranked AS (
            SELECT host, metric, kind, unit, attrs, value, ts,
                row_number() OVER (
                    PARTITION BY host, metric, kind, unit, attrs
                    ORDER BY ts DESC
                ) AS rn
            FROM filtered
        )
        SELECT
            cast(host AS VARCHAR) AS host,
            cast(metric AS VARCHAR) AS metric,
            cast(kind AS VARCHAR) AS kind,
            cast(unit AS VARCHAR) AS unit,
            cast(attrs AS VARCHAR) AS attrs,
            count(*) AS samples,
            min(value) AS min_value,
            avg(value) AS avg_value,
            max(value) AS max_value,
            max(CASE WHEN rn = 1 THEN value END) AS last_value,
            max(CASE WHEN rn = 1 THEN ts END) AS last_ts
        FROM ranked
        GROUP BY host, metric, kind, unit, attrs
        ORDER BY host, metric, kind, attrs
        LIMIT {limit}",
        since = query.since_ns,
    );
    let batches = sql_query(dir, parts, mem, &sql).await?;
    let mut rows = Vec::new();
    for batch in batches {
        rows.extend(read_rows(&batch)?);
    }
    Ok(rows)
}

pub async fn sql_query(
    dir: &Path,
    parts: &[String],
    mem: &[RecordBatch],
    statement: &str,
) -> Result<Vec<RecordBatch>, Error> {
    let statement = statement.trim();
    if statement.is_empty() || statement.contains(';') {
        return Err(Error::Message("pass a single SQL statement".into()));
    }
    let ctx = SessionContext::new_with_config(SessionConfig::new().with_target_partitions(1));
    register(&ctx, dir, parts, mem).await?;
    let frame = ctx.sql(statement).await?;
    Ok(frame.collect().await?)
}

async fn register(
    ctx: &SessionContext,
    dir: &Path,
    parts: &[String],
    mem: &[RecordBatch],
) -> Result<(), Error> {
    let mut names = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let path = dir.join("parts").join(part);
        if !path.exists() {
            continue;
        }
        let name = format!("part_{index}");
        let path = path.to_string_lossy();
        ctx.register_parquet(&name, path.as_ref(), ParquetReadOptions::default())
            .await?;
        names.push(name);
    }
    let mem_batches = if mem.is_empty() {
        vec![empty_batch()]
    } else {
        mem.to_vec()
    };
    let table = MemTable::try_new(otlp::schema(), vec![mem_batches])?;
    ctx.register_table("mem_metrics", Arc::new(table))?;
    let disk = if names.is_empty() {
        None
    } else {
        Some(
            names
                .iter()
                .map(|name| format!("SELECT * FROM {name}"))
                .collect::<Vec<_>>()
                .join(" UNION ALL "),
        )
    };
    let view = match disk {
        Some(disk) if !mem.is_empty() => format!("{disk} UNION ALL SELECT * FROM mem_metrics"),
        Some(disk) => disk,
        None => "SELECT * FROM mem_metrics".to_string(),
    };
    ctx.sql(&format!("CREATE VIEW metrics AS {view}")).await?;
    Ok(())
}

fn read_rows(batch: &RecordBatch) -> Result<Vec<HistoryRow>, Error> {
    let mut rows = Vec::with_capacity(batch.num_rows());
    for row in 0..batch.num_rows() {
        rows.push(HistoryRow {
            host: utf8(batch, "host", row)?,
            metric: utf8(batch, "metric", row)?,
            kind: utf8(batch, "kind", row)?,
            unit: utf8(batch, "unit", row)?,
            attrs: utf8(batch, "attrs", row)?,
            samples: i64_at(batch, "samples", row)? as u64,
            min: f64_at(batch, "min_value", row)?,
            avg: f64_at(batch, "avg_value", row)?,
            max: f64_at(batch, "max_value", row)?,
            last: f64_at(batch, "last_value", row)?,
            last_ts_ns: i64_at(batch, "last_ts", row)?,
        });
    }
    Ok(rows)
}

fn utf8(batch: &RecordBatch, name: &str, row: usize) -> Result<String, Error> {
    let column = column(batch, name)?;
    let cast = arrow::compute::cast(column, &arrow::datatypes::DataType::Utf8)?;
    let values = cast
        .as_any()
        .downcast_ref::<StringArray>()
        .ok_or_else(|| Error::Message(format!("{name} is {:?} not text", column.data_type())))?;
    if values.is_null(row) {
        return Ok(String::new());
    }
    Ok(values.value(row).to_string())
}

fn f64_at(batch: &RecordBatch, name: &str, row: usize) -> Result<f64, Error> {
    let column = column(batch, name)?;
    let values = column
        .as_any()
        .downcast_ref::<Float64Array>()
        .ok_or_else(|| Error::Message(format!("{name} is not a float")))?;
    if values.is_null(row) {
        return Ok(0.0);
    }
    Ok(values.value(row))
}

fn i64_at(batch: &RecordBatch, name: &str, row: usize) -> Result<i64, Error> {
    let column = column(batch, name)?;
    let values = column
        .as_any()
        .downcast_ref::<Int64Array>()
        .ok_or_else(|| Error::Message(format!("{name} is not an integer")))?;
    if values.is_null(row) {
        return Ok(0);
    }
    Ok(values.value(row))
}

fn column<'a>(batch: &'a RecordBatch, name: &str) -> Result<&'a dyn Array, Error> {
    batch
        .column_by_name(name)
        .map(|column| column.as_ref())
        .ok_or_else(|| Error::Message(format!("missing column {name}")))
}
