use serde::de::DeserializeOwned;

use crate::Error;

/// Settings for every `FORMAT JSONEachRow` query: 64-bit integers as JSON numbers.
pub const JSON_ROWS: (&str, &str) = ("output_format_json_quote_64bit_integers", "0");

/// Parses ClickHouse `JSONEachRow` output, one object per line.
pub fn json_rows<T: DeserializeOwned>(body: &[u8]) -> Result<Vec<T>, Error> {
    body.split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).map_err(Error::from))
        .collect()
}
