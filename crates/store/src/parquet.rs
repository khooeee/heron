use std::fs::File;
use std::io::{Cursor, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use arrow::array::RecordBatch;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::{EnabledStatistics, WriterProperties};

use crate::sync::sync_dir;
use crate::Error;

pub fn write(path: &Path, batch: &RecordBatch) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = tmp_path(path);
    let bytes = encode(batch)?;
    {
        let mut file = File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    if let Some(parent) = path.parent() {
        sync_dir(parent)?;
    }
    Ok(())
}

pub fn read(path: &Path) -> Result<RecordBatch, Error> {
    let file = File::open(path)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)?;
    let schema = builder.schema().clone();
    let reader = builder.build()?;
    let mut batches = Vec::new();
    for batch in reader {
        batches.push(batch?);
    }
    Ok(arrow::compute::concat_batches(&schema, &batches)?)
}

fn encode(batch: &RecordBatch) -> Result<Vec<u8>, Error> {
    let level = ZstdLevel::try_new(3).map_err(|err| Error::Message(err.to_string()))?;
    let props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(level))
        .set_dictionary_enabled(true)
        .set_statistics_enabled(EnabledStatistics::Page)
        .build();
    let cursor = Arc::new(Mutex::new(Cursor::new(Vec::new())));
    {
        let mut writer = ArrowWriter::try_new(
            SharedCursor(Arc::clone(&cursor)),
            batch.schema(),
            Some(props),
        )?;
        writer.write(batch)?;
        writer.close()?;
    }
    let bytes = cursor.lock().map_err(|_| Error::Poison)?.get_ref().clone();
    Ok(bytes)
}

fn tmp_path(path: &Path) -> std::path::PathBuf {
    let name = path
        .file_name()
        .map(|name| format!(".{}.tmp", name.to_string_lossy()))
        .unwrap_or_else(|| ".part.tmp".to_string());
    path.with_file_name(name)
}

struct SharedCursor(Arc<Mutex<Cursor<Vec<u8>>>>);

impl SharedCursor {
    fn cursor(&self) -> std::io::Result<std::sync::MutexGuard<'_, Cursor<Vec<u8>>>> {
        self.0
            .lock()
            .map_err(|err| std::io::Error::other(err.to_string()))
    }
}

impl Write for SharedCursor {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.cursor()?.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.cursor()?.flush()
    }
}

impl Seek for SharedCursor {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.cursor()?.seek(pos)
    }
}
