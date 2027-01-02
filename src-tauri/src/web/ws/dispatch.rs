//! Request routing: the post-auth `route_request` match and the connection
//! subscription cleanup. The pre-auth gate, capability check and executor
//! hand-off live in `relay::conn`.

use super::*;

pub(super) async fn cleanup_connection_subscriptions(
    relay: &Arc<WsRelaySink>,
    subscriptions: &Subscriptions,
) {
    let subscriptions = subscriptions.take_all();
    let session_count = subscriptions.len();
    // A pending approval or question outlives its subscribers: dropping the
    // last subscriber changes nothing about the ticket, so this only unsubscribes.
    for (session_id, client_id) in subscriptions {
        relay.unsubscribe(&session_id, client_id);
    }
    info!(
        target: "termul::web::ws",
        session_count,
        "connection subscriptions cleaned up"
    );
}

/// The approve capability check shared by agent permission tickets and host
/// tickets. `Write` is enforced before dispatch; this adds the live registry
/// capability for signed device principals. Host-local always may approve and
/// legacy principals keep their previous behavior. The helper itself lives in
/// `auth::devices` so the durable-approval commands can call the same rule.
/// Ledgered approval commands are refused before `execute_request` records
/// them, so a later resend does not replay `APPROVE_NOT_ALLOWED`.
pub(super) fn approve_before_ledger(request: &WsRequest, env: &HandlerEnv) -> Option<WsReply> {
    match request.type_.as_str() {
        "respond_permission"
        | "crew_request_edit"
        | "crew_request_check"
        | "crew_rule_from_request"
        | "answer_mcp_install" => approve_capability_refusal(&request.id, env),
        // Turning a rule off, or deleting it, only makes approval stricter.
        "crew_rule_set_enabled" if request.payload["enabled"].as_bool() == Some(true) => {
            approve_capability_refusal(&request.id, env)
        }
        // An offer that is refused makes no rule.
        "crew_rule_offer_answer" if !super::crew_offers::keeps_asking(&request.payload) => {
            approve_capability_refusal(&request.id, env)
        }
        "crew_initiative_set" if super::crew_initiative::lets_act(&request.payload) => {
            approve_capability_refusal(&request.id, env)
        }
        _ => None,
    }
}

/// The principal whose approve capability counts. A signed socket that also
/// proved host-local is the host's own app, which always may approve,
/// whatever its registry row says.
pub(in crate::web::ws) fn approving_principal(
    env: &HandlerEnv,
) -> Option<crate::web::auth::principal::DevicePrincipal> {
    if env.browser_principal.get().is_some_and(|name| name == "host-local") {
        return None;
    }
    env.principal.get().cloned()
}

