//! The browser pane's debug console (`browser_tab_debug_eval`). Like the
//! desktop app's DevTools (`commands::browser::browser_tab_open_devtools`),
//! it exists only in debug builds: a release server refuses every request
//! before this module, which it does not compile.
//!
//! The expression runs in the page's main world, as the DevTools console
//! does, so page globals are visible. It goes through
//! [`super::drivable_tab`]: the write gate, the owner checks, and the agent
//! tab refusal. The reply text is capped and never logged.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::browser_automation::engine::cdp::{CdpMethod, CdpTransport};
use crate::browser_automation::engine::chromium::Tabs;
use crate::browser_automation::engine::EngineError;
use crate::browser_host::BrowserHost;

use super::{HandlerEnv, PaneResult, WsErrorCode};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DebugEvalPayload {
    tab_id: String,
    expression: String,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
}

pub(super) const MAX_DEBUG_EXPRESSION: usize = 16 * 1024;
const MAX_DEBUG_RESULT: usize = 64 * 1024;
const TRUNCATED: &str = "\n… (output truncated)";
const OBJECT_GROUP: &str = "troupe-debug-console";

/// Renders a page object as text in its own world, cut a little past
/// the cap so a huge value never crosses the socket whole.
const RENDER: &str = r#"function(max) {
    let text;
    try { text = JSON.stringify(this, null, 2); } catch (_) {}
    if (typeof text !== 'string') text = String(this);
    return text.length > max ? text.slice(0, max + 1) : text;
}"#;

pub(super) async fn eval(
    host: &Arc<BrowserHost>,
    payload: Result<DebugEvalPayload, (WsErrorCode, String)>,
    env: &HandlerEnv,
) -> PaneResult {
    let payload = payload?;
    if payload.expression.len() > MAX_DEBUG_EXPRESSION {
        return Err((
            WsErrorCode::Unsupported,
            "debug expression is too long".to_string(),
        ));
    }
    let tabs = super::drivable_tab(
        host,
        &payload.tab_id,
        payload.session_id.as_deref(),
        payload.project_id.as_deref(),
        env,
    )?;
    let failed = |e: EngineError| {
        (
            WsErrorCode::Unsupported,
            format!("debug evaluation failed ({:?})", e.kind),
        )
    };
    let out = CdpTransport::call(
        tabs.as_ref(),
        &payload.tab_id,
        CdpMethod::RuntimeEvaluate,
        json!({
            "expression": payload.expression,
            "objectGroup": OBJECT_GROUP,
            "returnByValue": false,
            "awaitPromise": false,
        }),
    )
    .await
    .map_err(failed)?;
    let reply = render(&tabs, &payload.tab_id, &out).await.map_err(failed);
    // The evaluated value and any thrown error live in the group until
    // released; a failed release only leaves them to the next navigation.
    if CdpTransport::call(
        tabs.as_ref(),
        &payload.tab_id,
        CdpMethod::RuntimeReleaseObjectGroup,
        json!({ "objectGroup": OBJECT_GROUP }),
    )
    .await
    .is_err()
    {
        log::debug!("[ws] browser_tab_debug_eval: object group release failed");
    }
    reply
}

/// The console's reply for one `Runtime.evaluate` result.
async fn render(tabs: &Tabs, tab_id: &str, out: &Value) -> Result<Value, EngineError> {
    if let Some(details) = out.get("exceptionDetails").filter(|d| d.is_object()) {
        return Ok(json!({ "ok": false, "error": cap(&exception_text(details)) }));
    }
    let remote = out.get("result").cloned().unwrap_or(Value::Null);
    let text = match remote.get("objectId").and_then(Value::as_str) {
        Some(object_id) => {
            let rendered = CdpTransport::call(
                tabs,
                tab_id,
                CdpMethod::RuntimeCallFunctionOn,
                json!({
                    "functionDeclaration": RENDER,
                    "objectId": object_id,
                    "arguments": [{ "value": MAX_DEBUG_RESULT }],
                    "returnByValue": true,
                    "awaitPromise": false,
                }),
            )
            .await?;
            rendered
                .pointer("/result/value")
                .and_then(Value::as_str)
                .map_or_else(|| describe(&remote), str::to_owned)
        }
        None => describe(&remote),
    };
    Ok(json!({ "ok": true, "result": cap(&text) }))
}

/// A primitive `Runtime.RemoteObject` as the console prints it.
fn describe(remote: &Value) -> String {
    if let Some(raw) = remote.get("unserializableValue").and_then(Value::as_str) {
        return raw.to_owned();
    }
    match remote.get("value") {
        Some(Value::String(s)) => s.clone(),
        Some(value) => value.to_string(),
        None => remote
            .get("description")
            .and_then(Value::as_str)
            .or_else(|| remote.get("type").and_then(Value::as_str))
            .unwrap_or("undefined")
            .to_owned(),
    }
}

fn exception_text(details: &Value) -> String {
    details
        .pointer("/exception/description")
        .and_then(Value::as_str)
        .and_then(|d| d.lines().next())
        .or_else(|| details.get("text").and_then(Value::as_str))
        .unwrap_or("evaluation failed")
        .to_owned()
}

/// Cuts `text` to [`MAX_DEBUG_RESULT`] bytes on a char boundary and
/// marks the cut.
fn cap(text: &str) -> String {
    if text.len() <= MAX_DEBUG_RESULT {
        return text.to_owned();
    }
    let mut end = MAX_DEBUG_RESULT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{TRUNCATED}", &text[..end])
}

#[cfg(test)]
#[path = "browser_pane_debug_tests.rs"]
mod tests;
