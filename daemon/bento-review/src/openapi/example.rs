//! A sample value for a JSON schema, to prefill a request's body.

use serde_json::{Map, Value};

/// How deep a schema is followed: past it, references loop.
const MAX_DEPTH: usize = 6;
/// What a date-time field is prefilled with.
const SAMPLE_DATE_TIME: &str = "2024-01-01T00:00:00Z";

/// A value matching `schema`, with `$ref`s resolved against `refs`; none for
/// what cannot be written as text (a binary upload).
pub(super) fn example_of(schema: Option<&Value>, refs: &Map<String, Value>, depth: usize) -> Option<Value> {
    let Some(schema) = schema else { return Some(Value::Null) };
    if depth > MAX_DEPTH {
        return Some(Value::Null);
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        let name = reference.rsplit('/').next().unwrap_or("");
        return example_of(refs.get(name), refs, depth + 1);
    }
    if let Some(given) = schema.get("example").or_else(|| schema.get("default")) {
        return Some(given.clone());
    }
    if let Some(first) = schema.get("enum").and_then(Value::as_array).and_then(|values| values.first()) {
        return Some(first.clone());
    }
    let kind = schema.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "object" => Some(object_of(schema, refs, depth)),
        "array" => {
            let item = example_of(schema.get("items"), refs, depth + 1).unwrap_or(Value::Null);
            Some(Value::Array(vec![item]))
        }
        "string" => string_of(schema),
        "integer" | "number" => Some(Value::from(0)),
        "boolean" => Some(Value::Bool(false)),
        _ => Some(Value::Null),
    }
}

fn object_of(schema: &Value, refs: &Map<String, Value>, depth: usize) -> Value {
    let mut out = Map::new();
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else { return Value::Object(out) };
    for (name, property) in properties {
        let Some(value) = example_of(Some(property), refs, depth + 1) else { continue };
        out.insert(name.clone(), value);
    }
    Value::Object(out)
}

fn string_of(schema: &Value) -> Option<Value> {
    let format = schema.get("format").and_then(Value::as_str).unwrap_or("");
    if format == "binary" || format == "byte" {
        return None;
    }
    if format == "date-time" {
        return Some(Value::from(SAMPLE_DATE_TIME));
    }
    Some(Value::from(""))
}
