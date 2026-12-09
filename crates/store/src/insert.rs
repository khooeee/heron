use std::sync::Arc;

use arrow::array::RecordBatch;
use arrow::compute::cast;
use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use arrow::ipc::writer::StreamWriter;

use crate::Error;

pub const INSERT: &str = "INSERT INTO metrics FORMAT ArrowStream";

/// Encodes one batch as an Arrow IPC stream for ClickHouse's `ArrowStream` input.
///
/// The decoder emits `ts` as Unix nanoseconds in an `Int64`. ClickHouse would cast
/// that integer as seconds, so it is relabeled as a UTC nanosecond timestamp, which
/// ClickHouse reads into `DateTime64(9)` unchanged.
pub fn arrow_stream(batch: &RecordBatch) -> Result<Vec<u8>, Error> {
    let batch = with_timestamp(batch)?;
    let mut out = Vec::with_capacity(batch.get_array_memory_size());
    let mut writer = StreamWriter::try_new(&mut out, &batch.schema())?;
    writer.write(&batch)?;
    writer.finish()?;
    drop(writer);
    Ok(out)
}

fn with_timestamp(batch: &RecordBatch) -> Result<RecordBatch, Error> {
    let schema = batch.schema();
    let index = schema.index_of("ts")?;
    let utc = DataType::Timestamp(TimeUnit::Nanosecond, Some("UTC".into()));
    let mut columns = batch.columns().to_vec();
    columns[index] = cast(&columns[index], &utc)?;
    let fields = schema
        .fields()
        .iter()
        .enumerate()
        .map(|(at, field)| {
            if at == index {
                Arc::new(Field::new("ts", utc.clone(), field.is_nullable()))
            } else {
                field.clone()
            }
        })
        .collect::<Vec<_>>();
    Ok(RecordBatch::try_new(
        Arc::new(Schema::new(fields)),
        columns,
    )?)
}
