use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use arrow::array::RecordBatch;

use crate::batch::{concat, hour_from_name, sort_batch, split_by_hour, HOUR_NS};
use crate::manifest;
use crate::parquet;
use crate::sync::sync_dir;
use crate::wal;
use crate::{Error, Inner};

/// Write new hour files, fsync them, update the manifest, then delete the WAL.
/// A crash before the manifest update replays the WAL. A crash after it ignores that WAL.
pub fn flush(inner: &mut Inner) -> Result<(), Error> {
    if !inner.writable {
        return Ok(());
    }
    let pending: Vec<_> = wal::list(&inner.dir)?
        .into_iter()
        .filter(|(seq, _)| *seq > inner.manifest.wal_seq)
        .collect();
    if !pending.is_empty() {
        let mut batches = Vec::new();
        for (_, path) in &pending {
            batches.extend(wal::read(path)?);
        }
        let batch = sort_batch(&concat(&batches)?)?;
        let max_seq = pending
            .last()
            .map(|(seq, _)| *seq)
            .unwrap_or(inner.manifest.wal_seq);
        let written = write_hours(inner, &batch, max_seq)?;
        let mut updated = inner.manifest.clone();
        let mut stale = Vec::new();
        for hour in &written {
            updated.parts.retain(|name| !hour.stale.contains(name));
            updated.parts.push(hour.name.clone());
            stale.extend(hour.stale.iter().cloned());
        }
        updated.wal_seq = max_seq;
        updated.next_seq = updated.next_seq.max(max_seq.saturating_add(1));
        manifest::store(&inner.dir, &updated)?;
        inner.manifest = updated;
        let parts_dir = inner.dir.join("parts");
        for name in stale {
            let path = parts_dir.join(name);
            if path.exists() {
                std::fs::remove_file(path)?;
            }
        }
        for (_, path) in &pending {
            std::fs::remove_file(path)?;
        }
        sync_dir(&inner.dir.join("wal"))?;
        inner.mem.clear();
        inner.mem_bytes = 0;
    }
    retain(inner)?;
    Ok(())
}

struct HourFile {
    name: String,
    stale: Vec<String>,
}

fn write_hours(inner: &Inner, batch: &RecordBatch, max_seq: u64) -> Result<Vec<HourFile>, Error> {
    let parts_dir = inner.dir.join("parts");
    std::fs::create_dir_all(&parts_dir)?;
    let mut grouped: BTreeMap<i64, Vec<RecordBatch>> = BTreeMap::new();
    for (hour, rows) in split_by_hour(batch)? {
        grouped.entry(hour).or_default().push(rows);
    }
    let mut written = Vec::new();
    for (hour, rows) in grouped {
        let stale: Vec<String> = inner
            .manifest
            .parts
            .iter()
            .filter(|name| hour_from_name(name) == Some(hour))
            .cloned()
            .collect();
        let mut pieces = Vec::new();
        for name in &stale {
            pieces.push(parquet::read(&parts_dir.join(name))?);
        }
        pieces.extend(rows);
        let merged = sort_batch(&concat(&pieces)?)?;
        let name = format!("hour-{hour:010}-{max_seq:020}.parquet");
        parquet::write(&parts_dir.join(&name), &merged)?;
        written.push(HourFile { name, stale });
    }
    Ok(written)
}

pub fn retain(inner: &mut Inner) -> Result<(), Error> {
    if !inner.writable {
        return Ok(());
    }
    let cutoff =
        now_ns().saturating_sub(i64::try_from(inner.retain.as_nanos()).unwrap_or(i64::MAX));
    let mut changed = false;
    let mut keep = Vec::new();
    for name in inner.manifest.parts.drain(..) {
        let expired = hour_from_name(&name)
            .map(|hour| hour.saturating_add(1).saturating_mul(HOUR_NS) <= cutoff)
            .unwrap_or(false);
        if expired {
            let path = inner.dir.join("parts").join(&name);
            if path.exists() {
                std::fs::remove_file(path)?;
            }
            changed = true;
        } else {
            keep.push(name);
        }
    }
    inner.manifest.parts = keep;
    if changed {
        manifest::store(&inner.dir, &inner.manifest)?;
    }
    Ok(())
}

pub fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub fn prepare_open(inner: &mut Inner) -> Result<(), Error> {
    std::fs::create_dir_all(inner.dir.join("wal"))?;
    std::fs::create_dir_all(inner.dir.join("parts"))?;
    if inner.writable {
        remove_tmp(&inner.dir)?;
        remove_orphan_parts(inner)?;
        drop_flushed_wal(inner)?;
    }
    replay(inner)?;
    if inner.writable && inner.mem_bytes > inner.max_buffer_bytes {
        flush(inner)?;
    } else if inner.writable {
        retain(inner)?;
    }
    Ok(())
}

fn replay(inner: &mut Inner) -> Result<(), Error> {
    inner.mem.clear();
    for (seq, path) in wal::list(&inner.dir)? {
        if seq > inner.manifest.wal_seq {
            inner.mem.extend(wal::read(&path)?);
        }
    }
    inner.mem_bytes = crate::batch::memory_size(&inner.mem);
    let max_wal = wal::list(&inner.dir)?
        .into_iter()
        .map(|(seq, _)| seq)
        .max()
        .unwrap_or(0);
    inner.manifest.next_seq = inner
        .manifest
        .next_seq
        .max(max_wal.saturating_add(1))
        .max(inner.manifest.wal_seq.saturating_add(1));
    Ok(())
}

fn drop_flushed_wal(inner: &mut Inner) -> Result<(), Error> {
    for (seq, path) in wal::list(&inner.dir)? {
        if seq <= inner.manifest.wal_seq {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn remove_tmp(dir: &std::path::Path) -> Result<(), Error> {
    for sub in ["wal", "parts"] {
        let path = dir.join(sub);
        if !path.exists() {
            continue;
        }
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                std::fs::remove_file(entry.path())?;
            }
        }
    }
    let manifest_tmp = dir.join("manifest.json.tmp");
    if manifest_tmp.exists() {
        std::fs::remove_file(manifest_tmp)?;
    }
    Ok(())
}

fn remove_orphan_parts(inner: &mut Inner) -> Result<(), Error> {
    let parts = inner.dir.join("parts");
    if !parts.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(parts)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".parquet") && !inner.manifest.parts.iter().any(|part| part == &name) {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}
