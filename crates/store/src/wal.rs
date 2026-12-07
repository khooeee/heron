use std::fs::File;
use std::path::{Path, PathBuf};

use arrow::array::RecordBatch;
use arrow::ipc::reader::StreamReader;
use arrow::ipc::writer::StreamWriter;

use crate::sync::sync_dir;
use crate::Error;

pub fn path(dir: &Path, seq: u64) -> PathBuf {
    dir.join("wal").join(format!("{seq:020}.arrow"))
}

pub fn write(dir: &Path, seq: u64, batch: &RecordBatch) -> Result<(), Error> {
    let wal_dir = dir.join("wal");
    std::fs::create_dir_all(&wal_dir)?;
    let tmp = wal_dir.join(format!(".{seq:020}.arrow.tmp"));
    let final_path = path(dir, seq);
    {
        let file = File::create(&tmp)?;
        let mut writer = StreamWriter::try_new(file, &batch.schema())?;
        writer.write(batch)?;
        writer.finish()?;
        let file = writer.into_inner()?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, &final_path)?;
    sync_dir(&wal_dir)?;
    Ok(())
}

pub fn read(path: &Path) -> Result<Vec<RecordBatch>, Error> {
    let file = File::open(path)?;
    let reader = StreamReader::try_new(file, None)?;
    let mut batches = Vec::new();
    for batch in reader {
        batches.push(batch?);
    }
    Ok(batches)
}

pub fn list(dir: &Path) -> Result<Vec<(u64, PathBuf)>, Error> {
    let wal_dir = dir.join("wal");
    if !wal_dir.exists() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&wal_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(seq) = name
            .strip_suffix(".arrow")
            .and_then(|text| text.parse().ok())
        else {
            continue;
        };
        found.push((seq, entry.path()));
    }
    found.sort_by_key(|(seq, _)| *seq);
    Ok(found)
}
