//! The model's agent and session commands on the host (`acp-api.ts` over the web transport):
//! `spawn_agent`, `create_session`, `kill_agent`, `authenticate_agent`, `promote_session`,
//! `dispose_ephemeral_session` and `record_agent_switch`, each answered back to the model as
//! `AgentCommandDone` or `AgentCommandFailed`, and the workspace effects an agent switch asks
//! for (the tab remap, the draft delete, its toasts).

use model::acp::{Effect, Event};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::sync::Pending;

/// The `record_agent_switch` fields of a switch marker.
const MARKER_FIELDS: [&str; 4] = ["fromConfigId", "toConfigId", "newSessionId", "summaryText"];

impl State {
    /// Runs an agent, session or switch effect; any other effect comes back.
    pub(crate) fn run_agent_command(&mut self, effect: Effect) -> Option<Effect> {
        let (kind, payload) = match &effect {
            Effect::SpawnAgent { config, project_id, session_id, .. } => (
                WsRequestType::SpawnAgent,
                self.with_project_env(json!({ "config": config, "projectId": project_id, "sessionId": session_id }), false),
            ),
            Effect::NewSession { agent_id, cwd, mcp_servers, ephemeral, promotable, project_id, additional_directories, session_kind, .. } => {
                let mut payload = json!({ "agentId": agent_id, "cwd": cwd, "mcpServers": mcp_servers, "ephemeral": ephemeral });
                // A quick chat's agent switch: the host keeps the chat's folder (`cwd`), or
                // mints one when it is empty.
                if session_kind.as_deref() == Some("quick") {
                    payload["kind"] = json!("quick");
                }
                if *promotable {
                    payload["promotable"] = json!(true);
                }
                if let Some(project_id) = project_id {
                    payload["projectId"] = json!(project_id);
                }
                if !additional_directories.is_empty() {
                    payload["additionalDirectories"] = json!(additional_directories);
                }
                if std::mem::take(&mut self.agent_auth.trust.grant_next) {
                    payload["trustWorkspace"] = json!(true);
                }
                self.mark_session_call(&effect, &mut payload);
                self.offer_trust_question(&mut payload, None);
                (WsRequestType::CreateSession, payload)
            }
            Effect::KillAgent { agent_id, .. } => (WsRequestType::KillAgent, json!({ "agentId": agent_id })),
            Effect::RespondElicitation { agent_id, request_id, action } => (
                WsRequestType::RespondElicitation,
                json!({ "agentId": agent_id, "requestId": request_id, "action": action }),
            ),
            Effect::Logout { agent_id } => (WsRequestType::LogoutAgent, json!({ "agentId": agent_id })),
            Effect::AnswerBrowserConsent { request_id, option_id, agent_id, .. } => (
                WsRequestType::RespondPermission,
                json!({ "agentId": agent_id, "requestId": request_id, "optionId": option_id }),
            ),
            Effect::Authenticate { agent_id, method_id, input, .. } => {
                let mut payload = json!({ "agentId": agent_id, "methodId": method_id });
                for (key, value) in input.as_ref().and_then(Value::as_object).into_iter().flatten() {
                    payload[key] = value.clone();
                }
                (WsRequestType::AuthenticateAgent, payload)
            }
            Effect::CloseAgentSession { agent_id, session_id } => {
                // `acpCloseSession`: the chat's session on its agent; the answer closes it here.
                let payload = json!({ "agentId": agent_id, "sessionId": session_id });
                self.command(WsRequestType::CloseSession, payload, Pending::SessionCommand(Box::new(effect)));
                return None;
            }
            // `acpDeleteAgentSession`, then `deleteSessionPayload` (`delete_session`): each
            // answer goes back to the model, which runs the next step of the delete.
            Effect::DeleteAgentSession { agent_id, session_id } => {
                let mut payload = json!({ "agentId": agent_id, "sessionId": session_id });
                self.mark_opencode_delete(session_id, &mut payload);
                self.command(WsRequestType::DeleteAgentSession, payload, Pending::SessionCommand(Box::new(effect)));
                return None;
            }
            Effect::DeleteSessionPayload { session_id } => {
                let payload = json!({ "sessionId": session_id });
                self.command(WsRequestType::DeleteSession, payload, Pending::SessionCommand(Box::new(effect)));
                return None;
            }
            // The tab goes (`removeTab`: the visible tree first, then a parked project's). The
            // row and GitHub links go only when the host confirms a delete
            // (`session_command_settled`), never on an index reload's close.
            Effect::CloseChatTab { session_id } => {
                let roots = std::iter::once(self.session.workspace.root()).chain(self.session.workspace.store.parked_trees.values().map(|tree| &tree.root));
                let tab = roots.flat_map(model::workspace::leaves).flat_map(|leaf| leaf.tabs.iter()).find_map(|tab| match tab {
                    model::workspace::Tab::AgentChat { id, session_id: shown, .. } if shown == session_id => Some(id.clone()),
                    _ => None,
                });
                if let Some(tab) = tab {
                    self.session.workspace.step(model::workspace::Event::RemoveTab(tab));
                }
                return None;
            }
            // `acpListSessions`: a read, outside the ledger.
            Effect::ListSessions { agent_id, cwd, cursor, project_id, .. } => {
                let payload = json!({ "agentId": agent_id, "cwd": cwd, "cursor": cursor, "projectId": project_id });
                self.call(WsRequestType::ListSessions, payload, Pending::Agent(Box::new(effect)));
                return None;
            }
            // `acpImportAgentSession`: the host captures the replayed history; `duplicate`
            // when the chat history has it.
            Effect::ImportAgentSession { agent_id, session_id, cwd, title, updated_at, project_id, .. } => {
                let mut payload = json!({ "agentId": agent_id, "sessionId": session_id, "cwd": cwd });
                for (key, value) in [("title", title.clone()), ("updatedAt", updated_at.map(|at| json!(at))), ("projectId", project_id.as_ref().map(|p| json!(p)))] {
                    if let Some(value) = value {
                        payload[key] = value;
                    }
                }
                if let Some((path, branch)) = self.import_worktree_of(cwd) {
                    payload["worktreePath"] = json!(path);
                    payload["worktreeBranch"] = json!(branch);
                }
                (WsRequestType::ImportAgentSession, payload)
            }
            Effect::PromoteSession { agent_id, session_id } => {
                (WsRequestType::PromoteSession, json!({ "agentId": agent_id, "sessionId": session_id }))
            }
            Effect::DisposeEphemeralSession { agent_id, session_id, .. } => {
                (WsRequestType::DisposeEphemeralSession, json!({ "agentId": agent_id, "sessionId": session_id }))
            }
            Effect::RecordAgentSwitch { session_id, marker, .. } => {
                let mut payload = json!({ "sessionId": session_id });
                for field in MARKER_FIELDS {
                    payload[field] = marker.get(field).cloned().unwrap_or(Value::Null);
                }
                (WsRequestType::RecordAgentSwitch, payload)
            }
            Effect::DeletePersisted { key } => {
                let key = self.device_key(key);
                self.call(WsRequestType::StoreDelete, json!({ "key": key }), Pending::Write(key.clone()));
                return None;
            }
            Effect::RemapChatTab { from, to } => {
                // A switch made here still has the message it sends in the composer: only the note goes along.
                if self.session.chat.acp.switches_here(from) && !self.session.chat.acp.in_account_handoff(from) { self.hand_on_note(from, to) } else { self.hand_on_typed(from, to) }
                log::info!("[chat] the tab of {from} now shows {to}");
                self.move_session_temps(from, to);
                self.move_session_card(from, to);
                self.keep_composer_focus(from, to);
                self.quick_chat_follows(from, to);
                // A quick chat has no tab, and the user may have just closed this one: the remap would add one.
                let tab = model::workspace::agent_chat_tab_id(from);
                if model::workspace::find_pane_containing_tab(self.session.workspace.root(), &tab).is_some() {
                    self.session.workspace.step(model::workspace::Event::RemapAgentChatSession(from.clone(), to.clone(), None));
                }
                return None;
            }
            Effect::DeleteSessionTempFiles { session_id, deleted, queued } => {
                self.delete_session_temps(session_id, *deleted, queued);
                // The chat closed: its worktree card and finished progress go with it.
                self.forget_session_card(session_id);
                return None;
            }
            Effect::RevealChatTab { session_id } => {
                self.session.workspace.step(model::workspace::Event::AddAgentChatTab(session_id.clone(), None));
                return None;
            }
            Effect::Toast { level, message, detail } => {
                let kind = match level.as_str() {
                    "error" => ui::overlay::ToastKind::Error,
                    "success" => ui::overlay::ToastKind::Success,
                    _ => ui::overlay::ToastKind::Warning,
                };
                self.toasts.push(self.now, kind, message, detail.as_deref());
                return None;
            }
            Effect::ActionResolved { value, .. } => {
                log::info!("[chat] action resolved: {value}");
                return None;
            }
            _ => return Some(effect),
        };
        log::info!("[chat] {kind:?}");
        self.command(kind, payload, Pending::Agent(Box::new(effect)));
        None
    }

