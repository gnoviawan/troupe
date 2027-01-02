//! `initialize`, both ways.

use serde_json::{json, Value};

use super::{Object, PROTOCOL_VERSION};

/// Client capabilities of v1 that are part of v2 itself.
const SESSION_MARKERS_GONE: [&str; 5] = [
    "configOptions",
    "notices",
    "compaction",
    "cursors",
    "tokenUsage",
];

/// The v2 `initialize` params for the v1 ones the host would send.
pub(super) fn params_to_v2(v1: &Value) -> Value {
    let client = &v1["clientCapabilities"];
    let mut capabilities = Object::new();
    for group in ["auth", "elicitation", "session", "_meta"] {
        if let Some(Value::Object(group_of)) = client.get(group) {
            let mut markers = group_of.clone();
            if group == "session" {
                markers.retain(|key, _| !SESSION_MARKERS_GONE.contains(&key.as_str()));
            }
            if group != "_meta" {
                markers.retain(|_, marker| !marker.is_null() && marker != &json!(false));
                for marker in markers.values_mut().filter(|marker| marker.is_boolean()) {
                    *marker = json!({});
                }
            }
            capabilities.insert(group.to_owned(), Value::Object(markers));
        }
    }
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "info": v1["clientInfo"],
        "capabilities": capabilities,
    })
}

/// The agent's v2 `initialize` result as v1. `steers_by_prompt` adds the
/// steering support the bridge provides itself.
pub(super) fn result_to_v1(v2: &Value, steers_by_prompt: bool) -> Value {
    let mut capabilities = v2["capabilities"].as_object().cloned().unwrap_or_default();
    let session = match capabilities.remove("session") {
        Some(Value::Object(session)) => Some(session),
        _ => None,
    };
    if let Some(mut session) = session {
        let prompt = session.remove("prompt").unwrap_or_default();
        let mcp = session.remove("mcp").unwrap_or_default();
        for baseline in ["list", "resume", "close"] {
            session.insert(baseline.to_owned(), json!({}));
        }
        session.retain(|_, marker| !marker.is_null());
        capabilities.insert("loadSession".to_owned(), json!(true));
        capabilities.insert(
            "promptCapabilities".to_owned(),
            json!({
                "image": is_supported(&prompt["image"]),
                "audio": is_supported(&prompt["audio"]),
                "embeddedContext": is_supported(&prompt["embeddedContext"]),
            }),
        );
        capabilities.insert(
            "mcpCapabilities".to_owned(),
            json!({ "http": is_supported(&mcp["http"]), "sse": false }),
        );
        capabilities.insert("sessionCapabilities".to_owned(), Value::Object(session));
    }
    let methods: Vec<Value> = v2["authMethods"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(auth_method_to_v1)
        .collect();
    if !methods.is_empty() {
        let auth = capabilities
            .entry("auth")
            .or_insert_with(|| json!({}))
            .as_object_mut();
        if let Some(auth) = auth {
            auth.insert("logout".to_owned(), json!({}));
        }
    }
    let mut meta = v2["_meta"].as_object().cloned().unwrap_or_default();
    if steers_by_prompt {
        meta.insert("steering".to_owned(), json!({ "supported": true }));
    }
    json!({
        "protocolVersion": 1,
        "agentCapabilities": capabilities,
        "agentInfo": v2["info"],
        "authMethods": methods,
        "_meta": meta,
    })
}

/// `None` for a method without an id.
fn auth_method_to_v1(method: &Value) -> Option<Value> {
    let mut method = method.as_object()?.clone();
    let id = method.remove("methodId")?;
    method.insert("id".to_owned(), id);
    if method.get("type") == Some(&json!("agent")) {
        method.remove("type");
    }
    if let Some(Value::Array(env)) = method.get("env") {
        let env: Object = env
            .iter()
            .filter_map(|entry| Some((entry["name"].as_str()?.to_owned(), entry["value"].clone())))
            .collect();
        method.insert("env".to_owned(), Value::Object(env));
    }
    Some(Value::Object(method))
}

/// A v2 marker is an object; null and absent both mean no.
fn is_supported(marker: &Value) -> bool {
    !marker.is_null() && marker != &json!(false)
}