pub(in crate::web::ws) fn approve_capability_refusal(id: &str, env: &HandlerEnv) -> Option<WsReply> {
    let principal = approving_principal(env)?;
    // Host-local and legacy principals keep the write check they already passed.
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

/// Route one validated post-auth request to its handler and return the reply.
/// The caller has already passed the pre-auth gate and the required-capability
/// check; `authenticate` is idempotent here.
///
/// The ACP command types (`create_session`, `cancel_prompt`, …) forward to
/// `AcpManager` (Story 1.8); `respond_permission` routes through the Story 1.7
/// rendezvous; OS-cap requests → `unsupported`; unknown types →
/// `not_implemented`. `send_prompt` is NOT routed here: its reply is deferred
/// (accept now, complete on its own task), so `relay::conn::run_request`
/// handles it.
pub(super) async fn route_request(req: WsRequest, env: &HandlerEnv) -> WsReply {
    let id = req.id.clone();
    let acp = &env.acp;
    let relay = &env.relay;
    let registry = &env.registry;
    let out_tx = &env.out_tx;
    let subscribed_clients = &*env.subscriptions;
    let history_mode = env.history_mode;
    let acp_catalog = env.acp_catalog.as_ref();
    let acp_install = env.acp_install.as_ref();
    let store = env.store.as_ref();
    let identity = env.identity.get();
    match req.type_.as_str() {
        "authenticate" => {
            // Idempotent re-auth — accept and succeed.
            WsReply::ok(id, Some(json!({})))
        }
        // A signed device is answered by the connection's device gate before
        // dispatch; a legacy or host-local socket has no registry approval to
        // poll.
        "get_auth_status" => WsReply::err_with_code(
            id,
            "AUTH_NOT_A_DEVICE",
            "this connection does not carry a signed device",
        ),
        // Application-level heartbeat: a client-emitted `ping` request keeps
        // the keepalive watchdog (`last_activity`) fresh through proxies that
        // strip WS-level Ping/Pong control frames (Cloudflare tunnels, etc.).
        // The read loop stamps `last_activity` on every inbound text frame
        // before routing, so this handler only needs to round-trip a reply so
        // the client's request promise resolves (no timeout).
        "ping" => WsReply::ok(id, Some(json!({}))),
        "pairing.create" => handle_pairing_create(id, &req.payload, env).await,
        "push.config" => super::push::handle_push(id, "push.config", &req.payload, env).await,
        "push.subscribe" => super::push::handle_push(id, "push.subscribe", &req.payload, env).await,
        "push.unsubscribe" => super::push::handle_push(id, "push.unsubscribe", &req.payload, env).await,
        "devices.list" => handle_devices_list(id, &req.payload, env).await,
        "devices.revoke" => handle_devices_revoke(id, &req.payload, env).await,
        "devices.approve" => handle_devices_approve(id, &req.payload, env).await,
        "devices.reject" => handle_devices_reject(id, &req.payload, env).await,
        "devices.set_access" => handle_devices_set_access(id, &req.payload, env).await,
        "device_set_can_approve" => handle_device_set_can_approve(id, &req.payload, env).await,
        "devices.restore" => handle_devices_restore(id, &req.payload, env).await,
        "devices.forget" => handle_devices_forget(id, &req.payload, env).await,
        "devices.request_changes" => handle_devices_request_changes(id, &req.payload, env).await,
        "connect.status" => handle_connect_status(id, env).await,
        "connect.link" => handle_connect_link(id, &req.payload, env).await,
        "connect.unlink" => handle_connect_unlink(id, env).await,
        "connect.settings" => handle_connect_settings(id, &req.payload, env).await,
        "connect.github_repos" => handle_connect_github_repos(id, env).await,
        "projects.ensure_repo" => handle_ensure_github_repo(id, &req.payload, env).await,
        // Served by the read loop (`relay::conn`), which knows the peer; a
        // request reaching here came another way and has none.
        "http.invoke" => WsReply::err_with_code(
            id,
            crate::web::router::http_bridge::UNAVAILABLE_CODE,
            "http.invoke is served only on a /ws connection",
        ),
        "subscribe" => handle_subscribe(id, &req.payload, relay, out_tx, subscribed_clients).await,
        "list_persisted_sessions" => {
            handle_list_persisted_sessions(id, relay, history_mode).await
        }
        // CAP-11: host-owned session delete (desktop parity with the
        // `acp_history_delete` Tauri command) — removes the persisted record
        // and tells every `chat_history` watcher the index changed.
        "delete_session" => {
            handle_delete_session(id, &req.payload, relay, acp, history_mode).await
        }
        "rename_session" => handle_rename_session(id, &req.payload, relay, history_mode).await,
        "open_persisted_session" => {
            handle_open_persisted_session(
                id,
                &req.payload,
                relay,
                out_tx,
                subscribed_clients,
                history_mode,
            )
            .await
        }
        "get_session_payload" => {
            handle_get_session_payload(id, &req.payload, relay, history_mode).await
        }
        "get_session_payload_tail" => {
            handle_get_session_payload_tail(id, &req.payload, relay, history_mode).await
        }
        "get_session_payload_before" => {
            handle_get_session_payload_before(id, &req.payload, relay, history_mode).await
        }
        "recover_session_snapshot" => {
            handle_recover_session_snapshot(
                id,
                &req.payload,
                relay,
                out_tx,
                subscribed_clients,
                history_mode,
            )
            .await
        }
        // R2: lightweight server-authoritative replay cursor (no snapshot).
        // Unlike `recover_session_snapshot` (which re-registers a
        // subscription), this only returns `{ sessionId, watermark }` so a
        // refreshed transport seeds `lastSeq` before its first subscribe.
        "get_session_cursor" => {
            handle_get_session_cursor(id, &req.payload, relay, history_mode).await
        }
        // Story 1.7: `respond_permission` — route the browser's permission
        // decision through the server-side rendezvous (first-response-wins,
        // TOCTOU re-validation, at-most-one) to `AcpManager::respond_permission`,
        // which resolves the agent's `Responder` on the driver thread.
        "respond_permission" => {
            if let Some(reply) = approve_capability_refusal(&id, env) {
                reply
            } else if crate::web::PermissionRendezvous::is_host_ticket(
                req.payload["requestId"].as_str().unwrap_or_default(),
            ) {
                handle_respond_host_ticket(id, &req.payload, env)
            } else {
                let reply = handle_respond_permission(id, &req.payload, relay, env.connection_id).await;
                if reply.ok {
                    if let Some(store) = crate::crew::installed() {
                        let request_id = req.payload["requestId"].as_str().unwrap_or_default();
                        let option = req.payload["optionId"].as_str().map(str::to_string);
                        if store.requests.answer(request_id, option, super::crew_approvals::approval_device(env), None).is_err() {
                            log::warn!("[crew-approvals] device attribution could not be saved");
                        }
                    }
                }
                relay.refresh_pending_chat_activity();
                reply
            }
        }
        "browser_stop" => handle_browser_stop(id, &req.payload, env),
        // Issue #411: `answer_question` — route the browser's structured-question
        // answer through the server-side question rendezvous (first-response-wins,
        // TOCTOU re-validation) to `AcpManager::answer_question`, which resolves
        // the agent's `Responder` on the driver thread.
        "answer_question" => {
            let reply = handle_answer_question(id, &req.payload, relay, env.connection_id).await;
            relay.refresh_pending_chat_activity();
            reply
        }
        "answer_mcp_install" => handle_answer_mcp_install(id, &req.payload, env),
        // Story 1.8: ACP command forwarding → `AcpManager`. The streaming events
        // (`message_chunk`, `tool_call`, `prompt_complete`, `session_created`,
        // `config_options_update`, …) flow back automatically through the
        // existing `fan_out` → `WsRelaySink::emit` → WS frame → store pipeline.
        "create_session" => {
            // Trusting a folder lets the agent run what the folder configures.
            // Serde also reads a struct from an array, which has no named field.
            let trusts = req.payload["trustWorkspace"] == true || req.payload.is_array();
            match trusts.then(|| approve_capability_refusal(&id, env)).flatten() {
                Some(refusal) => refusal,
                None => {
                    handle_create_session(id, &req.payload, acp, registry, req.command_id.clone())
                        .await
                }
            }
        }
        "load_session" | "resume_session" if codex_reopen::may_continue(&req.payload) => {
            codex_reopen::handle_reopen_or_continue(id, &req.type_, &req.payload, acp, relay).await
        }
        "load_session" => handle_load_session(id, &req.payload, acp).await,
        "resume_session" => handle_resume_session(id, &req.payload, acp).await,
        "close_session" => handle_close_session(id, &req.payload, acp).await,
        "dispose_ephemeral_session" => {
            handle_dispose_ephemeral_session(id, &req.payload, acp, relay, subscribed_clients).await
        }
        "list_sessions" => handle_list_sessions(id, &req.payload, env).await,
        // Story 8: promote a backend-ephemeral warm-pool session to durable
        // (register persistence metadata + clear the ephemeral mark).
        "promote_session" => handle_promote_session(id, &req.payload, acp).await,
        "register_discovered_session" => {
            handle_register_discovered_session(id, &req.payload, acp, relay).await
        }
        "import_agent_session" => handle_import_agent_session(id, &req.payload, acp, relay).await,
        "fork_session" => {
            super::fork_session::handle_fork_session(
                id,
                &req.payload,
                acp,
                relay,
                registry,
                history_mode,
                req.command_id.clone(),
            )
            .await
        }
        // Watches (projects, chat-history index, agent roster, project file
        // changes, store keys, project terminal set): the full state now,
        // deltas under a contiguous revision after. A project's file watcher
        // is refcounted in `relay.fs_watches()`, released on `unwatch`,
        // connection close, or project archive/remove.
        "watch" => handle_watch(id, &req.payload, env),
        "unwatch" => handle_unwatch(id, &req.payload, env),
        "mark_chat_read" => handle_mark_chat_read(id, &req.payload, relay),
        // A chat's saved MCP server ids (`chat_mcp`); applies on its next open.
        "get_chat_mcp_servers" => handle_get_chat_mcp_servers(id, &req.payload, acp),
        "set_chat_mcp_servers" => handle_set_chat_mcp_servers(id, &req.payload, acp).await,
        // The canvas gateway's renderer leg (`canvas.rs`): mounts this
        // connection holds and its answers to forwarded canvas calls.
        // The browser pane (`browser_pane.rs`), served by `--browser-host`.
        pane if browser_pane::is_pane_request(pane) => {
            browser_pane::handle(id, pane, &req.payload, env).await
        }
        "canvas_mount" => handle_canvas_mount(id, &req.payload, env),
        "canvas_unmount" => handle_canvas_unmount(id, &req.payload, env),
        "canvas_reply" => handle_canvas_reply(id, &req.payload, env),
        // Project registry commands — one command service shared with the
        // HTTP routes and the desktop (`web::project_registry::commands`):
        // each validates, persists to the durable registry, then notifies.
        // Add / update / remove are idempotent by `projectId`; a remove or
        // archive of a busy project is refused `project_busy` unless
        // `cascade` is set. `set_default_project` is the only default change.
        "set_default_project" => handle_set_default_project(id, &req.payload, env).await,
        "add_project" => handle_add_project(id, &req.payload, env).await,
        "update_project" => handle_update_project(id, &req.payload, env).await,
        "remove_project" => handle_remove_project(id, &req.payload, env).await,
        "spawn_agent" => handle_spawn_agent(id, &req.payload, acp, req.command_id.clone()).await,
        // Claude Accounts: view, choose, add, rename, remove and link sign-in.
        "list_claude_accounts" => handle_list_claude_accounts(id, acp).await,
        "list_claude_usage" => handle_list_claude_usage(id, &req.payload, acp).await,
        "set_default_claude_account" => handle_set_default_claude_account(id, &req.payload, acp).await,
        "set_project_claude_account" => handle_set_project_claude_account(id, &req.payload, acp).await,
        "set_chat_claude_account" => handle_set_chat_claude_account(id, &req.payload, acp).await,
        "set_claude_auto_switch" => handle_set_claude_auto_switch(id, &req.payload, acp).await,
        "set_claude_resume" => handle_set_claude_resume(id, &req.payload, acp).await,
        "add_claude_account" => handle_add_claude_account(id, &req.payload, acp).await,
        "rename_claude_account" => handle_rename_claude_account(id, &req.payload, acp).await,
        "remove_claude_account" => handle_remove_claude_account(id, &req.payload, acp).await,
        // SSH profiles, keys, sessions and SFTP (`ssh.rs`), under the Tauri
        // command names; `host_local` connections only.
        t if SSH_WS_REQUESTS.contains(&t) => handle_ssh_request(id, t, &req.payload, env).await,
        // LAN listener, tunnel and remote token (`listeners.rs`);
        // `host_local` connections only.
        t if LISTENERS_WS_REQUESTS.contains(&t) => {
            handle_listeners_request(id, t, &req.payload, env).await
        }
        "start_claude_link_login" => handle_start_claude_link_login(id, &req.payload, acp).await,
        "finish_claude_link_login" => handle_finish_claude_link_login(id, &req.payload, acp).await,
        "cancel_claude_login" => handle_cancel_claude_login(id, &req.payload, acp).await,
        // `host_local` connections only (`ws_requirement`).
        "claude_account_login" => handle_claude_account_login(id, &req.payload, acp).await,
        // Codex Accounts. New names; the Claude handlers above are unchanged.
        "list_codex_accounts" => handle_list_codex_accounts(id, acp).await,
        "list_codex_usage" => handle_list_codex_usage(id, &req.payload, acp).await,
        "list_token_usage" => handle_list_token_usage(id, &req.payload, acp).await,
        "set_default_codex_account" => handle_set_default_codex_account(id, &req.payload, acp).await,
        "set_project_codex_account" => handle_set_project_codex_account(id, &req.payload, acp).await,
        "set_chat_codex_account" => handle_set_chat_codex_account(id, &req.payload, acp).await,
        "set_codex_auto_switch" => handle_set_codex_auto_switch(id, &req.payload, acp).await,
        "set_codex_resume" => handle_set_codex_resume(id, &req.payload, acp).await,
        "add_codex_account" => handle_add_codex_account(id, &req.payload, acp).await,
        "rename_codex_account" => handle_rename_codex_account(id, &req.payload, acp).await,
        "remove_codex_account" => handle_remove_codex_account(id, &req.payload, acp).await,
        "start_codex_account_login" => {
            handle_start_codex_account_login(id, &req.payload, acp, req.command_id.clone()).await
        }
        // Antigravity Accounts: the Codex Account surface for Google logins.
        "list_antigravity_accounts" => handle_list_antigravity_accounts(id, acp).await,
        "list_antigravity_usage" => handle_list_antigravity_usage(id, acp),
        "check_antigravity_usage" => handle_check_antigravity_usage(id, &req.payload, acp).await,
        "set_default_antigravity_account" => {
            handle_set_default_antigravity_account(id, &req.payload, acp).await
        }
        "set_project_antigravity_account" => {
            handle_set_project_antigravity_account(id, &req.payload, acp).await
        }
        "set_chat_antigravity_account" => {
            handle_set_chat_antigravity_account(id, &req.payload, acp).await
        }
        "set_antigravity_auto_switch" => {
            handle_set_antigravity_auto_switch(id, &req.payload, acp).await
        }
        "set_antigravity_resume" => handle_set_antigravity_resume(id, &req.payload, acp).await,
        "add_antigravity_account" => handle_add_antigravity_account(id, &req.payload, acp).await,
        "rename_antigravity_account" => {
            handle_rename_antigravity_account(id, &req.payload, acp).await
        }
        "remove_antigravity_account" => {
            handle_remove_antigravity_account(id, &req.payload, acp).await
        }
        "start_antigravity_account_login" => {
            handle_start_antigravity_account_login(id, &req.payload, acp, req.command_id.clone())
                .await
        }
        // CAP-6 / Story 8: host-owned ACP catalog resolution. The catalog
        // carries the host's OS/arch/runtime availability + per-agent
        // resolved `SupportedAcpAgentStatus`. The web client never probes
        // `@tauri-apps/plugin-os` or PATH locally — the host is the single
        // source of truth.
        "list_acp_catalog" => {
            handle_list_acp_catalog(id, &req.payload, acp_catalog, acp_install).await
        }
        "set_catalog_opt_in" => {
            handle_set_catalog_opt_in(id, &req.payload, acp_catalog).await
        }
        "fetch_acp_registry_snapshot" => {
            handle_fetch_acp_registry_snapshot(id, &req.payload, acp_catalog).await
        }
        "get_acp_agent_overlay" => handle_get_acp_agent_overlay(id, acp_catalog).await,
        // MCP catalog (spine AD-1): host-side paged search over the bundled
        // registry snapshot. Shares its service with `GET /mcp-catalog/search`.
        "search_mcp_catalog" => {
            mcp_catalog::handle_search_mcp_catalog(id, &req.payload).await
        }
        "get_mcp_catalog_status" => mcp_catalog::handle_get_mcp_catalog_status(id).await,
        "set_mcp_catalog_sync" => {
            mcp_catalog::handle_set_mcp_catalog_sync(id, &req.payload).await
        }
        "describe_mcp_install" => {
            mcp_catalog::handle_describe_mcp_install(id, &req.payload).await
        }
        "plan_mcp_install" => {
            mcp_catalog::handle_plan_mcp_install(id, &req.payload, env).await
        }
        "commit_mcp_install" => {
            mcp_catalog::handle_commit_mcp_install(id, &req.payload, env).await
        }
        "cancel_mcp_install" => {
            mcp_catalog::handle_cancel_mcp_install(id, &req.payload, env).await
        }
        "get_mcp_catalog_icon" => {
            mcp_catalog::handle_get_mcp_catalog_icon(id, &req.payload).await
        }
        // CAP-6 / Story 9: host-owned verified-atomic ACP install. The web
        // client installs a catalog agent through `install_acp_agent`; the
        // host resolves the agent by id from the catalog, downloads the HTTPS
        // archive, verifies sha256, extracts safely, atomically activates,
        // serializes per-agent, records the manifest, and returns
        // `{ command, args }`. The request is `{ agentId }` only; the host
        // never accepts browser-supplied URLs/commands/paths/args. Errors
        // carry SCREAMING_SNAKE_CASE codes byte-identical to the Tauri +
        // HTTP transports (via `WsReply::err_with_code`).
        "install_acp_agent" => {
            handle_install_acp_agent(id, &req.payload, acp_install).await
        }
        // Issue #613: server-side generic key-value store. The web client
        // routes its `persistenceApi` through these (replacing the per-browser
        // localStorage stub) so settings / layout / command history / SSH
        // profiles survive browser switches + server restarts.
        "store_read" => handle_store_read(id, &req.payload, store, identity, env.carrier).await,
        "store_write" => {
            handle_store_write(id, &req.payload, store, identity, env.carrier, relay).await
        }
        "store_delete" => {
            handle_store_delete(id, &req.payload, store, identity, env.carrier, relay).await
        }
        "store_migrate_legacy_device" => {
            handle_store_migrate_legacy_device(id, &req.payload, env).await
        }
        "kill_agent" => handle_kill_agent(id, &req.payload, acp).await,
        "list_agents" => handle_list_agents(id, acp).await,
        // CAP: ACP agent `authenticate` method (agent-advertised auth, e.g.
        // `pi_terminal_login`). Distinct from the WS connection `authenticate`
        // token gate — this runs the method on the host where the agent lives.
        "authenticate_agent" => handle_authenticate_agent(id, &req.payload, acp).await,
        "cancel_agent_auth" => cancel_agent_auth::handle_cancel_agent_auth(id, &req.payload, acp),
        "logout_agent" => handle_logout_agent(id, &req.payload, acp).await,
        "delete_agent_session" => handle_delete_agent_session(id, &req.payload, acp).await,
        "respond_elicitation" => {
            if req.payload.is_array() || crate::acp::vendor::approves(&req.payload["content"]) {
                if let Some(refusal) = approve_capability_refusal(&id, env) {
                    return refusal;
                }
            }
            let reply = handle_respond_elicitation(id, &req.payload, acp, relay).await;
            relay.refresh_pending_chat_activity();
            reply
        }
        // Paste-back half of the headless browser-auth flow
        // (spec-acp-terminal-auth): the client delivers the failed loopback
        // redirect URL; the host validates loopback-only then replays it.
        "acp_deliver_auth_redirect" => {
            handle_deliver_auth_redirect(id, &req.payload, acp).await
        }
        // CAP-2: host-authored durable agent-switch marker (desktop parity
        // with the `acp_record_agent_switch` Tauri command). The relay numbers
        // ONE `agent_switch` record, persists it and delivers it live under
        // the same seq — ONE durable record per switch.
        "record_agent_switch" => {
            handle_record_agent_switch(id, &req.payload, acp, relay, history_mode).await
        }
        "cancel_prompt" => handle_cancel_prompt(id, &req.payload, acp).await,
        "steer_prompt" => handle_steer_prompt(id, &req.payload, acp, relay).await,
        "stop_subagent" => handle_stop_subagent(id, &req.payload, acp).await,
        "subagent_settings_get" => handle_subagent_settings_get(id),
        "subagent_settings_set" => {
            let refusal = approve_capability_refusal(&id, env);
            handle_subagent_settings_set(id, &req.payload, refusal)
        }
        // Crew: the host-owned record of members and groups (`crate::crew`).
        "crew_requests" => {
            super::crew_approvals::handle_crew_approvals(id, &req.type_, &req.payload, env).await
        }
        "crew_rules" => {
            super::crew_approvals::handle_crew_approvals(id, &req.type_, &req.payload, env).await
        }
        "crew_always_asks" => {
            super::crew_approvals::handle_crew_approvals(id, &req.type_, &req.payload, env).await
        }
        "crew_request_edit" => {
            super::crew_approvals::handle_crew_approvals(id, &req.type_, &req.payload, env).await
        }
        "crew_request_check" => {
            super::crew_approvals::handle_crew_approvals(id, &req.type_, &req.payload, env).await
        }
        "crew_rule_set_enabled" => {
            super::crew_approvals::handle_crew_approvals(id, &req.type_, &req.payload, env).await
        }
        "crew_rule_delete" => {
            super::crew_approvals::handle_crew_approvals(id, &req.type_, &req.payload, env).await
        }
        "crew_rule_from_request" => {
            super::crew_approvals::handle_crew_approvals(id, &req.type_, &req.payload, env).await
        }
        "crew_addresses" => super::crew_addresses::handle_crew_addresses(id, req.payload).await,
        "crew_address_forget" => super::crew_addresses::handle_crew_address_forget(id, req.payload).await,
        "crew_rule_offers" => super::crew_offers::handle_crew_offers(id, &req.type_, &req.payload, env),
        "crew_rule_offer_answer" => super::crew_offers::handle_crew_offers(id, &req.type_, &req.payload, env),
        "crew_done_alone" => super::crew_offers::handle_crew_offers(id, &req.type_, &req.payload, env),
        "crew_skill_get" => {
            super::crew_skills::handle_crew_skills(id, &req.type_, req.payload).await
        }
        "crew_skill_write" => {
            super::crew_skills::handle_crew_skills(id, &req.type_, req.payload).await
        }
        "crew_skill_set" => {
            super::crew_skills::handle_crew_skills(id, &req.type_, req.payload).await
        }
        "crew_skill_answer" => {
            super::crew_skills::handle_crew_skills(id, &req.type_, req.payload).await
        }
        "crew_skill_undo" => {
            super::crew_skills::handle_crew_skills(id, &req.type_, req.payload).await
        }
        "crew_skill_file" => {
            super::crew_skills::handle_crew_skills(id, &req.type_, req.payload).await
        }
        "crew_skill_give" => {
            super::crew_skills::handle_crew_skills(id, &req.type_, req.payload).await
        }
        "crew_skill_delete" => {
            super::crew_skills::handle_crew_skills(id, &req.type_, req.payload).await
        }
        "crew_routines" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_routine_runs" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_routine_save" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_routine_approve" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_routine_set_enabled" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_routine_seen" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_routine_run_now" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_routine_cancel_run" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_routine_delete" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_routine_ask" => {
            super::crew_routines::handle_crew_routines(id, &req.type_, &req.payload, env).await
        }
        "crew_initiative" => {
            super::crew_initiative::handle_crew_initiative(id, &req.type_, &req.payload, env).await
        }
        "crew_initiative_set" => {
            super::crew_initiative::handle_crew_initiative(id, &req.type_, &req.payload, env).await
        }
        "crew_look_save" => {
            super::crew_initiative::handle_crew_initiative(id, &req.type_, &req.payload, env).await
        }
        "crew_look_delete" => {
            super::crew_initiative::handle_crew_initiative(id, &req.type_, &req.payload, env).await
        }
        "crew_idea_start" => {
            super::crew_initiative::handle_crew_initiative(id, &req.type_, &req.payload, env).await
        }
        "crew_idea_answer" => {
            super::crew_initiative::handle_crew_initiative(id, &req.type_, &req.payload, env).await
        }
        "crew_topic_unmute" => {
            super::crew_initiative::handle_crew_initiative(id, &req.type_, &req.payload, env).await
        }
        "crew_app_checks" => {
            super::crew_app_checks::handle_crew_app_checks(id, &req.type_, &req.payload).await
        }
        "crew_app_sample" => {
            super::crew_app_checks::handle_crew_app_checks(id, &req.type_, &req.payload).await
        }
        "crew_page_try" => {
            super::crew_pages::handle_crew_pages(id, &req.type_, &req.payload).await
        }
        "crew_page_look" => {
            super::crew_pages::handle_crew_pages(id, &req.type_, &req.payload).await
        }
        "crew_list" => handle_crew_list(id),
        "crew_member_upsert" => {
            let refusal = approve_capability_refusal(&id, env);
            handle_crew_member_upsert(id, &req.payload, acp, refusal).await
        }
        "crew_picture_add" => super::crew_pictures::handle_crew_picture_add(id, req.payload).await,
        "crew_picture_get" => super::crew_pictures::handle_crew_picture_get(id, req.payload).await,
        "crew_folder_add" => {
            super::crew_folders::handle_crew_folder_add(id, req.payload, env).await
        }
        "crew_folder_remove" => {
            super::crew_folders::handle_crew_folder_remove(id, req.payload, env).await
        }
        "crew_projects_set" => {
            super::crew_projects::handle_crew_projects_set(id, req.payload, env).await
        }
        "crew_member_memory" => {
            handle_crew_member_memory(id, &req.type_, &req.payload).await
        }
        "crew_member_memory_add" => {
            handle_crew_member_memory(id, &req.type_, &req.payload).await
        }
        "crew_member_memory_everywhere" => {
            handle_crew_member_memory(id, &req.type_, &req.payload).await
        }
        "crew_member_memory_remove" => {
            handle_crew_member_memory(id, &req.type_, &req.payload).await
        }
        "crew_member_memory_tidy" => {
            super::crew_tidy::handle_crew_member_memory_tidy(id, &req.payload, env).await
        }
        "crew_remembered_set" => handle_crew_remembered_set(id, &req.payload).await,
        "crew_member_let_go" => handle_crew_member_let_go(id, &req.payload),
        "crew_group_upsert" => {
            let refusal = approve_capability_refusal(&id, env);
            handle_crew_group_upsert(id, &req.payload, refusal)
        }
        "crew_group_delete" => handle_crew_group_delete(id, &req.payload),
        "crew_turn_steps" => super::crew_steps::handle_crew_turn_steps(id, &req.payload).await,
        "crew_group_messages" => super::crew_rooms::handle_crew_rooms(id, &req),
        "crew_group_file" => super::crew_rooms::take_group_file(id, req.payload).await,
        "crew_group_send" => super::crew_rooms::handle_crew_rooms(id, &req),
        "crew_group_mark_read" => super::crew_rooms::handle_crew_rooms(id, &req),
        // A device that may not approve cannot say that a person looked: with
        // that a member may work without asking again.
        "crew_talk_seen" => match approve_capability_refusal(&id, env) {
            Some(refusal) => refusal,
            None => super::crew_rooms::handle_crew_rooms(id, &req),
        },
        "crew_message_take_back" => super::crew_rooms::handle_crew_rooms(id, &req),
        "crew_turn_stop" => super::crew_rooms::handle_crew_rooms(id, &req),
        "crew_turn_retry" => super::crew_rooms::handle_crew_rooms(id, &req),
        "crew_turn_continue" => super::crew_rooms::handle_crew_rooms(id, &req),
        "crew_work_answer" => super::crew_works::handle_crew_work_answer(id, &req),
        "crew_messenger_connect" => super::crew_messenger::handle_connect(id, &req.payload, env).await,
        "crew_messenger_set" => super::crew_messenger::handle_set(id, &req.payload, env),
        "crew_messenger_disconnect" => super::crew_messenger::handle_disconnect(id).await,
        "crew_handoffs" => super::crew_rooms::handle_crew_rooms(id, &req),
        "crew_set_paused" => handle_crew_set_paused(id, &req.payload),
        "crew_member_open_chat" => {
            let refusal = approve_capability_refusal(&id, env);
            handle_crew_member_open_chat(id, &req.payload, acp, refusal).await
        }
        "set_mode" => match super::approval_gate::set_mode_refusal(&id, &req.payload, env).await {
            Some(refusal) => refusal,
            None => handle_set_mode(id, &req.payload, acp).await,
        },
        "set_model" => handle_set_model(id, &req.payload, acp).await,
        "set_config_option" => {
            match super::approval_gate::set_config_option_refusal(&id, &req.payload, env).await {
                Some(refusal) => refusal,
                None => handle_set_config_option(id, &req.payload, acp).await,
            }
        }
        // Test hook: a handler that panics (the connection must be closed).
        #[cfg(test)]
        "panic_for_test" => panic!("handler panic injected by a test"),
        // OS caps (AC8): server-fulfilled; reject browser requests.
        t if is_os_fulfilled_cap(t) => WsReply::err(
            id,
            WsErrorCode::Unsupported,
            format!(
                "`{t}` is an OS-fulfilled cap; the server handles it locally (not relayed to the browser)"
            ),
        ),
        // Unknown request types: `not_implemented`. The message names the
        // offending type and nothing else — no stale epic references.
        _ => WsReply::err(
            id,
            WsErrorCode::NotImplemented,
            format!("`{}` is not implemented by this server", req.type_),
        ),
    }
}
