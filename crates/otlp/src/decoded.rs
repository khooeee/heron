use arrow::array::RecordBatch;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("could not build a batch: {0}")]
    Arrow(#[from] arrow::error::ArrowError),
}

/// One export as rows, plus how many items were dropped as unusable.
#[derive(Debug)]
pub struct Decoded {
    pub batch: RecordBatch,
    pub skipped: usize,
}
