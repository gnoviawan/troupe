//! A sign-in URL an agent printed to stderr after opening the browser itself.
//!
//! This applies to the old Antigravity server only. `agy acp`, the ACP server
//! of the Antigravity CLI, does not print this line.
//!
//! Antigravity (`agy_acp_server`) opens its Google sign-in page with Python's
//! `webbrowser` and then prints
//! `Open the following link to authenticate the ACP server: <url>` to stderr.
//! On Windows there is no browser-open shim (see `browser_shim`), so this line
//! is the only way the host learns the URL. It is sent to the renderer as an
//! `acp:browser_open_request` marked `agent_opened`, so the sign-in dialog
//! offers Open and Copy as a fallback without opening the page a second time.
//!
//! Logging policy as in `browser_shim`: only scheme and host, never the URL.

use std::sync::Arc;

use crate::acp::config::AgentId;
use crate::acp::events::{self, BrowserOpenRequestEvent};
use crate::web::EventSink;

/// The line Antigravity prints before its sign-in URL.
const ANTIGRAVITY_PROMPT: &str = "Open the following link to authenticate the ACP server:";

/// The sign-in URL in one stderr line, when the line is Antigravity's sign-in
/// prompt and the URL is http(s).
#[cfg_attr(unix, allow(dead_code))]
pub(crate) fn sign_in_url(line: &str) -> Option<String> {
    let start = line.find(ANTIGRAVITY_PROMPT)? + ANTIGRAVITY_PROMPT.len();
    let candidate = line[start..].split_whitespace().next()?;
    let parsed = reqwest::Url::parse(candidate).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    Some(candidate.to_string())
}

/// Send `url` to the renderer as a sign-in page the agent already opened.
#[cfg_attr(unix, allow(dead_code))]
pub(crate) fn emit_agent_opened(
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    agent_name: &str,
    url: String,
) {
    if let Ok(parsed) = reqwest::Url::parse(&url) {
        log::info!(
            "[acp] {agent_id} printed its sign-in URL ({}://{})",
            parsed.scheme(),
            parsed.host_str().unwrap_or("?")
        );
    }
    let event = BrowserOpenRequestEvent {
        agent_id: agent_id.clone(),
        url,
        agent_opened: true,
        agent_name: (!agent_name.is_empty()).then(|| agent_name.to_string()),
    };
    events::fan_out(sinks, None, events::EVENT_BROWSER_OPEN_REQUEST, &event);
}

#[cfg(test)]
#[path = "stderr_sign_in_tests.rs"]
mod tests;
