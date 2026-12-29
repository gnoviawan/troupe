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

/// A rule was turned on. The reply does not wait for the agents.
pub(super) fn answer_what_waits(env: &HandlerEnv) {
    let (acp, relay) = (Arc::clone(&env.acp), Arc::clone(&env.relay));
    tokio::spawn(crate::crew::waiting::answer_what_waits(acp, relay));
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
            if enabled {
                if let Some(reply) = super::dispatch::approve_capability_refusal(&id, env) {
                    return reply;
                }
            }
            Some(enabled)
        } else { None };
        return match store.change_rule(rule_id, enabled) {
            Ok(()) => {
                if enabled == Some(true) { answer_what_waits(env); }
                WsReply::ok(id, Some(json!({"rules": store.state().rules})))
            }
            Err(error) => WsReply::err_with_code(id, error.code(), error.to_string()),
        };
    }
    let Some(request_id) = parsed.request_id.as_deref() else { return invalid(id, "requestId is required"); };
    let entry = match store.requests.pending(request_id) {
        Ok(entry) => entry,
        Err(error) => return WsReply::err_with_code(id, error.code(), error.to_string()),
    };
    // Before a rule is saved or the permission is answered.
    if let Some(reply) = super::dispatch::approve_capability_refusal(&id, env) {
        return reply;
    }
    let (option, edited) = if request == "crew_request_edit" {
        let Some(text) = parsed.text.as_deref() else { return invalid(id, "text is required"); };
        if text.trim().is_empty() || text.len() > crate::crew::draft::MAX_DRAFT_BYTES { return invalid(id, "text must contain 1 to 8192 bytes"); }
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
    let label = parsed.label.as_deref();
    let by = device.as_ref().map(|(id, _)| id.clone());
    // The rule must be saved before the tool is allowed: a rule that cannot
    // be saved (read-only crew.json, rule cap, write failure) answers nothing.
    // It is on only once the answer counted.
    let new_rule = if edited { None } else {
        match store.save_rule_off(&entry, label, by.clone()) {
            Ok(new_rule) => new_rule,
            Err(error) => return WsReply::err_with_code(id, error.code(), error.to_string()),
        }
    };
    let response = json!({"requestId": request_id, "agentId": entry.agent_id, "optionId": option});
    let reply = handle_respond_permission(id.clone(), &response, &env.relay, env.connection_id).await;
    let missed = if !reply.ok {
        Some(reply)
    } else if store.requests.is_expired(request_id) {
        Some(invalid(id.clone(), "request expired before its response could be handed off"))
    } else { None };
    if let Some(missed) = missed {
        // It lets nothing through, so one that stays only stands in the list.
        if let Some(Err(error)) = new_rule.map(|rule| store.drop_rule_left_off(&rule)) {
            log::warn!("[crew-approvals] the rule of an answer that did not count is still there, switched off: {error}");
        }
        return missed;
    }
    let rule = (!edited).then(|| store.rule_from_request(&entry, label, by));
    if store.requests.answer(request_id, option, device, parsed.text.as_deref().filter(|_| edited)).is_err() {
        log::warn!("[crew-approvals] permission answered but attribution could not be saved");
    }
    match rule {
        Some(Ok(rule)) => {
            answer_what_waits(env);
            return WsReply::ok(id, Some(json!({"rule": rule})));
        }
        Some(Err(error)) => {
            log::error!("[crew-approvals] the rule of an answer could not be turned on: {error}");
            return WsReply::err_with_code(id, error.code(), "the request was allowed this once, but its rule could not be turned on: turn it on in Approvals");
        }
        None => {}
    }
    if let Some(draft) = entry.draft.clone() { store.requests.keep_draft(request_id, draft); }
    crate::crew::follow_up::queue_edit(&env.acp, &env.relay, &store, &entry.session_id);
    WsReply::ok(id, Some(store.requests.view()))
}

fn invalid(id: String, message: &str) -> WsReply {
    WsReply::err_with_code(id, "VALIDATION_ERROR", message)
}

#[cfg(test)]
#[path = "crew_approvals_tests.rs"]
mod tests;
