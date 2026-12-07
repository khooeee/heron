use std::collections::BTreeMap;

use arrow::array::{Int64Array, RecordBatch, UInt32Array};
use arrow::compute::{lexsort_to_indices, take_record_batch, SortColumn, SortOptions};
use otlp::schema;

use crate::Error;

pub const HOUR_NS: i64 = 3_600_000_000_000;

pub fn memory_size(batches: &[RecordBatch]) -> usize {
    batches.iter().map(RecordBatch::get_array_memory_size).sum()
}

pub fn concat(batches: &[RecordBatch]) -> Result<RecordBatch, Error> {
    if batches.len() == 1 {
        return Ok(batches[0].clone());
    }
    Ok(arrow::compute::concat_batches(&schema(), batches)?)
}

pub fn sort_batch(batch: &RecordBatch) -> Result<RecordBatch, Error> {
    if batch.num_rows() < 2 {
        return Ok(batch.clone());
    }
    let options = SortOptions {
        descending: false,
        nulls_first: true,
    };
    let mut columns = Vec::with_capacity(5);
    for name in ["host", "metric", "kind", "attrs", "ts"] {
        let values = batch
            .column_by_name(name)
            .ok_or_else(|| Error::Message(format!("missing column {name}")))?
            .clone();
        columns.push(SortColumn {
            values,
            options: Some(options),
        });
    }
    let indices = lexsort_to_indices(&columns, None)?;
    Ok(take_record_batch(batch, &indices)?)
}

pub fn split_by_hour(batch: &RecordBatch) -> Result<Vec<(i64, RecordBatch)>, Error> {
    if batch.num_rows() == 0 {
        return Ok(Vec::new());
    }
    let ts = timestamps(batch)?;
    let first = hour_id(ts.value(0));
    if (1..ts.len()).all(|row| hour_id(ts.value(row)) == first) {
        return Ok(vec![(first, batch.clone())]);
    }
    let mut groups: BTreeMap<i64, Vec<u32>> = BTreeMap::new();
    for row in 0..ts.len() {
        groups
            .entry(hour_id(ts.value(row)))
            .or_default()
            .push(row as u32);
    }
    let mut out = Vec::with_capacity(groups.len());
    for (hour, rows) in groups {
        let taken = take_record_batch(batch, &UInt32Array::from(rows))?;
        out.push((hour, taken));
    }
    Ok(out)
}

pub fn hour_id(ts_ns: i64) -> i64 {
    ts_ns.div_euclid(HOUR_NS)
}

pub fn hour_from_name(name: &str) -> Option<i64> {
    let rest = name.strip_prefix("hour-")?;
    let (hour, _) = rest.split_once('-')?;
    hour.parse().ok()
}

fn timestamps(batch: &RecordBatch) -> Result<&Int64Array, Error> {
    batch
        .column_by_name("ts")
        .and_then(|column| column.as_any().downcast_ref::<Int64Array>())
        .ok_or_else(|| Error::Message("ts column is not int64".into()))
}

pub fn empty_batch() -> RecordBatch {
    RecordBatch::new_empty(schema())
}
