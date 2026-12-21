//! Host-owned Crew approval rules and the fixed must-ask boundary.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::requests::{ApprovalRequest, RequestState};
use super::store::now_ms;
use super::{CrewError, CrewMember, CrewStore};
use crate::acp::orchestrator::SubagentApprovals;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleMatch {
    pub tool_name: Option<String>,
    pub mcp_server: Option<String>,
    pub kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRule {
    pub id: String,
    pub member_id: String,
    pub label: String,
    #[serde(rename = "match")]
    pub matcher: RuleMatch,
    pub created_at: u64,
    pub created_by_device: Option<String>,
    pub uses: u64,
    pub last_used_at: Option<u64>,
    pub enabled: bool,
}

impl ApprovalRule {
    pub fn matches(&self, request: &ApprovalRequest) -> bool {
        self.enabled && request.member_id.as_deref() == Some(&self.member_id)
            && (self.matcher.tool_name.is_some() || self.matcher.mcp_server.is_some())
            && self.matcher.tool_name.as_ref().is_none_or(|v| request.tool_name.as_ref() == Some(v))
            && self.matcher.mcp_server.as_ref().is_none_or(|v| request.mcp_server.as_ref() == Some(v))
            && self.matcher.kind.as_ref().is_none_or(|v| request.kind.as_ref() == Some(v))
    }
}

pub fn always_asks() -> Value {
    json!([
        {"id":"payments", "label":"Paying, refunding or making payment links"},
        {"id":"mass_messaging", "label":"Messaging more than 10 people at once"},
        {"id":"delete", "label":"Deleting email, chats or files"},
        {"id":"public_posting", "label":"Posting publicly in a new place"},
        {"id":"unassigned_app", "label":"Using an app the member wasn't given"}
    ])
}

pub fn mcp_server(name: &str) -> Option<String> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    (!server.is_empty() && !tool.is_empty()).then(|| server.to_string())
}

/// Cache only guard results and a redacted preview, never raw arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuardContext {
    pub known: bool,
    pub many_recipients: bool,
    pub preview: String,
}

impl GuardContext {
    pub fn from_raw(raw: Option<&Value>) -> Self {
        Self { known: raw.is_some(), many_recipients: raw.is_some_and(many_recipients), preview: super::requests::preview(raw) }
    }
}

fn many_recipients(raw: &Value) -> bool {
    match raw {
        Value::Object(map) => {
            let count = map.iter().filter(|(key, _)| key.to_ascii_lowercase().contains("recipient"))
                .filter_map(|(_, value)| value.as_array().map(Vec::len))
                .fold(0usize, usize::saturating_add);
            count > 10 || map.values().any(many_recipients)
        }
        Value::Array(values) => values.iter().any(many_recipients),
        _ => false,
    }
}

pub fn must_ask(member: &CrewMember, request: &ApprovalRequest, context: &GuardContext, registry: &[crate::automation::mcp::McpServerEntry]) -> bool {
    if !context.known || request.title.trim().is_empty() || request.tool_name.as_deref().is_none_or(|name| name.trim().is_empty()) || matches!(request.kind.as_deref(), None | Some("delete" | "switch_mode")) || request.option("allow_once").is_none() {
        return true;
    }
    if request.tool_name.as_deref().is_some_and(|name| name.starts_with("mcp__")) && request.mcp_server.is_none() {
        return true;
    }
    if request.mcp_server.as_ref().is_some_and(|name| !member.mcp_servers.iter().any(|id| {
        crate::automation::mcp::find_server(registry, id).is_some_and(|server| server.name == *name && server.acp_server().is_some())
    })) {
        return true;
    }
    let name = format!("{} {}", request.tool_name.as_deref().unwrap_or_default(), request.title).to_ascii_lowercase();
    if ["pay", "refund", "charge", "payment", "invoice"].iter().any(|word| name.contains(word)) {
        return true;
    }
    context.many_recipients
}

impl CrewStore {
    pub fn change_rule(&self, id: &str, enabled: Option<bool>) -> Result<(), CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let rule = next.rules.iter_mut().find(|r| r.id == id)
            .ok_or_else(|| CrewError::Invalid("unknown ruleId".into()))?;
        if let Some(enabled) = enabled { rule.enabled = enabled; }
        else { next.rules.retain(|r| r.id != id); }
        self.finish(next)?;
        log::info!("[crew-approvals] rule changed");
        Ok(())
    }

    pub fn rule_from_request(&self, request: &ApprovalRequest, label: Option<&str>, device: Option<String>) -> Result<ApprovalRule, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let member = request.member_id.as_ref().filter(|id| next.member(id).is_some())
            .cloned().ok_or_else(|| CrewError::Invalid("request has no current crew member".into()))?;
        if request.tool_name.is_none() && request.mcp_server.is_none() {
            return Err(CrewError::Invalid("request has no recognizable tool or MCP server".into()));
        }
        let label = label.unwrap_or(&request.title).trim();
        if label.is_empty() || label.len() > 512 { return Err(CrewError::Invalid("label must contain 1 to 512 bytes".into())); }
        let matcher = RuleMatch { tool_name: request.tool_name.clone(), mcp_server: request.mcp_server.clone(), kind: request.kind.clone() };
        let rule = if let Some(rule) = next.rules.iter_mut().find(|r| r.member_id == member && r.matcher == matcher) {
            rule.enabled = true;
            rule.clone()
        } else {
            if next.rules.len() >= 1000 { return Err(CrewError::Invalid("too many approval rules".into())); }
            let rule = ApprovalRule { id: uuid::Uuid::new_v4().to_string(), member_id: member, label: label.into(), matcher, created_at: now_ms(), created_by_device: device, uses: 0, last_used_at: None, enabled: true };
            next.rules.push(rule.clone());
            rule
        };
        self.finish(next)?;
        log::info!("[crew-approvals] rule enabled from request");
        Ok(rule)
    }

    /// None means ask the user. Persistence failure also fails closed.
    pub fn approve_request(&self, request: &mut ApprovalRequest, context: &GuardContext, registry: &[crate::automation::mcp::McpServerEntry]) -> Result<Option<String>, CrewError> {
        let _writer = self.writer.lock();
        let mut next = self.prepare()?;
        let Some(member) = request.member_id.as_deref().and_then(|id| next.member(id)) else { return Ok(None); };
        if must_ask(member, request, context, registry) { return Ok(None); }
        let allow_all = member.approvals == SubagentApprovals::AllowAll;
        let matched = next.rules.iter_mut().find(|r| r.matches(request));
        if let Some(rule) = matched {
            rule.uses = rule.uses.saturating_add(1);
            rule.last_used_at = Some(now_ms());
        } else if !allow_all { return Ok(None); }
        let option = request.option("allow_once");
        self.finish(next)?;
        request.state = RequestState::AutoAllowed;
        request.resolved_at = Some(now_ms());
        if let Err(error) = self.requests.insert(request.clone()) {
            // A rename may have landed despite a failed directory sync.
            if self.requests.expire(std::slice::from_ref(&request.request_id)).is_err() {
                log::warn!("[crew-approvals] unhanded automatic decision could not be synced");
            }
            return Err(error);
        }
        log::info!("[crew-approvals] request allowed once by host policy");
        Ok(option)
    }
}

#[cfg(test)]
#[path = "approvals_tests.rs"]
mod tests;
