use std::collections::BTreeMap;

use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue};

const MAX_ATTRS: usize = 1024;
const MAX_HOST: usize = 256;

pub fn host_from(attrs: &[KeyValue]) -> String {
    let name = string_attr(attrs, "host.name");
    let host = if name.is_empty() {
        string_attr(attrs, "host.id")
    } else {
        name
    };
    let host = if host.is_empty() {
        "unknown".to_string()
    } else {
        host
    };
    truncate(&host, MAX_HOST)
}

/// `service.name` from the resource, or OpenTelemetry's default when it is missing.
pub fn service_from(attrs: &[KeyValue]) -> String {
    let name = string_attr(attrs, "service.name");
    if name.is_empty() {
        return "unknown_service".to_string();
    }
    truncate(&name, MAX_HOST)
}

/// A log body as text. Structured bodies become `key=value` pairs.
pub fn body_text(value: &AnyValue, max: usize) -> String {
    let text = match &value.value {
        Some(Value::KvlistValue(list)) => list
            .values
            .iter()
            .filter_map(|kv| {
                let value = kv.value.as_ref().and_then(format_value)?;
                Some(format!("{}={value}", kv.key))
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => format_value(value).unwrap_or_default(),
    };
    truncate(&text, max)
}

pub fn format_attrs(attrs: &[KeyValue]) -> String {
    let mut map = BTreeMap::new();
    for attr in attrs {
        if attr.key.is_empty() {
            continue;
        }
        let Some(value) = attr.value.as_ref().and_then(format_value) else {
            continue;
        };
        map.insert(attr.key.clone(), value);
    }
    let mut out = String::new();
    for (key, value) in map {
        if !out.is_empty() {
            out.push(',');
        }
        push_escaped(&mut out, &key);
        out.push('=');
        push_escaped(&mut out, &value);
        if out.len() >= MAX_ATTRS {
            out.truncate(MAX_ATTRS);
            break;
        }
    }
    out
}

fn string_attr(attrs: &[KeyValue], key: &str) -> String {
    attrs
        .iter()
        .find(|attr| attr.key == key)
        .and_then(|attr| attr.value.as_ref())
        .and_then(|value| match &value.value {
            Some(Value::StringValue(text)) => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

pub fn format_value(value: &AnyValue) -> Option<String> {
    match &value.value {
        Some(Value::StringValue(text)) => Some(text.clone()),
        Some(Value::BoolValue(flag)) => Some(flag.to_string()),
        Some(Value::IntValue(n)) => Some(n.to_string()),
        Some(Value::DoubleValue(n)) if n.is_finite() => Some(format!("{n}")),
        Some(Value::BytesValue(bytes)) => Some(format!("bytes:{}", bytes.len())),
        Some(Value::ArrayValue(items)) => {
            let parts: Vec<String> = items.values.iter().filter_map(format_value).collect();
            Some(parts.join("|"))
        }
        _ => None,
    }
}

fn push_escaped(out: &mut String, text: &str) {
    for ch in text.chars() {
        if matches!(ch, '\\' | ',' | '=') {
            out.push('\\');
        }
        out.push(ch);
    }
}

pub fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}
