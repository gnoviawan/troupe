//! Approval commands share the ordinary permission rendezvous and prompt service.
use super::*;

pub(super) fn approval_device(env: &HandlerEnv) -> Option<(String, Option<String>)> {
    let id = env.principal.get()?.device_id().to_string();
    let name = env.remote_auth().and_then(|auth| {
        auth.device(&id).map(|d| d.name).or_else(|| {
            matches!(env.principal.get(), Some(crate::web::auth::principal::DevicePrincipal::HostLocal { .. }))
                .then(|| auth.host().display_name)
        })
    });
    Some((id, name))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApprovalPayload {
    request_id: Option<String>,
    rule_id: Option<String>,
    text: Option<String>,
    label: Option<String>,
    enabled: Option<bool>,
}

pub(super) async fn handle_crew_approvals(id: String, request: &str, payload: &Value, env: &HandlerEnv) -> WsReply {
    let Some(store) = crate::crew::installed() else {
        return WsReply::err(id, WsErrorCode::Unsupported, "Crew is not available on this host");
    };
    if request == "crew_requests" { return WsReply::ok(id, Some(store.requests.view())); }
    if request == "crew_rules" { return WsReply::ok(id, Some(json!({"rules": store.state().rules}))); }
    if request == "crew_always_asks" { return WsReply::ok(id, Some(crate::crew::approvals::always_asks())); }
    let parsed: ApprovalPayload = match serde_json::from_value(payload.clone()) {
        Ok(value) => value,
        Err(_) => return invalid(id, "malformed approval command"),
    };
    if matches!(request, "crew_rule_set_enabled" | "crew_rule_delete") {
        let Some(rule_id) = parsed.rule_id.as_deref() else { return invalid(id, "ruleId is required"); };
        let enabled = if request == "crew_rule_set_enabled" {
            let Some(enabled) = parsed.enabled else { return invalid(id, "enabled is required"); };
            Some(enabled)
        } else { None };
        return match store.change_rule(rule_id, enabled) {
            Ok(()) => WsReply::ok(id, Some(json!({"rules": store.state().rules}))),
            Err(error) => WsReply::err_with_code(id, error.code(), error.to_string()),
        };
    }
    let Some(request_id) = parsed.request_id.as_deref() else { return invalid(id, "requestId is required"); };
    let entry = match store.requests.pending(request_id) {
        Ok(entry) => entry,
        Err(error) => return WsReply::err_with_code(id, error.code(), error.to_string()),
    };
    if let Some(reply) = approve_refusal(&id, env) {
        return reply;
    }
    let (option, edited) = if request == "crew_request_edit" {
        let Some(text) = parsed.text.as_deref() else { return invalid(id, "text is required"); };
        if text.trim().is_empty() || text.len() > 8192 { return invalid(id, "text must contain 1 to 8192 bytes"); }
        (entry.option("reject_once"), true)
    } else {
        if entry.member_id.as_deref().is_none_or(|id| store.state().member(id).is_none())
            || (entry.tool_name.is_none() && entry.mcp_server.is_none()) {
            return invalid(id, "request needs a current member and recognizable tool or MCP server");
        }
        let label = parsed.label.as_deref().unwrap_or(&entry.title).trim();
        if label.is_empty() || label.len() > 512 { return invalid(id, "label must contain 1 to 512 bytes"); }
        let Some(option) = entry.option("allow_once") else { return invalid(id, "request has no allow_once option"); };
        (Some(option), false)
    };
    let device = approval_device(env);
    // The rule must be saved before the tool is allowed: a rule that cannot
    // be saved (read-only crew.json, rule cap, write failure) answers nothing.
    let rule = if edited { None } else {
        match store.rule_from_request(&entry, parsed.label.as_deref(), device.as_ref().map(|(id, _)| id.clone())) {
            Ok(rule) => Some(rule),
            Err(error) => return WsReply::err_with_code(id, error.code(), error.to_string()),
        }
    };
    let response = json!({"requestId": request_id, "agentId": entry.agent_id, "optionId": option});
    let reply = handle_respond_permission(id.clone(), &response, &env.relay, env.connection_id).await;
    if !reply.ok { return reply; }
    if store.requests.is_expired(request_id) {
        return invalid(id, "request expired before its response could be handed off");
    }
    if store.requests.answer(request_id, option, device, edited).is_err() {
        log::warn!("[crew-approvals] permission answered but attribution could not be saved");
    }
    if let Some(rule) = rule { return WsReply::ok(id, Some(json!({"rule": rule}))); }
    let session_id = crate::acp::SessionId(entry.session_id.clone());
    if crate::acp::chat_turn::live_owner(&env.acp, &session_id).await.is_none() {
        store.requests.set_follow_up(request_id, crate::crew::requests::FollowUp::NotDelivered);
        log::warn!("[crew-approvals] edited follow-up has no live chat owner");
        return WsReply::err_with_code(id, FOLLOW_UP_NOT_DELIVERED, "the tool was rejected, but the chat's agent is not running, so the edited text was not sent");
    }
    crate::crew::follow_up::queue_edit(Arc::clone(&env.acp), Arc::clone(&env.relay), Arc::clone(&store), entry, parsed.text.unwrap_or_default());
    WsReply::ok(id, Some(store.requests.view()))
}

/// The edit was answered (the tool rejected) but its replacement prompt
/// could not be sent; the request shows `followUp: "not_delivered"`.
pub(super) const FOLLOW_UP_NOT_DELIVERED: &str = "CREW_FOLLOW_UP_NOT_DELIVERED";

fn invalid(id: String, message: &str) -> WsReply {
    WsReply::err_with_code(id, "VALIDATION_ERROR", message)
}

/// Signed devices must currently be allowed to approve. Host-local and legacy
/// principals keep the write check they already passed. This runs before a
/// rule is saved or the permission is answered.
fn approve_refusal(id: &str, env: &HandlerEnv) -> Option<WsReply> {
    let principal = env.principal.get()?.clone();
    principal.signed_device()?;
    let Some(auth) = env.remote_auth() else {
        return Some(WsReply::err_with_code(
            id,
            crate::web::auth::devices::DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
            crate::web::auth::devices::DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
        ));
    };
    crate::web::auth::devices::ensure_can_approve(&principal, &auth)
        .err()
        .map(|error| WsReply::err_with_code(id, error.code, error.message))
}

#[cfg(test)]
#[path = "crew_approvals_tests.rs"]
mod tests;