    /// One confirmed delete of `session_id` settled (`pendingHistoryDeletes`' `finally`): its
    /// count drops by one and goes at zero. True when the delete was one the user confirmed.
    fn settle_delete(&mut self, session_id: &str) -> bool {
        let Some(count) = self.rail.deleting.get_mut(session_id) else { return false };
        *count -= 1;
        if *count == 0 {
            self.rail.deleting.remove(session_id);
        }
        true
    }

    /// The host's answer to a session close: the model finishes the close either way.
    pub(crate) fn session_command_settled(&mut self, effect: Effect, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(reply) => {
                // The history is gone: a delete the user confirmed drops its row and GitHub
                // links, then the model closes the tab.
                if let Effect::DeleteSessionPayload { session_id } = &effect
                    && self.settle_delete(session_id)
                {
                    self.session.chats.remove(session_id);
                    #[cfg(not(target_arch = "wasm32"))]
                    crate::thread_window::native::end_chat(self, session_id);
                    self.remove_offline_cached_chat(session_id);
                    self.github_unlink_chat(session_id);
                }
                self.acp_step(Event::SessionCommandDone(effect, reply.unwrap_or(Value::Null)));
            }
            Err(e) => {
                log::warn!("[chat] a session close or delete was refused: {}", e.code);
                // `deleteConversation`'s failure toast: the row stays, so say why.
                if let Effect::DeleteSessionPayload { session_id } = &effect {
                    self.settle_delete(session_id);
                    self.toast_error("Could not delete that chat. Try again.", "");
                }
                if let Effect::DeleteAgentSession { session_id, .. } = &effect {
                    self.opencode_delete_failed(session_id, &e.message);
                }
                self.acp_step(Event::SessionCommandFailed(effect, e.message));
            }
        }
    }

    /// The host's answer to an agent, session or switch command.
    pub(crate) fn agent_command_settled(&mut self, effect: Effect, result: Result<Option<Value>, WsError>) {
        self.codex_reopen_settled(&effect, &result);
        match &result {
            Err(e) if self.hold_command_for_trust(&effect, e) => return,
            Err(_) => {}
            Ok(reply) => {
                self.end_command_trust_retry(&effect);
                self.note_held_back_session(&effect, reply.as_ref());
            }
        }
        if let Effect::DisposeEphemeralSession { session_id, .. } = &effect {
            self.forget_oneshot_session(session_id);
        }
        let owner_lookup = matches!(effect, Effect::ListHostAgents { .. });
        let authenticate = matches!(effect, Effect::Authenticate { .. });
        let sign_in_response = match &effect {
            Effect::RespondElicitation { agent_id, request_id, action } => Some((agent_id.clone(), request_id.clone(), action.clone())),
            _ => None,
        };
        let account_sign_in = if let Effect::Authenticate { agent_id, .. } = &effect {
            if self.agent_auth_was_cancelled(agent_id, &result) {
                // The user stopped it: nothing to report.
                self.accounts_ui.auth_rejection = true;
                self.acp_step(Event::AgentCommandFailed(effect, "Sign-in was cancelled.".to_owned(), None));
                self.accounts_ui.auth_rejection = false;
                return;
            }
            let outcome = result.as_ref().map(|_| ()).map_err(|e| e.message.clone());
            // An account dialog's sign-in, else the picker's; each settles only its own.
            self.accounts_agent_auth_settled(agent_id, outcome.clone()) || {
                self.selector_sign_in_settled(agent_id, outcome);
                false
            }
        } else if let Effect::Logout { agent_id } = &effect {
            self.codex_logged_out(agent_id, result.as_ref().map(|_| ()).map_err(|e| e.message.clone()))
        } else {
            false
        };
        match result {
            Ok(reply) => {
                let reply = reply.unwrap_or(Value::Null);
                self.follow_created_session(&effect, &reply);
                self.acp_step(Event::AgentCommandDone(effect, reply));
            }
            Err(e) => {
                self.note_claude_signed_out(&e);
                if authenticate {
                    log::warn!("[chat] an agent authenticate was refused: {}", e.code);
                } else {
                    log::warn!("[chat] an agent command was refused: {}: {}", e.code, e.message);
                }
                if let Some((agent_id, request_id, action)) = sign_in_response {
                    if action == "accept" {
                        self.agent_auth_forget_accept(&agent_id, &request_id);
                    }
                    let name = self.agent_auth_name(&agent_id);
                    let toast = if action == "accept" {
                        format!("{name} did not get the sign-in confirmation. Try signing in again.")
                    } else {
                        format!("Could not cancel the {name} sign-in.")
                    };
                    self.toasts.push(self.now, ui::overlay::ToastKind::Error, toast, None);
                    self.agent_auth.response_rejection = true;
                }
                self.accounts_ui.auth_rejection = account_sign_in;
                self.acp_step(Event::AgentCommandFailed(effect, e.message, Some(e.code)));
                self.accounts_ui.auth_rejection = false;
                self.agent_auth.response_rejection = false;
            }
        }
        if owner_lookup {
            self.settle_deferred_history_follows();
        }
    }

    /// A durable session the model created or promoted is followed live, as the web transport
    /// subscribes after `create_session`; its tab then shows the model's transcript, not a
    /// fresh read of its history.
    fn follow_created_session(&mut self, effect: &Effect, reply: &Value) {
        let session_id = match effect {
            Effect::NewSession { ephemeral: false, .. } => reply.get("sessionId").and_then(Value::as_str).map(str::to_owned),
            Effect::PromoteSession { session_id, .. } => Some(session_id.clone()),
            _ => None,
        };
        if let Some(session_id) = session_id {
            self.follow_session(&session_id);
        }
    }
}
