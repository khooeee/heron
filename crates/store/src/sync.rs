use std::fs::File;
use std::path::Path;

use crate::Error;

pub fn sync_dir(path: &Path) -> Result<(), Error> {
    let dir = File::open(path)?;
    dir.sync_all()?;
    Ok(())
}
