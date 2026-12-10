use arrow::array::{Array, MapArray, MapBuilder, StringBuilder};
use arrow::datatypes::DataType;
use opentelemetry_proto::tonic::common::v1::KeyValue;

use crate::attrs::{format_value, truncate};

const MAX_ENTRIES: usize = 128;
const MAX_VALUE: usize = 4096;

/// The Arrow type of an attribute map column. ClickHouse reads it as `Map(String, String)`.
pub fn map_type() -> DataType {
    MapColumn::default().finish().data_type().clone()
}

/// Builds one attribute map per row. Values are flattened to text, nested maps are
/// dropped, and both the entry count and each value are capped.
pub struct MapColumn {
    builder: MapBuilder<StringBuilder, StringBuilder>,
}

impl Default for MapColumn {
    fn default() -> Self {
        Self {
            builder: MapBuilder::new(None, StringBuilder::new(), StringBuilder::new()),
        }
    }
}

impl MapColumn {
    pub fn append(&mut self, attrs: &[KeyValue]) {
        let mut entries = 0;
        for attr in attrs {
            if entries == MAX_ENTRIES {
                break;
            }
            if attr.key.is_empty() {
                continue;
            }
            let Some(value) = attr.value.as_ref().and_then(format_value) else {
                continue;
            };
            self.builder.keys().append_value(&attr.key);
            self.builder
                .values()
                .append_value(truncate(&value, MAX_VALUE));
            entries += 1;
        }
        // MapBuilder only fails when keys and values are out of step, which append prevents.
        let _ = self.builder.append(true);
    }

    pub fn finish(mut self) -> MapArray {
        self.builder.finish()
    }
}
