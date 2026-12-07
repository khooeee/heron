use std::fs::File;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sync::sync_dir;
use crate::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub parts: Vec<String>,
    pub wal_seq: u64,
    pub next_seq: u64,
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            parts: Vec::new(),
            wal_seq: 0,
            next_seq: 1,
        }
    }
}

pub fn load(dir: &Path) -> Result<Manifest, Error> {
    let path = dir.join("manifest.json");
    if !path.exists() {
        return Ok(Manifest::default());
    }
    let file = File::open(path)?;
    Ok(serde_json::from_reader(file)?)
}

pub fn store(dir: &Path, manifest: &Manifest) -> Result<(), Error> {
    let tmp = dir.join("manifest.json.tmp");
    let final_path = dir.join("manifest.json");
    {
        let mut file = File::create(&tmp)?;
        serde_json::to_writer(&mut file, manifest)?;
        file.flush()?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, &final_path)?;
    sync_dir(dir)?;
    Ok(())
}
