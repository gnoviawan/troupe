//! The shape of a call's arguments, for a card that does not know the tool.

use serde_json::{json, Value};

/// Longest stored preview, in UTF-8 bytes.
const MAX_PREVIEW_BYTES: usize = 2048;
/// Most fields a preview lists of one object.
const MAX_PREVIEW_FIELDS: usize = 12;

fn more_fields(count: usize) -> Value {
    json!({"…": format!("{count} more field{}", if count == 1 { "" } else { "s" })})
}

/// Shape-only preview: arbitrary string values may contain credentials, even
/// under innocuous keys. Keep field structure and sizes, never their contents.
/// Always valid JSON (empty without input): fields left out of an object are
/// counted by one `{"…": "N more fields"}` entry, and the fields of the input
/// itself that are left out for their names by a last `{"hidden": N}`.
pub fn preview(raw: Option<&Value>) -> String {
    fn shown(key: &str) -> bool {
        let key = key.to_ascii_lowercase();
        ![
            "token",
            "password",
            "key",
            "secret",
            "authorization",
            "credential",
        ]
        .iter()
        .any(|s| key.contains(s))
    }
    fn summarize(v: &Value, depth: usize) -> Value {
        if depth > 3 {
            return json!("[nested]");
        }
        match v {
            Value::Object(map) => {
                let mut fields: Vec<Value> = map
                    .iter()
                    .filter(|(k, _)| shown(k))
                    .take(MAX_PREVIEW_FIELDS)
                    .map(|(k, v)| json!({"fieldBytes": k.len(), "value": summarize(v, depth + 1)}))
                    .collect();
                let more = map.keys().filter(|key| shown(key)).count() - fields.len();
                if more > 0 {
                    fields.push(more_fields(more));
                }
                Value::Array(fields)
            }
            Value::Array(values) => json!({"items": values.len()}),
            Value::String(s) => json!(format!("[text: {} bytes]", s.len())),
            _ => json!("[scalar]"),
        }
    }
    let Some(raw) = raw else {
        return String::new();
    };
    let Value::Object(map) = raw else {
        return summarize(raw, 0).to_string();
    };
    let mut fields = match summarize(raw, 0) {
        Value::Array(fields) => fields,
        _ => vec![],
    };
    let total = map.keys().filter(|key| shown(key)).count();
    let told = |mut fields: Vec<Value>| {
        fields.push(json!({"hidden": map.len() - total}));
        Value::Array(fields).to_string()
    };
    let text = told(fields.clone());
    if text.len() <= MAX_PREVIEW_BYTES {
        return text;
    }
    loop {
        fields.pop();
        let more = total.saturating_sub(fields.len());
        let mut cut = fields.clone();
        cut.push(more_fields(more));
        let text = told(cut);
        if text.len() <= MAX_PREVIEW_BYTES || fields.is_empty() {
            return text;
        }
    }
}
