//! The quota error of codex-acp 2.14 and later: JSON-RPC `-32003` on
//! `session/prompt`, with no `data` or with `{ poolId, meterId, resetsAt }`.
//! The host and its clients know a Codex plan limit by `data.errorKind`, so
//! that is added here.

use serde_json::{json, Map, Value};

use crate::acp::config::AgentConfig;
use crate::acp::events::AcpErrorDetail;
use crate::acp::provider_errors::ACP_QUOTA_EXCEEDED_CODE;

/// The managed Codex agent, or a process launched from the `codex-acp`
/// package.
pub(super) fn is_codex_agent(config: &AgentConfig) -> bool {
    config.config_id.as_deref() == Some(crate::acp::codex_agent::CODEX_ACP_CONFIG_ID)
        || std::iter::once(&config.command)
            .chain(&config.args)
            .any(|part| names_codex_acp(part))
}

/// `codex-acp`, a path through a `codex-acp` folder or to its program, or the
/// package with a version.
fn names_codex_acp(part: &str) -> bool {
    part.split(['/', '\\']).any(|name| {
        let name = name.split('@').next().unwrap_or(name);
        let stem = name
            .rsplit_once('.')
            .filter(|(_, ext)| matches!(*ext, "exe" | "cmd" | "ps1" | "js"))
            .map_or(name, |(stem, _)| stem);
        stem.eq_ignore_ascii_case("codex-acp")
    })
}

/// The detail of a failed `session/prompt`. A Codex quota error gets
/// `data.errorKind = "quota_exhausted"` and keeps the rest of its `data`.
pub(super) fn prompt_error(error: agent_client_protocol::Error, codex: bool) -> AcpErrorDetail {
    let mut detail = AcpErrorDetail::from(error);
    if !codex || detail.code != Some(ACP_QUOTA_EXCEEDED_CODE) || detail.connection_closed {
        return detail;
    }
    let mut data = match detail.data.take() {
        Some(Value::Object(data)) => data,
        None | Some(Value::Null) => Map::new(),
        Some(other) => Map::from_iter([("details".to_string(), other)]),
    };
    log::info!(
        "[acp] Codex refused a turn on its quota (meter named={}, reset named={})",
        data.contains_key("meterId"),
        data.contains_key("resetsAt")
    );
    data.insert("errorKind".to_string(), json!("quota_exhausted"));
    detail.data = Some(Value::Object(data));
    detail
}

#[cfg(test)]
#[path = "codex_quota_error_tests.rs"]
mod tests;
