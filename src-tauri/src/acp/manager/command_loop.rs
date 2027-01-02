use super::*;

use std::collections::BTreeMap;

use super::import_load::{KeptRequest, ReopenLimit};
use super::import_steps::finish_history_import;
use super::option_ack::options_after_ack;
use super::option_restore::{publish_approval_options, recorded_options};

use crate::acp::legacy_models::{
    advertises_model_config_option, resolve_models, send_legacy_set_model,
};
use agent_client_protocol::v1::schema::PromptResponse;
use agent_client_protocol::{JsonRpcMessage as _, JsonRpcResponse as _};
use futures::future::Either;

use crate::acp::provider_errors::is_oauth_refresh_lock_error;
use crate::acp::session::{ClosingReservation, PendingElicitation};
use crate::telemetry::agent_usage::FinishedTurn;
use crate::telemetry::catalog::{AgentFailureClass, AgentStage};

/// Delay before resending a prompt the agent rejected with the transient
/// cross-process OAuth refresh lock error (issue #1471). 10 s gives the winning
/// process time to finish its refresh (observed ~40 s) while the losing turn
/// keeps its single-flight admission.
const REFRESH_LOCK_RETRY_DELAY: Duration = Duration::from_secs(10);
/// Total time a prompt keeps retrying the OAuth refresh lock error. Covers the
/// winner's refresh (~40 s observed) and Claude's 60 s stale-lock reclaim with
/// margin; past it the turn fails with the agent's own wording.
const REFRESH_LOCK_RETRY_BUDGET: Duration = Duration::from_secs(90);

/// Test override for `(retry_delay, retry_budget)`: real-loop tests shrink the
/// retry cadence and budget so recovery, exhaustion, and cancel tests finish in
/// milliseconds. `None` (the default everywhere outside tests) keeps the
/// production timings.
#[cfg(test)]
static REFRESH_LOCK_RETRY_OVERRIDE: std::sync::LazyLock<
    parking_lot::Mutex<Option<(Duration, Duration)>>,
> = std::sync::LazyLock::new(|| parking_lot::Mutex::new(None));

fn refresh_lock_retry_policy() -> (Duration, Duration) {
    #[cfg(test)]
    {
        REFRESH_LOCK_RETRY_OVERRIDE
            .lock()
            .unwrap_or((REFRESH_LOCK_RETRY_DELAY, REFRESH_LOCK_RETRY_BUDGET))
    }
    #[cfg(not(test))]
    {
        (REFRESH_LOCK_RETRY_DELAY, REFRESH_LOCK_RETRY_BUDGET)
    }
}

/// Set the in-process OAuth-lock retry `(delay, budget)` override (test-only).
#[cfg(test)]
pub(super) fn set_oauth_lock_retry_override(policy: Option<(Duration, Duration)>) {
    *REFRESH_LOCK_RETRY_OVERRIDE.lock() = policy;
}

/// The agent driver's main loop: complete `initialize`, then service commands
/// until shutdown. Runs concurrently with the connection's dispatch actors.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_command_loop(
    cx: ConnectionTo<Agent>,
    mut command_rx: mpsc::UnboundedReceiver<AcpCommand>,
    init_tx: oneshot::Sender<Result<InitOutcome, InitFailure>>,
    sinks: Vec<Arc<dyn EventSink>>,
    host_plan_server: Arc<crate::acp::host_mcp::parent::HostPlanServer>,
    agent_id: AgentId,
    driver_state: Arc<Mutex<DriverState>>,
    spawned: Arc<AtomicBool>,
    allow_terminal: bool,
    persistence: Option<Arc<SessionPersistence>>,
    profile: AgentRuntimeProfile,
    terminals: Arc<Mutex<crate::acp::terminal::TerminalRegistry>>,
) -> Result<(), agent_client_protocol::Error> {
    // Step 1: handshake, bounded by the profile's init budget
    // (`initialize_timeout`: 30s, longer for slow-starting agents) so a silent agent can never
    // wedge `acp_spawn_agent` forever (H1). On timeout we report the failure
    // and return; returning ends `main_fn`, which tears the connection down and
    // kills the child via the SDK's `ChildGuard`.
    if profile.native_subagents {
        log::info!("[acp] agent {agent_id}: advertising native subagent sessions");
    }
    let suggestions = super::prompt_suggestions::enabled_for(&agent_id);
    let init_message = match super::session_ext::with_cursors(host_initialize(allow_terminal, profile.native_subagents, suggestions), &driver_state) {
        Ok(message) => super::codex_gateway::advertise(&agent_id, message),
        Err(error) => {
            let _ = init_tx.send(Err(InitFailure {
                message: error.clone(),
                class: None,
            }));
            return Err(agent_client_protocol::Error::internal_error().data(error));
        }
    };
    // #2950: cold-start boundary timing (initialize round trip).
    let init_started = std::time::Instant::now();
    let init_outcome = tokio::time::timeout(
        profile.init_timeout,
        cx.send_request(init_message).block_task(),
    )
    .await;
    let init_ms = init_started.elapsed().as_millis();
    let (supports_session_close, supports_session_list, api_key_shapes, channel) = match init_outcome {
        Ok(Ok(value)) => {
            let channel = Channel::of(&value);
            let mut response = match InitializeResponse::deserialize(&value) {
                Ok(response) => response,
                Err(error) => {
                    let message = format!("initialize response was not valid ACP: {error}");
                    let _ = init_tx.send(init_failure(&message, AgentFailureClass::Protocol));
                    return Err(agent_client_protocol::Error::internal_error().data(message));
                }
            };
            if response.protocol_version != ProtocolVersion::V1 {
                let message = format!(
                    "This agent requires ACP protocol version {:?}. Troupe supports version 1.",
                    response.protocol_version
                );
                log::warn!("[acp] agent {agent_id} {message}");
                let _ = init_tx.send(init_failure(&message, AgentFailureClass::Protocol));
                return Err(agent_client_protocol::Error::internal_error().data(message));
            }
            // Propagate the FULL advertised auth methods (opaque
            // id/name/optional description) so the renderer can offer a Sign-in
            // action and call `authenticate(methodId)` before `session/new`.
            // Every advertised method is forwarded; no agent-type filtering.
            let mut auth_methods = to_auth_method_infos(&response.auth_methods);
            mark_env_var_methods(&mut auth_methods, &value);
            let api_key_shapes: HashMap<String, ApiKeyShape> = auth_methods
                .iter()
                .filter_map(|m| Some((m.id.clone(), m.api_key?)))
                .collect();
            let auth_method_ids: Vec<&str> = auth_methods.iter().map(|m| m.id.as_str()).collect();
            let session_caps = &response.agent_capabilities.session_capabilities;
            let supports_session_close = session_caps.close.is_some();
            let supports_session_list = session_caps.list.is_some();
            let supports_resume = session_caps.resume.is_some();
            let steering = super::steer::merge_steering_meta(
                &mut response.agent_capabilities,
                response.meta.as_ref(),
            );
            super::fork_launch::note_fork_support(&mut response.agent_capabilities, &value);
            log::info!(
                "[acp] agent {agent_id} initialized in {init_ms}ms: protocol={:?} auth_methods={:?} \
                 loadSession={} sessionCapabilities.list={} resume={} close={} steering={} contract={channel:?}",
                response.protocol_version,
                auth_method_ids,
                response.agent_capabilities.load_session,
                supports_session_list,
                supports_resume,
                supports_session_close,
                steering,
            );

            let agent_name = response.agent_info.as_ref().map(|info| info.name.as_str());
            let family = crate::acp::subagents::AgentFamily::from_agent_name(agent_name);
            if family != crate::acp::subagents::AgentFamily::Other {
                log::info!(
                    "[acp] agent {agent_id} is {family:?}: its subagent tool calls are mapped"
                );
            }
            driver_state.lock().subagent_records().set_agent(family);
            if crate::acp::subagents::native_prompt::sends_no_usage(agent_name) {
                driver_state.lock().subagent_records().set_no_native_usage();
            }
            super::claude_setup::note_agent(&driver_state, &profile, agent_name);
            super::opencode::note_agent(&driver_state, &agent_id);
            super::opencode_safety::note_agent(&driver_state, &agent_id, agent_name);
            super::session_ext::negotiate(&driver_state, &mut response.agent_capabilities, &value);
            super::codex_gateway::restore(&cx, &agent_id, &auth_methods).await;

            spawned.store(true, Ordering::Release);
            let _ = init_tx.send(Ok(InitOutcome {
                capabilities: response.agent_capabilities,
                auth_methods,
            }));
            (
                supports_session_close,
                supports_session_list,
                api_key_shapes,
                channel,
            )
        }
        Ok(Err(e)) => {
            let _ = init_tx.send(init_failure(&e.to_string(), AgentFailureClass::Error));
            return Err(e);
        }
        Err(_) => {
            let message = format!("initialize timed out after {:?}", profile.init_timeout);
            let _ = init_tx.send(init_failure(&message, AgentFailureClass::Timeout));
            return Err(agent_client_protocol::Error::internal_error().data(message));
        }
    };

    // Issue #784: let a pending `ask_user` keep this agent's turns from timing
    // out on idle while the user answers. Forgotten when the loop ends.
    host_plan_server.set_idle_signal(&agent_id.0, {
        let state = driver_state.clone();
        Arc::new(move |session_id: &str| state.lock().signal_idle(session_id))
    });
    let _idle_signal = IdleSignalGuard {
        server: host_plan_server.clone(),
        agent_id: agent_id.0.clone(),
    };

    // Step 2: command loop.
    //
    // Every agent→client *request* is dispatched via `cx.spawn` (not awaited
    // inline), so the loop returns to `command_rx.recv()` immediately. This is
    // the C1 fix: while any request is in flight, `RespondPermission` is still
    // serviced, so an agent that gates its reply on a permission decision can
    // never deadlock the loop. `recv()` is also always responsive to
    // `Shutdown` and to channel close, so `kill`/`kill_all` always make
    // progress (H1). Spawned tasks must return `Ok(())` and route protocol
    // errors through their reply channel — a spawned task that returns `Err`
    // would tear down the whole connection.
    while let Some(command) = command_rx.recv().await {
        match command {
            AcpCommand::Shutdown => break,
            AcpCommand::SessionExt(job) => job.run(&cx, &driver_state, persistence.as_ref(), &sinks, &agent_id),

            AcpCommand::NewSession {
                cwd,
                mcp_servers,
                stable_agent_namespace,
                runtime_agent_id,
                project_id,
                ephemeral,
                child_origin,
                worktree_path,
                worktree_branch,
                additional_directories,
                command_id,
                tool_allowlist,
                quick_chat_id,
                home_chat,
                started_by,
                quota_probe,
                throwaway,
                ask_rules,
                initial,
                reply,
            } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                let close_cx = cx.clone();
                let req_sinks = sinks.clone();
                let req_agent_id = agent_id.clone();
                let req_state = driver_state.clone();
                let req_persistence = persistence.clone();
                let contract_store = persistence.clone();
                spawn_request(&cx, slot, async move {
                    // #2950: cold-start boundary timing for session/new.
                    let new_started = std::time::Instant::now();
                    let mcp_server_count = mcp_servers.len();
                    let opened_with = OpenedWith {
                        rules: ask_rules,
                        directories: additional_directories.clone(),
                    };
                    let briefing =
                        Briefing::of(channel, &mcp_servers).filter(|_| child_origin.is_none());
                    let meta = super::opencode_safety::opening(&req_state, session_meta(&profile, ask_rules, tool_allowlist.as_ref()), &profile, &cwd, &mcp_servers, ephemeral, child_origin.as_ref(), ask_rules, tool_allowlist.as_ref());
                    let mut request = NewSessionRequest::new(cwd.clone())
                        .mcp_servers(mcp_servers)
                        .additional_directories(additional_directories);
                    let meta = super::session_ext::new_session_meta(meta, &req_state, throwaway);
                    if let Some(meta) = meta {
                        request = request.meta(meta);
                    }
                    let timeout = session_new_timeout();
                    log::debug!(
                        "[acp] {req_agent_id} session/new sent, awaiting reply (timeout {timeout:?})"
                    );
                    match tokio::time::timeout(timeout, super::initial_options::send_with_options(&req_cx, request, briefing.as_ref(), &initial))
                        .await
                    {
                        Ok(Ok(sent)) => {
                            let agent_ms = sent.agent_elapsed.as_millis();
                            // Issue #822: `response` is the typed result parsed from
                            // the raw JSON-RPC value; `legacy` is the top-level
                            // `models` field the typed schema drops.
                            let response = sent.response;
                            let resolved =
                                resolve_models(response.config_options.as_deref(), sent.legacy);
                            let session_id = SessionId::from(response.session_id);
                            super::session_ext::opened_new(&req_state, &session_id.0, throwaway);
                            // Story 8: the registration metadata is built once —
                            // durable sessions register immediately; ephemeral
                            // sessions stash it on the driver state so a later
                            // `promote_session` registers it without trusting
                            // client-supplied fields.
                            // Story 16 (CAP-5): the session that CREATED its
                            // worktree consumes the host's launch note (once,
                            // branch must match). A model-switch session, a
                            // retry or a later chat in the same worktree never
                            // does, so only the creator may auto-rename.
                            let worktree_created = !ephemeral
                                && matches!(
                                    (worktree_path.as_deref(), worktree_branch.as_deref()),
                                    (Some(path), Some(branch))
                                        if crate::worktree::take_launch_created(path, branch)
                                );
                            let registration = SessionRegistration {
                                session_id: session_id.0.clone(),
                                stable_agent_namespace,
                                runtime_agent_id: Some(runtime_agent_id),
                                project_id,
                                cwd: PathBuf::from(&cwd),
                                worktree_path,
                                worktree_branch,
                                worktree_created,
                                command_id,
                                started_by,
                                model: resolved.models.as_ref().map(
                                    crate::acp::session_persistence::snapshot_from_model_state,
                                ),
                            };
                            if let (true, Some(persistence)) = (ephemeral, &req_persistence) {
                                persistence.note_temporary_session(&session_id.0);
                            }
                            if !ephemeral {
                                if let Some(persistence) = req_persistence {
                                    let registered =
                                        match (quick_chat_id.clone(), home_chat.clone()) {
                                            (Some(chat_id), _) => {
                                                persistence
                                                    .register_quick_session(
                                                        registration.clone(),
                                                        chat_id,
                                                    )
                                                    .await
                                            }
                                            (None, Some(home)) => {
                                                persistence
                                                    .register_home_session(
                                                        registration.clone(),
                                                        home,
                                                    )
                                                    .await
                                            }
                                            (None, None) => {
                                                persistence
                                                    .register_session(registration.clone())
                                                    .await
                                            }
                                        };
                                    if let Err(error) = registered {
                                        let _ = close_cx
                                            .send_request(CloseSessionRequest::new(&session_id))
                                            .block_task()
                                            .await;
                                        send_reply(
                                            &task_slot,
                                            Err(format!("failed to persist new session: {error}")),
                                        );
                                        return;
                                    }
                                    // Issue #836: the durable writer is now
                                    // installed — flush any events the relay
                                    // buffered while it was not (the agent's
                                    // first emits can beat registration, e.g.
                                    // opencode's `available_commands_update`),
                                    // so the JSONL keeps a contiguous seq run.
                                    for sink in &req_sinks {
                                        sink.note_session_registered(&session_id.0);
                                    }
                                }
                            }
                            // Record the session's workspace root so agent fs
                            // requests for this session can be sandboxed (H2).
                            {
                                let mut state = req_state.lock();
                                state.set_session_root(session_id.0.clone(), PathBuf::from(&cwd));
                                let controls = ReportedControls::opened(
                                    response.modes.as_ref(),
                                    response.config_options.as_deref(),
                                );
                                state.mode_switches().follow(&session_id.0, controls);
                                state.set_opened_with(&session_id.0, opened_with);
                                if let Some(briefing) = &briefing {
                                    state.note_opened(&session_id.0, briefing.told_by_new());
                                }
                                if !quota_probe {
                                    state
                                        .turn_models()
                                        .track(&session_id.0, resolved.models.as_ref());
                                }
                                if ephemeral {
                                    state.mark_ephemeral(session_id.0.clone());
                                    if let Some(allowlist) = tool_allowlist {
                                        state.set_tool_allowlist(session_id.0.clone(), allowlist);
                                    }
                                    state.note_promotable_registration(
                                        session_id.0.clone(),
                                        registration,
                                    );
                                }
                                // Seed an orchestrated child's route the
                                // moment the session id is known, before any
                                // child event can be dispatched: the engine
                                // supplies every id, so no parent walk.
                                if let Some(origin) = &child_origin {
                                    state.seed_child_route(origin, &session_id.0);
                                    if origin.auto_approve {
                                        state.auto_approve(session_id.0.clone());
                                    }
                                }
                            }

                            super::session_ext::remember_new_contract(&req_state, contract_store.as_ref(), &session_id.0);
                            // Cache the agent-advertised Model-selector configId so
                            // `set_model` targets it instead of hardcoding "model".
                            if let Some(id) = events::model_config_id_from_options(
                                response.config_options.as_deref(),
                            ) {
                                req_state
                                    .lock()
                                    .set_model_config_id(session_id.0.clone(), id);
                            }
                            if let (true, Some(models)) =
                                (resolved.legacy_only, resolved.models.clone())
                            {
                                req_state
                                    .lock()
                                    .mark_legacy_models(session_id.0.clone(), models);
                            }

                            // One reading of the clock, so agent + host is the total.
                            let total_ms = new_started.elapsed().as_millis();
                            log::info!(
                                "[acp] {req_agent_id} session/new ready in {total_ms}ms \
                                 (agent {agent_ms}ms, host {}ms) ephemeral={ephemeral} \
                                 mcp_servers={mcp_server_count} config_options={}",
                                total_ms.saturating_sub(agent_ms),
                                response.config_options.as_ref().map_or(0, Vec::len),
                            );
                            let event = SessionCreatedEvent {
                                agent_id: req_agent_id,
                                session_id: session_id.clone(),
                                modes: response.modes.clone(),
                                models: resolved.models.clone(),
                                config_options: response.config_options.clone(),
                            };
                            events::fan_out(
                                &req_sinks,
                                Some(event.session_id.0.as_str()),
                                events::EVENT_SESSION_CREATED,
                                &event,
                            );
                            send_reply(
                                &task_slot,
                                Ok(NewSessionOutcome {
                                    session_id,
                                    modes: response.modes,
                                    models: resolved.models,
                                    config_options: response.config_options,
                                    cwd: quick_chat_id.map(|_| cwd),
                                    antigravity_tier: response.meta.as_ref().and_then(
                                        crate::acp::antigravity_agent::antigravity_tier_name,
                                    ),
                                }),
                            );
                        }
                        Ok(Err(e)) => send_reply(&task_slot, Err(acp_err_wire_string(e))),
                        Err(_) => {
                            log::warn!(
                                "[acp] {req_agent_id} session/new timed out after {timeout:?}; \
                                 check agent stderr in RUST_LOG=debug"
                            );
                            crate::telemetry::record_agent_failure(
                                profile.telemetry_agent,
                                AgentFailureClass::Timeout,
                                AgentStage::SessionNew,
                            );
                            send_reply(
                                &task_slot,
                                Err(format!("session/new timed out after {timeout:?}")),
                            )
                        }
                    }
                });
            }

            AcpCommand::LoadSession {
                session_id,
                cwd,
                additional_directories,
                mcp_servers,
                import_history,
                child_origin,
                ask_rules,
                mark,
                reply,
            } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                let req_state = driver_state.clone();
                let req_persistence = persistence.clone();
                let req_sinks = sinks.clone();
                let req_agent_id = agent_id.clone();
                // Story 3 replay contract: admit the reopen by reserving the
                // session HERE — synchronously in the command loop, before the
                // request task is spawned — so admission follows
                // command-arrival order. Acquiring the reservation inside the
                // spawned task would leave a race: the task's first poll can
                // be deferred until after the loop services a later
                // SendPrompt, whose synchronous `try_begin_turn` would then
                // win admission over the earlier reopen. Admission is refused
                // while a prompt turn is active for the session: replayed
                // history must never overlap a live turn (the turn's updates
                // would be misclassified as replayed and dropped), so the
                // reopen fails instead — the caller may retry once the turn
                // completes.
                let reopen_reservation = match ReopenReservation::try_new(
                    driver_state.clone(),
                    session_id.0.to_string(),
                ) {
                    Ok(reservation) => reservation,
                    Err(refused) => {
                        log::warn!(
                            "[acp] session {} load rejected: {refused:?}",
                            crate::logging::redact_session_id(&session_id.0)
                        );
                        send_reply(&slot, Err(refused.message(&session_id.0)));
                        continue;
                    }
                };
                spawn_request(&cx, slot, async move {
                    let mark = mark;
                    // The reservation acquired by the command loop is held for
                    // the whole reopen; the RAII guard releases it on every
                    // outcome (success, agent error, timeout, early return).
                    let reopen_reservation = reopen_reservation;
                    // Reinstall the durable writer BEFORE sending session/load
                    // so POST-window live events (the follow-up prompt's
                    // chunks, status updates, last_seq-derived title-gen) are
                    // persisted instead of dropped with "persisted session not
                    // found". Replayed history arriving during the load is
                    // deliberately NOT persisted: the replay window below drops
                    // it before fan-out (story 3 — the persisted log is the
                    // sole history source). After an app restart the in-memory
                    // writer is gone; calling reopen_writer here restores it
                    // from the on-disk catalog before the agent starts
                    // streaming. Idempotent (no-op if already installed) and
                    // non-fatal (unknown/ephemeral id surfaces SessionNotFound,
                    // logged + skipped). Orchestrated child sessions are
                    // ephemeral and skip durable writer reinstall.
                    let mut writer_claim = None;
                    if child_origin.is_none() {
                        if let Some(persistence) = &req_persistence {
                            match persistence
                                .reopen_writer_for(&session_id.0, Some(req_agent_id.0.as_str()))
                                .await
                            {
                                Ok(claim) => writer_claim = Some(claim),
                                Err(error) => log::warn!(
                                    "[acp] session {} reopen_writer failed: {error} (continuing load)",
                                    crate::logging::redact_session_id(&session_id.0)
                                ),
                            }
                        }
                    }
                    if answer_reopen_of_held_session(&req_state, &session_id.0, "load", &task_slot)
                    {
                        return;
                    }
                    // Before the replay window: it takes a flush.
                    let recorded = recorded_options(req_persistence.as_ref(), &session_id.0).await;
                    // Open the replay window IMMEDIATELY BEFORE the request is
                    // sent — not at admission time — so suppression covers
                    // exactly the agent's history replay and live updates
                    // arriving during the preparatory writer reinstall are
                    // never dropped. The RAII guard closes the window on every
                    // outcome (success, agent error, timeout). The reservation
                    // above guarantees no turn is active, so this admission
                    // cannot fail; keep the check total anyway.
                    let replay_guard = if import_history {
                        ReplayWindowGuard::try_new_importing(
                            req_state.clone(),
                            session_id.0.to_string(),
                        )
                    } else {
                        ReplayWindowGuard::try_new(req_state.clone(), session_id.0.to_string())
                    };
                    let Some(replay_guard) = replay_guard else {
                        log::warn!(
                            "[acp] session {} load rejected: prompt turn active or history import open (ACP_REOPEN_TURN_ACTIVE)",
                            crate::logging::redact_session_id(&session_id.0)
                        );
                        release_failed_claim(
                            req_persistence.as_ref(),
                            &session_id.0,
                            &req_agent_id.0,
                            writer_claim,
                        )
                        .await;
                        let still_loading = req_state.lock().is_abandoned_import(&session_id.0);
                        let refused = if still_loading {
                            "ACP_IMPORT_STILL_LOADING: the agent has not finished an \
                             earlier load of this session"
                                .to_string()
                        } else {
                            format!("ACP_REOPEN_TURN_ACTIVE: session {}", session_id.0)
                        };
                        send_reply(&task_slot, Err(refused));
                        return;
                    };
                    // Until the agent answers, nobody knows what it holds to.
                    req_state.lock().lose_opened_with(&session_id.0);
                    // Bounded like session/new: a wedged agent must not park the
                    // renderer's reconnect forever (the reply sender would be
                    // held indefinitely).
                    let reopen_timeout = session_reopen_timeout();
                    let limit = if import_history {
                        ReopenLimit::importing(reopen_timeout, &req_state, &session_id.0)
                    } else {
                        ReopenLimit::Total(reopen_timeout)
                    };
                    let briefing = mcp_servers
                        .as_deref()
                        .and_then(|servers| Briefing::of(channel, servers))
                        .filter(|_| child_origin.is_none());
                    let import_request = KeptRequest::new();
                    let initial = mark.as_ref().map(|mark| mark.initial().clone()).unwrap_or_default();
                    let mut result = run_session_reopen_with_recovery(
                        ReopenRequest {
                            op: "session/load",
                            session_id: &session_id.0,
                            cwd: &cwd,
                            additional_directories: &additional_directories,
                            supports_session_list,
                        },
                        &req_cx,
                        &req_state,
                        limit,
                        |target_cwd, target_dirs| {
                            let mut request = LoadSessionRequest::new(&session_id, target_cwd)
                                .additional_directories(target_dirs);
                            if let Some(mcp_servers) = mcp_servers.clone() {
                                request = request.mcp_servers(mcp_servers);
                            }
                            if let Some(meta) = super::opencode_safety::reopening(&req_state, session_meta(&profile, ask_rules, None), child_origin.as_ref(), ask_rules) {
                                request = request.meta(meta);
                            }
                            let answer = super::initial_options::send_with_options(&req_cx, request, briefing.as_ref(), &initial);
                            let answer = reopen_reservation.unless_closed(answer);
                            // Only an import outlives its limit.
                            if import_history {
                                Either::Left(import_request.wait_for(answer))
                            } else {
                                Either::Right(answer)
                            }
                        },
                    )
                    .await;
                    if let Some(late) = import_request.take() {
                        // The import gave up, the agent did not. Tell the caller
                        // now, and keep the window until the agent is through.
                        req_state.lock().abandon_import(&session_id.0);
                        req_state.lock().lose_opened_with(&session_id.0);
                        release_failed_claim(
                            req_persistence.as_ref(),
                            &session_id.0,
                            &req_agent_id.0,
                            writer_claim,
                        )
                        .await;
                        drop(mark);
                        send_reply(&task_slot, result);
                        let answered = ReopenLimit::late(&req_state, &session_id.0).run(late).await;
                        let chat = crate::logging::redact_session_id(&session_id.0);
                        // A session closed meanwhile answers with an error too,
                        // even when the agent took the load.
                        let overtaken = reopen_reservation.is_overtaken();
                        let agent_refused = matches!(answered, Ok(Err(_)));
                        match answered {
                            Ok(Ok(_)) => log::info!(
                                "[acp-import] session {chat}: the late load ended, closing it"
                            ),
                            Ok(Err(error)) => {
                                log::info!("[acp-import] session {chat}: the late load failed: {error}");
                            }
                            Err(waited) => log::warn!(
                                "[acp-import] session {chat}: no answer to the load after {waited:.0?}"
                            ),
                        }
                        // The agent may hold the session now, and no chat uses it.
                        if supports_session_close && overtaken {
                            let request = CloseSessionRequest::new(&session_id);
                            let request = async { req_cx.send_request(request).block_task().await };
                            close_overtaken_reopen(&reopen_reservation, &session_id, request).await;
                        } else if supports_session_close && !agent_refused {
                            let request = CloseSessionRequest::new(&session_id);
                            let request = req_cx.send_request(request).block_task();
                            if let Err(error) = answer_in_time("session/close", request).await {
                                log::warn!("[acp-import] session {chat}: {error}");
                            }
                        }
                        return;
                    }
                    drop(import_request);
                    if let Ok(outcome) = &result {
                        follow_reopened(&req_state, &session_id.0, outcome);
                        let opened_with = OpenedWith {
                            rules: ask_rules,
                            directories: additional_directories,
                        };
                        req_state.lock().set_opened_with(&session_id.0, opened_with);
                        if let Some(briefing) = &briefing {
                            super::session_ext::note_reopened(&req_state, req_persistence.as_ref(), &session_id.0, briefing.told_by_reopen());
                        }
                        if let Some(id) =
                            events::model_config_id_from_options(outcome.config_options.as_deref())
                        {
                            req_state
                                .lock()
                                .set_model_config_id(session_id.0.clone(), id);
                        }
                        // Seed an orchestrated child's route only AFTER
                        // `session/load` succeeds so its replayed history was
                        // dropped by the replay window above and never
                        // duplicated into the chat.
                        if let Some(origin) = &child_origin {
                            let mut state = req_state.lock();
                            state.mark_ephemeral(session_id.0.clone());
                            state.seed_child_route(origin, &session_id.0);
                            if origin.auto_approve {
                                state.auto_approve(session_id.0.clone());
                            }
                        }
                    } else {
                        // As for session/resume: an earlier one may have
                        // answered meanwhile.
                        req_state.lock().lose_opened_with(&session_id.0);
                    }
                    if import_history && result.is_ok() {
                        if let Err(error) = finish_history_import(
                            &req_state,
                            &req_sinks,
                            &req_agent_id,
                            &session_id.0,
                        ) {
                            result = Err(error);
                        }
                    }
                    if child_origin.is_none() {
                        if let (Ok(outcome), Some(persistence)) = (&result, &req_persistence) {
                            publish_approval_options(
                                &req_sinks,
                                &req_agent_id,
                                &session_id,
                                recorded,
                                &[],
                                outcome.config_options.as_deref(),
                            );
                            if let Some(recovered_cwd) = outcome.recovered_cwd.as_deref() {
                                if let Err(error) = persistence
                                    .update_session_cwd(&session_id.0, recovered_cwd)
                                    .await
                                {
                                    log::warn!(
                                        "[acp] session {} failed to persist recovered cwd: {error}",
                                        crate::logging::redact_session_id(&session_id.0)
                                    );
                                }
                            }
                            persistence
                                .record_session_model(&session_id.0, outcome.models.as_ref())
                                .await;
                        }
                    }
                    if supports_session_close {
                        let request = CloseSessionRequest::new(&session_id);
                        let request = async { req_cx.send_request(request).block_task().await };
                        close_overtaken_reopen(&reopen_reservation, &session_id, request).await;
                    }
                    let result = reopen_reservation.settle(result);
                    let is_replaced = reopen_reservation.is_replaced();
                    // Release both guards before waking the caller so an
                    // immediate `SendPrompt` cannot race their drop and hit
                    // `ACP_TURN_IN_PROGRESS`.
                    drop(replay_guard);
                    drop(reopen_reservation);
                    if result.is_err() && !is_replaced {
                        release_failed_claim(
                            req_persistence.as_ref(),
                            &session_id.0,
                            &req_agent_id.0,
                            writer_claim,
                        )
                        .await;
                    }
                    send_reply(&task_slot, result);
                });
            }

            AcpCommand::ResumeSession {
                session_id,
                cwd,
                additional_directories,
                mcp_servers,
                ask_rules,
                mark,
                reply,
            } => {
                let reopen_held = mark.is_in_place();
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                let req_state = driver_state.clone();
                let req_persistence = persistence.clone();
                let req_owner = agent_id.0.clone();
                let req_sinks = sinks.clone();
                let req_agent_id = agent_id.clone();
                // Story 3 replay contract: same admission split as
                // session/load above — reserve the session synchronously in
                // the command loop, BEFORE the request task is spawned, so a
                // later SendPrompt's synchronous `try_begin_turn` can never
                // win admission over this earlier reopen while the task's
                // first poll is still deferred. Refuse to overlap a live
                // prompt turn (its updates would be misclassified as replayed
                // history and dropped).
                let reopen_reservation = match ReopenReservation::try_new(
                    driver_state.clone(),
                    session_id.0.to_string(),
                ) {
                    Ok(reservation) => reservation,
                    Err(refused) => {
                        log::warn!(
                            "[acp] session {} resume rejected: {refused:?}",
                            crate::logging::redact_session_id(&session_id.0)
                        );
                        send_reply(&slot, Err(refused.message(&session_id.0)));
                        continue;
                    }
                };
                // Likewise here, so that nobody relies on the old rules once this
                // reopen is admitted.
                let held_reopen = if reopen_held {
                    match HeldReopen::try_new(driver_state.clone(), session_id.0.to_string()) {
                        Ok(held) => Some(held),
                        Err(refused) => {
                            drop(reopen_reservation);
                            send_reply(&slot, Err(refused));
                            continue;
                        }
                    }
                } else {
                    None
                };
                spawn_request(&cx, slot, async move {
                    // What the command loop acquired is held for the whole
                    // reopen and released on every outcome. The mark last: who
                    // waits for it closes the session here when it is idle.
                    let mark = mark;
                    let reopen_reservation = reopen_reservation;
                    let held_reopen = held_reopen;
                    // Same durable-writer reopen as LoadSession above — it
                    // serves POST-window live events; replayed history arriving
                    // during resume is dropped before fan-out by the replay
                    // window below (story 3), never persisted.
                    let mut writer_claim = None;
                    if let Some(persistence) = &req_persistence {
                        match persistence
                            .reopen_writer_for(&session_id.0, Some(req_owner.as_str()))
                            .await
                        {
                            Ok(claim) => writer_claim = Some(claim),
                            Err(error) => log::warn!(
                                "[acp] session {} reopen_writer failed: {error} (continuing resume)",
                                crate::logging::redact_session_id(&session_id.0)
                            ),
                        }
                    }
                    if !reopen_held
                        && answer_reopen_of_held_session(
                            &req_state,
                            &session_id.0,
                            "resume",
                            &task_slot,
                        )
                    {
                        return;
                    }
                    // Before the replay window: it takes a flush.
                    let recorded = recorded_options(req_persistence.as_ref(), &session_id.0).await;
                    // Same deferred replay window as LoadSession above: opened
                    // immediately before the request so suppression covers
                    // exactly the agent's history replay; unreachable admission
                    // re-check kept total (the reservation blocks turns).
                    let Some(replay_guard) =
                        ReplayWindowGuard::try_new(req_state.clone(), session_id.0.to_string())
                    else {
                        log::warn!(
                            "[acp] session {} resume rejected: prompt turn active (ACP_REOPEN_TURN_ACTIVE)",
                            crate::logging::redact_session_id(&session_id.0)
                        );
                        release_failed_claim(
                            req_persistence.as_ref(),
                            &session_id.0,
                            &req_owner,
                            writer_claim,
                        )
                        .await;
                        send_reply(
                            &task_slot,
                            Err(format!("ACP_REOPEN_TURN_ACTIVE: session {}", session_id.0)),
                        );
                        return;
                    };
                    // Whoever waits for this may stop. Until the agent answers,
                    // nobody knows what it holds to.
                    req_state.lock().lose_opened_with(&session_id.0);
                    let briefing = mcp_servers
                        .as_deref()
                        .and_then(|servers| Briefing::of(channel, servers));
                    let result = run_session_reopen_with_recovery(
                        ReopenRequest {
                            op: "session/resume",
                            session_id: &session_id.0,
                            cwd: &cwd,
                            additional_directories: &additional_directories,
                            supports_session_list,
                        },
                        &req_cx,
                        &req_state,
                        ReopenLimit::Total(session_reopen_timeout()),
                        |target_cwd, target_dirs| {
                            let mut request = ResumeSessionRequest::new(&session_id, target_cwd)
                                .additional_directories(target_dirs);
                            if let Some(mcp_servers) = mcp_servers.clone() {
                                request = request.mcp_servers(mcp_servers);
                            }
                            if let Some(meta) = super::opencode_safety::reopening(&req_state, session_meta(&profile, ask_rules, None), None, ask_rules) {
                                request = request.meta(meta);
                            }
                            let answer = super::initial_options::send_with_options(&req_cx, request, briefing.as_ref(), mark.initial());
                            reopen_reservation.unless_closed(answer)
                        },
                    )
                    .await;
                    if let (Ok(_), Some(briefing)) = (&result, &briefing) {
                        super::session_ext::note_reopened(&req_state, req_persistence.as_ref(), &session_id.0, briefing.told_by_reopen());
                    }
                    match &result {
                        Ok(outcome) => {
                            follow_reopened(&req_state, &session_id.0, outcome);
                            let opened_with = OpenedWith {
                                rules: ask_rules,
                                directories: additional_directories,
                            };
                            req_state.lock().set_opened_with(&session_id.0, opened_with);
                        }
                        // The agent may finish it all the same, over an
                        // earlier one that answered meanwhile.
                        Err(_) => req_state.lock().lose_opened_with(&session_id.0),
                    }
                    if let (Ok(outcome), Some(persistence)) = (&result, &req_persistence) {
                        publish_approval_options(
                            &req_sinks,
                            &req_agent_id,
                            &session_id,
                            recorded,
                            &mark.picks.all(),
                            outcome.config_options.as_deref(),
                        );
                        if let Some(recovered_cwd) = outcome.recovered_cwd.as_deref() {
                            if let Err(error) = persistence
                                .update_session_cwd(&session_id.0, recovered_cwd)
                                .await
                            {
                                log::warn!(
                                    "[acp] session {} failed to persist recovered cwd: {error}",
                                    crate::logging::redact_session_id(&session_id.0)
                                );
                            }
                        }
                        persistence
                            .record_session_model(&session_id.0, outcome.models.as_ref())
                            .await;
                    }
                    if supports_session_close {
                        let request = CloseSessionRequest::new(&session_id);
                        let request = async { req_cx.send_request(request).block_task().await };
                        close_overtaken_reopen(&reopen_reservation, &session_id, request).await;
                    }
                    let result = reopen_reservation.settle(result);
                    let is_replaced = reopen_reservation.is_replaced();
                    // As for session/load: before the caller goes on.
                    drop(replay_guard);
                    drop(reopen_reservation);
                    drop(held_reopen);
                    if result.is_err() && !is_replaced {
                        release_failed_claim(
                            req_persistence.as_ref(),
                            &session_id.0,
                            &req_owner,
                            writer_claim,
                        )
                        .await;
                    }
                    drop(mark);
                    send_reply(&task_slot, result);
                });
            }

            AcpCommand::CloseSession {
                session_id,
                only_idle,
                reply,
            } => {
                // No new turn starts until the close is answered.
                let (state, key) = (driver_state.clone(), session_id.0.to_string());
                let reserved = if only_idle.is_some() {
                    // The host keeps these, not the driver.
                    if host_plan_server.waits_for_user(&agent_id.0, &session_id.0) {
                        let _ = reply.send(Err("it waits for an answer".to_string()));
                        continue;
                    }
                    match ClosingReservation::of_idle(state, key) {
                        Ok(reserved) => reserved,
                        Err(work) => {
                            let _ = reply.send(Err(work.to_string()));
                            continue;
                        }
                    }
                } else {
                    ClosingReservation::new(state, key)
                };
                // Cancel a running turn first (same signals as `CancelPrompt`)
                // and wait for its terminator before `session/close`, so the
                // turn ends with exactly one `prompt_complete` and the close
                // never races the turn task's own cleanup. When another
                // agent holds the chat, only this one's calls are cancelled.
                let ending = EndingSession {
                    state: driver_state.clone(),
                    persistence: persistence.clone(),
                    plan_server: host_plan_server.clone(),
                    sinks: sinks.clone(),
                    agent_id: agent_id.clone(),
                    session_id: session_id.clone(),
                    left_copy: only_idle,
                    _reserved: reserved,
                };
                let copy = persistence
                    .as_ref()
                    .is_some_and(|saved| saved.held_by_another(&session_id.0, &agent_id.0));
                if copy {
                    host_plan_server.cancel_agent_asks(&agent_id.0, &session_id.0);
                } else {
                    host_plan_server.cancel_asks_for_session(&session_id.0);
                }
                let (waiter, pending, pending_questions, pending_elicitations) = {
                    let mut state = driver_state.lock();
                    state.signal_cancel(&session_id.0);
                    (
                        state.wait_turn_idle(&session_id.0),
                        state.drain_session(&session_id.0),
                        state.drain_session_questions(&session_id.0),
                        state.drain_session_elicitations(&session_id.0),
                    )
                };
                pending.cancel().await;
                for question in pending_questions {
                    let _ = question.responder.respond(serde_json::json!({
                        "questionId": question.question_id,
                        "cancelled": true,
                    }));
                }
                for elicitation in pending_elicitations {
                    cancel_elicitation(elicitation);
                }
                crate::acp::session::child_requests::flush_child_requests(&driver_state);
                if waiter.is_some() {
                    if let Err(error) = cx.send_notification(CancelNotification::new(&session_id)) {
                        log::warn!("[acp] failed to cancel agent prompt before close: {error}");
                    }
                }
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                spawn_request(&cx, slot, async move {
                    let request = CloseSessionRequest::new(&session_id);
                    let request = async move { req_cx.send_request(request).block_task().await };
                    let result = ending.close(waiter, request).await;
                    send_reply(&task_slot, result);
                });
            }

            AcpCommand::ListSessions { cwd, cursor, reply } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                spawn_request(&cx, slot, async move {
                    let mut request = agent_client_protocol::v1::schema::ListSessionsRequest::new();
                    if let Some(cwd) = cwd {
                        request = request.cwd(std::path::PathBuf::from(cwd));
                    }
                    if let Some(cursor) = cursor {
                        request = request.cursor(cursor);
                    }
                    let result = req_cx.send_request(request).block_task().await;
                    send_reply(&task_slot, result.map_err(|e| e.to_string()));
                });
            }

            AcpCommand::SendPrompt {
                session_id,
                content,
                turn_id,
                on_accept,
                accepted,
                reply,
            } => {
                // Single-flight per session: reject a second prompt while a turn
                // is in flight (M4). Story 3 replay contract: also reject while
                // a replay window is open (a live turn must never overlap
                // agent-replayed history — the window drops every update for
                // the session before fan-out) or the session is closing.
                // `try_begin_turn` returns a cancel signal receiver when the
                // turn may proceed.
                let handles = driver_state.lock().try_begin_turn(&session_id.0);
                let Some(handles) = handles else {
                    // Stable code matched by renderer `ACP_TURN_IN_PROGRESS_CODE`.
                    // A rejection due to an open replay window, a held reopen
                    // reservation or a close intentionally surfaces through
                    // the same code: the renderer recovers the prompt to its
                    // queue and sends it once the session is free.
                    log::debug!(
                        "[acp] session {} prompt rejected: turn active, reopen in flight or closing (ACP_TURN_IN_PROGRESS)",
                        crate::logging::redact_session_id(&session_id.0)
                    );
                    let error = format!("ACP_TURN_IN_PROGRESS: session {}", session_id.0);
                    let _ = accepted.send(Err(error.clone()));
                    let _ = reply.send(Err(error));
                    continue;
                };
                let turn_number = handles.number;
                let cancel_rx = handles.cancel_rx;
                let cancel_token = handles.cancel_token;
                let mut idle_rx = handles.idle_rx;
                {
                    let mut state = driver_state.lock();
                    state.set_active_turn_id(&session_id.0, turn_id.clone());
                    state.set_active_prompt(&session_id.0, &content);
                }
                // The prompt turn takes over from any work the agent did on
                // its own in this session.
                if driver_state.lock().unprompted().end(&session_id.0) {
                    host_plan_server.end_unprompted_work(&agent_id.0, &session_id.0);
                    crate::acp::events::emit_agent_working(&sinks, &agent_id, &session_id.0, false);
                }
                // A new prompt clears the commands that ended since the last.
                let background_commands = driver_state
                    .lock()
                    .background_commands()
                    .begin_turn(&session_id.0);
                if let Some(commands) = background_commands {
                    crate::acp::events::emit_background_commands(
                        &sinks,
                        &agent_id,
                        &session_id.0,
                        commands,
                    );
                }
                // Sequence + fan out the carrier's `user_prompt` NOW — the
                // driver has accepted the prompt and nothing of its turn has
                // been emitted yet, so the record can never trail one of its
                // own chunks. A rejected prompt returned above without
                // running the hook.
                let hook_ran = on_accept.is_some();
                if let Some(hook) = on_accept {
                    hook();
                }
                let spawn_turn_id = turn_id.clone();

                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let turn_cx = cx.clone();
                let turn_sinks = sinks.clone();
                let turn_agent_id = agent_id.clone();
                let turn_plan_server = host_plan_server.clone();
                let turn_state = driver_state.clone();
                let turn_persistence = persistence.clone();
                let turn_session = session_id.clone();
                let log_session = session_id.clone();
                let turn_agent = profile.telemetry_agent;
                let codex_quota = profile.codex_quota;
                let turn_model = driver_state.lock().turn_models().get(&session_id.0);
                // Register before spawning so an immediate `plan` call is
                // routed to this accepted prompt's session, even when the agent
                // reuses an MCP child created for an older session.
                host_plan_server.begin_turn(&agent_id.0, &session_id.0);
                // The user's prompt turn ends a browser or Comu Stop for the session.
                crate::browser_automation::user_turn(&session_id.0);
                crate::comu::user_turn(&session_id.0);
                // Story 1.8 T3.2: capture the client turn-id to echo on prompt_complete.
                let turn_turn_id = turn_id.clone();
                let spawn_result = cx.spawn(async move {
                    // Race the turn against completion, a cancel signal, an
                    // optional idle deadline (reset by agent `session/update`
                    // activity via `DriverState::signal_idle`), and an optional
                    // hard wall-clock cap. Both default to `None` (unlimited):
                    // a turn is bounded only if the operator/user configured a
                    // value. On idle/hard timeout → signal cancel +
                    // `CANCEL_GRACE` + a typed error (an `agent_error` and a
                    // `timeout` terminator). See [`race_turn`].
                    let idle = turn_idle_timeout();
                    let hard = resolved_turn_timeout();
                    let cancel_state = turn_state.clone();
                    let cancel_session = session_id.clone();
                    let cancel_cx = turn_cx.clone();
                    // Issue #1471: an agent freshly resumed after long idle can
                    // reject the prompt with Claude Code's transient
                    // cross-process OAuth refresh lock error ("another Claude
                    // Code process is refreshing it or exited mid-refresh").
                    // Retry inside `race_turn` within a bounded budget so
                    // single-flight admission, idle/hard deadlines, and prompt
                    // cancellation remain enforced.
                    let mut content = content;
                    let cards = crate::acp::host_mcp::cards_guide::enabled();
                    let told = turn_state
                        .lock()
                        .brief_prompt(&session_id.0, &mut content, cards);
                    if let Some(told) = told {
                        log::info!(
                            "[acp] session {} prompt carries a note from Troupe: {told:?}",
                            crate::logging::redact_session_id(&log_session.0)
                        );
                    }
                    super::claude_commands::arrange_prompt(&turn_state, &session_id.0, &mut content).await;
                    let prompt_request = PromptRequest::new(&session_id, content);
                    let mut finished_turn = None;
                    let mut opencode_usage = None;
                    let outcome: Result<StopReason, events::AcpErrorDetail> = race_turn(
                        async {
                            let (retry_delay, retry_budget) = refresh_lock_retry_policy();
                            let started = tokio::time::Instant::now();
                            let mut attempt: u32 = 0;
                            loop {
                                attempt += 1;
                                // A failure message from an earlier turn or failed
                                // retry attempt is not this attempt's.
                                turn_state.lock().quota_hits().clear(&session_id.0);
                                let result = match send_prompt(&turn_cx, &prompt_request).await {
                                    Ok((response, raw)) => {
                                        opencode_usage = super::opencode_errors::turn_usage(&turn_agent_id, &raw);
                                        finished_turn = turn_model.map(|model| {
                                            FinishedTurn::new(turn_agent, model, &raw)
                                        });
                                        let failure = turn_state.lock().quota_hits().take(
                                            &session_id.0,
                                            response.stop_reason,
                                            cancel_token.is_cancelled(),
                                        );
                                        plan_limit_outcome(&response, failure, turn_model)
                                    }
                                    Err(error) => {
                                        turn_state.lock().quota_hits().clear(&session_id.0);
                                        Err(super::codex_quota_error::prompt_error(error, codex_quota))
                                    }
                                };
                                let Err(detail) = &result else {
                                    if attempt > 1 {
                                        log::info!(
                                            "[acp] session {} prompt recovered after OAuth \
                                             refresh lock on attempt {attempt}",
                                            crate::logging::redact_session_id(&log_session.0)
                                        );
                                    }
                                    return result;
                                };
                                if !is_oauth_refresh_lock_error(detail) {
                                    return result;
                                }
                                if cancel_token.is_cancelled() {
                                    log::info!(
                                        "[acp] session {} OAuth refresh lock retry cancelled \
                                         before backoff (attempt {attempt})",
                                        crate::logging::redact_session_id(&log_session.0)
                                    );
                                    return Ok(StopReason::Cancelled);
                                }
                                if started.elapsed().saturating_add(retry_delay) >= retry_budget {
                                    log::warn!(
                                        "[acp] session {} prompt kept failing on the OAuth \
                                         refresh lock past {retry_budget:?} ({attempt} attempts); \
                                         failing the turn",
                                        crate::logging::redact_session_id(&log_session.0)
                                    );
                                    return result;
                                }
                                log::info!(
                                    "[acp] session {} prompt hit the transient OAuth refresh \
                                     lock (attempt {attempt}); retrying in {retry_delay:?}",
                                    crate::logging::redact_session_id(&log_session.0)
                                );
                                tokio::select! {
                                    biased;
                                    () = cancel_token.cancelled() => {
                                        log::info!(
                                            "[acp] session {} OAuth refresh lock retry cancelled \
                                             during backoff (attempt {attempt})",
                                            crate::logging::redact_session_id(&log_session.0)
                                        );
                                        return Ok(StopReason::Cancelled);
                                    }
                                    () = tokio::time::sleep(retry_delay) => {}
                                }
                                if started.elapsed() >= retry_budget {
                                    log::warn!(
                                        "[acp] session {} prompt kept failing on the OAuth \
                                         refresh lock past {retry_budget:?} after backoff \
                                         ({attempt} attempts); failing the turn",
                                        crate::logging::redact_session_id(&log_session.0)
                                    );
                                    return result;
                                }
                            }
                        },
                        cancel_rx,
                        &mut idle_rx,
                        move || {
                            // Mirror AcpCommand::CancelPrompt: signal the
                            // active-turn cancel (winds down the race) AND
                            // notify the agent to abandon its in-flight
                            // session/prompt. send_notification is non-blocking
                            // (it queues onto the connection), so race_turn
                            // stays sync.
                            cancel_state.lock().signal_cancel(&cancel_session.0);
                            if let Err(error) = cancel_cx
                                .send_notification(CancelNotification::new(&cancel_session))
                            {
                                log::warn!(
                                    "[acp] failed to cancel agent prompt on turn timeout: {error}"
                                );
                            }
                        },
                        idle,
                        hard,
                    )
                    .await;
                    // Read before anything waits: a turn that is over cannot be
                    // stopped any more, and keeps the end it has.
                    let went_in_circles = turn_state.lock().went_in_circles(&session_id.0);

                    match &outcome {
                        Ok(stop_reason) => log::info!(
                            "[acp] session {} turn complete: stop_reason={stop_reason:?}",
                            crate::logging::redact_session_id(&log_session.0)
                        ),
                        Err(message) => {
                            log::warn!(
                                "[acp] session {} turn failed: {message}",
                                crate::logging::redact_session_id(&log_session.0)
                            )
                        }
                    }

                    // Turn is over: clear the host-plan routing marker and the
                    // driver active-turn marker, then resolve permissions that
                    // were never answered (H3 — normal completion, not just cancel).
                    // A forced close ends the turn without this task, and a new
                    // turn may have begun since, also during the write below.
                    let is_replaced =
                        turn_state.lock().is_turn_replaced(&session_id.0, turn_number);
                    let ended =
                        super::child_requests::ended_turn(&turn_state, &session_id.0, turn_number, &outcome);
                    if !is_replaced {
                        // A stopped turn may have ended before the agent took
                        // the prompt, and a refused one leaves its history.
                        let taken = matches!(
                            &outcome,
                            Ok(reason) if !matches!(reason, StopReason::Cancelled | StopReason::Refusal)
                        );
                        if let (true, Some(told)) = (taken, told) {
                            turn_state.lock().note_heard(&session_id.0, told);
                            super::session_ext::note_contract_heard(&turn_state, turn_persistence.as_ref(), &session_id.0);
                        }
                        turn_plan_server.end_turn(&turn_agent_id.0, &session_id.0);
                        // Issue #784: an `ask_user` call still open when the turn ends
                        // resolves as cancelled, like the `_session/question` path below.
                        turn_plan_server.cancel_asks_for_session(&session_id.0);
                        super::child_requests::cancel_turn_permissions(&turn_state, &session_id.0, ended).await;
                    }
                    let lost = super::lost_session::LostSession::of(
                        &turn_state, turn_persistence.as_ref(), &session_id.0, turn_number, &outcome,
                    );
                    let pending =
                        turn_state.lock().finish_ended_turn(&session_id.0, ended);
                    let Some(pending) = pending else {
                        // What the session holds is the new turn's, and a
                        // terminator would end that one for the clients. They
                        // heard `session_closed` for this one.
                        log::info!(
                            "[acp] session {} turn ended after a forced close; a new turn runs",
                            crate::logging::redact_session_id(&log_session.0)
                        );
                        let answer = outcome.map_err(|detail| {
                            crate::acp::provider_errors::tag_provider_error(&detail)
                        });
                        send_reply(&task_slot, answer);
                        return Ok(());
                    };
                    // Only what was asked during that write is left.
                    pending.cancel_now();
                    // Listed before the turn's terminator so no client sees the
                    // chat finished with its command still running.
                    let background_commands = turn_state.lock().end_turn_background_commands(
                        &session_id.0,
                        crate::acp::session::TurnEnd::of(&outcome),
                    );
                    if let Some(commands) = background_commands {
                        crate::acp::events::emit_background_commands(
                            &turn_sinks,
                            &turn_agent_id,
                            &session_id.0,
                            commands,
                        );
                    }
                    // Issue #411: model-abandoned questions are first-class
                    // outcomes — a turn that ends without the user answering
                    // resolves the parked question responders as cancelled.
                    let pending_questions = turn_state.lock().drain_turn_questions(&session_id.0, ended);
                    for question in pending_questions {
                        let _ = question.responder.respond(serde_json::json!({
                            "questionId": question.question_id,
                            "cancelled": true,
                        }));
                    }
                    for elicitation in turn_state.lock().drain_turn_elicitations(&session_id.0, ended) {
                        cancel_elicitation(elicitation);
                    }
                    crate::acp::session::child_requests::flush_child_requests(&turn_state);

                    // #2205: before the run settles, close the tool calls an
                    // orchestrated child left open (empty for a chat session).
                    let child_calls = super::subagent_settle::settle_child_turn_calls(
                        &mut turn_state.lock(),
                        &session_id.0,
                        &outcome,
                    );
                    if !child_calls.is_empty() {
                        if let Err(error) = super::native_subagents::deliver_routed(
                            &turn_state,
                            turn_persistence.as_ref(),
                            &turn_sinks,
                            &turn_agent_id,
                            child_calls,
                        )
                        .await
                        {
                            log::warn!(
                                "[acp] session {}: closing a subagent's open tool calls failed: {error}",
                                crate::logging::redact_session_id(&log_session.0)
                            );
                        }
                    }

                    // What ended above was cancelled; what is told from here on is
                    // why. An agent may answer the cancel with any stop reason or
                    // with an error; see `in_circles_outcome` for the ends it keeps.
                    let outcome = in_circles_outcome(outcome, went_in_circles);

                    let is_ephemeral = turn_state.lock().is_ephemeral(&session_id.0);
                    // Exactly one session-scoped terminator per accepted turn
                    // (AD-5): the ACP stop reason, or `error`/`timeout` for a
                    // failed turn. The `agent_error` event still goes out
                    // first for the failure cases. The driver teardown owns
                    // the `crashed` terminator when this task is dropped, and
                    // on process shutdown the `interrupted` marker owns a
                    // transport-closed turn (same rule as the teardown).
                    if outcome_owned_by_process_shutdown(turn_persistence.as_ref(), &outcome) {
                        log::info!(
                            "[acp] session {} turn ended by shutdown: terminator left to the interrupted marker",
                            crate::logging::redact_session_id(&log_session.0)
                        );
                    } else {
                        super::opencode_errors::emit_outcome(
                            opencode_usage,
                            &turn_sinks,
                            &turn_agent_id,
                            &session_id,
                            turn_turn_id.clone(),
                            &outcome,
                        );
                    }
                    super::opencode_turns::handed_over(&turn_state, &turn_sinks, &turn_agent_id, &session_id.0);
                    // After the terminator, so counting never delays it. An
                    // answer can still be a failed turn: a plan limit, or a
                    // cancel that a host timeout sent.
                    if let (Ok(_), Some(turn)) = (&outcome, finished_turn) {
                        crate::telemetry::agent_turn(turn);
                    }
                    match outcome {
                        Ok(stop_reason) => {
                            if !is_ephemeral {
                                if let Some(persistence) = &turn_persistence {
                                    if let Err(error) =
                                        persistence.flush_session(&session_id.0).await
                                    {
                                        send_reply(
                                            &task_slot,
                                            Err(format!(
                                                "failed to flush session history: {error}"
                                            )),
                                        );
                                        return Ok(());
                                    }
                                }
                            }
                            send_reply(&task_slot, Ok(stop_reason));
                        }
                        Err(detail) => {
                            // A provider failure keeps its stable tag so the
                            // reply carries the code the error event already has.
                            let message = super::opencode_errors::reply_error(&turn_agent_id, &detail);
                            let holder = super::lost_session::Holder {
                                cx: &turn_cx, state: &turn_state, persistence: turn_persistence.as_ref(),
                                plan_server: &turn_plan_server, sinks: &turn_sinks,
                                agent_id: &turn_agent_id, session_id: &session_id,
                            };
                            let message = super::lost_session::release(lost, holder, message).await;
                            if !is_ephemeral {
                                if let Some(persistence) = &turn_persistence {
                                    if let Err(error) =
                                        persistence.flush_session(&session_id.0).await
                                    {
                                        send_reply(
                                            &task_slot,
                                            Err(format!(
                                                "{message}; history flush failed: {error}"
                                            )),
                                        );
                                        return Ok(());
                                    }
                                }
                            }
                            send_reply(&task_slot, Err(message));
                        }
                    }
                    Ok(())
                });
                if let Err(e) = spawn_result {
                    // The connection is shutting down; clear the markers we just
                    // set and surface the real error to the caller (L5).
                    host_plan_server.end_turn(&agent_id.0, &turn_session.0);
                    let pending = driver_state.lock().finish_turn(&turn_session.0);
                    pending.cancel_now();
                    let error = format!("failed to start prompt turn: {e}");
                    // The accept hook already published a durable
                    // `user_prompt`: close that turn with an `error`
                    // terminator so reopen never reports it as open.
                    if hook_ran {
                        emit_turn_terminator(
                            &sinks,
                            &agent_id,
                            &turn_session,
                            spawn_turn_id,
                            events::TurnFailureStop::Error.into(),
                            None,
                        );
                    }
                    let _ = accepted.send(Err(error.clone()));
                    send_reply(&slot, Err(error));
                } else {
                    let _ = accepted.send(Ok(()));
                }
            }

            AcpCommand::SessionIds { reply } => {
                let _ = reply.send(Ok(driver_state.lock().active_session_ids()));
            }

            AcpCommand::WorkingSessionIds { reply } => {
                let _ = reply.send(Ok(driver_state.lock().unprompted().session_ids()));
            }

            AcpCommand::BackgroundCommands { reply } => {
                let _ = reply.send(Ok(driver_state.lock().background_commands().snapshot()));
            }

            AcpCommand::SessionRoots { reply } => {
                let _ = reply.send(Ok(driver_state.lock().session_roots_snapshot()));
            }

            AcpCommand::OwnsSession { session_id, reply } => {
                let _ = reply.send(Ok(driver_state
                    .lock()
                    .session_root(&session_id.0)
                    .is_some()));
            }

            AcpCommand::OpenedWithOf { session_id, reply } => {
                let _ = reply.send(Ok(driver_state.lock().opened_with(&session_id.0)));
            }

            AcpCommand::BackgroundWorkOf { session_id, reply } => {
                let _ = reply.send(Ok(driver_state.lock().background_work(&session_id.0)));
            }

            AcpCommand::IsEphemeralSession { session_id, reply } => {
                let _ = reply.send(Ok(driver_state.lock().is_ephemeral(&session_id.0)));
            }

            AcpCommand::PromoteSession { session_id, reply } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_state = driver_state.clone();
                let req_persistence = persistence.clone();
                let req_agent_id = agent_id.clone();
                let req_sinks = sinks.clone();
                spawn_request(&cx, slot, async move {
                    let result = promote_session_in_driver(
                        &req_state,
                        req_persistence.as_ref(),
                        &req_agent_id,
                        &session_id,
                    )
                    .await;
                    // Issue #836: a promoted session just installed its
                    // durable writer — flush any relay-buffered pre-registration
                    // events so the durable seq run stays contiguous.
                    if matches!(&result, Ok(outcome) if outcome.promoted) {
                        super::session_ext::remember_new_contract(&req_state, req_persistence.as_ref(), &session_id.0);
                        for sink in &req_sinks {
                            sink.note_session_registered(&session_id.0);
                        }
                    }
                    // A real ephemeral→durable transition created the catalog
                    // row just now — the create-time session_created was
                    // ephemeral and persisted nothing, so notify here (every
                    // client refetches the history index). Idempotent no-op
                    // promotes notify nothing.
                    if let Ok(outcome) = &result {
                        if outcome.promoted {
                            events::fan_out(
                                &req_sinks,
                                Some(session_id.0.as_str()),
                                events::EVENT_SESSION_INFO_UPDATE,
                                &events::SessionInfoUpdateEvent::title_only(
                                    req_agent_id.clone(),
                                    session_id.clone(),
                                    outcome.title.clone(),
                                ),
                            );
                        }
                    }
                    send_reply(&task_slot, result.map(|outcome| outcome.promoted));
                });
            }

            AcpCommand::IsTurnActive { session_id, reply } => {
                let _ = reply.send(Ok(driver_state.lock().is_turn_active(&session_id.0)));
            }

            AcpCommand::ReportedControls { session_id, reply } => {
                let controls = driver_state
                    .lock()
                    .mode_switches()
                    .controls_of(&session_id.0);
                let _ = reply.send(Ok(controls));
            }

            AcpCommand::ActivityProbe { reply } => {
                let running_terminals = terminals.lock().running_count();
                let _ = reply.send(Ok(driver_state.lock().activity(running_terminals)));
            }

            AcpCommand::WaitTurnIdle { session_id, reply } => {
                let waiter = driver_state.lock().wait_turn_idle(&session_id.0);
                match waiter {
                    None => {
                        let _ = reply.send(Ok(()));
                    }
                    Some(waiter) => {
                        let slot = reply_slot(reply);
                        let task_slot = slot.clone();
                        spawn_request(&cx, slot, async move {
                            let result = waiter
                                .await
                                .map_err(|_| "turn idle waiter was dropped".to_string());
                            send_reply(&task_slot, result);
                        });
                    }
                }
            }

            AcpCommand::DisposeEphemeralSession { session_id, reply } => {
                let waiter = {
                    let mut state = driver_state.lock();
                    if !state.is_ephemeral(&session_id.0) {
                        let _ = reply.send(Err("session is not ephemeral".to_string()));
                        continue;
                    }
                    state.signal_cancel(&session_id.0);
                    state.wait_turn_idle(&session_id.0)
                };
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let dispose_state = driver_state.clone();
                let dispose_plan_server = host_plan_server.clone();
                let dispose_sinks = sinks.clone();
                let dispose_agent_id = agent_id.clone();
                let close_cx = cx.clone();
                spawn_request(&cx, slot, async move {
                    if let Some(waiter) = waiter {
                        let timeout = CANCEL_GRACE + Duration::from_millis(250);
                        match tokio::time::timeout(timeout, waiter).await {
                            Ok(Ok(())) => {}
                            Ok(Err(_)) => {
                                send_reply(
                                    &task_slot,
                                    Err("turn idle waiter was dropped".to_string()),
                                );
                                return;
                            }
                            Err(_) => {
                                send_reply(
                                    &task_slot,
                                    Err(format!(
                                        "ephemeral session disposal timed out after {timeout:?}"
                                    )),
                                );
                                return;
                            }
                        }
                    }
                    {
                        let state = dispose_state.lock();
                        if state.is_turn_active(&session_id.0) {
                            send_reply(
                                &task_slot,
                                Err("ephemeral session turn is still active".to_string()),
                            );
                            return;
                        }
                        if !state.is_ephemeral(&session_id.0) {
                            send_reply(&task_slot, Err("session is not ephemeral".to_string()));
                            return;
                        }
                    }

                    // The temporary session is now idle and still protected by
                    // the authoritative ephemeral marker. Ask capable agents to
                    // release their session-side resources, but never let a
                    // stale or wedged `session/close` prevent local cleanup. The
                    // short bound keeps disposal responsive.
                    super::opencode_sessions::drop_temporary(&close_cx, &dispose_state, &session_id).await;
                    if supports_session_close {
                        let close_timeout = CANCEL_GRACE;
                        match tokio::time::timeout(
                            close_timeout,
                            close_cx
                                .send_request(CloseSessionRequest::new(&session_id))
                                .block_task(),
                        )
                        .await
                        {
                            Ok(Ok(_)) => {}
                            Ok(Err(error)) => log::debug!(
                                "[acp] ephemeral session {} close failed: {error}",
                                crate::logging::redact_session_id(&session_id.0)
                            ),
                            Err(_) => log::warn!(
                                "[acp] ephemeral session {} close timed out after {close_timeout:?}",
                                crate::logging::redact_session_id(&session_id.0)
                            ),
                        }
                    }

                    let disposed = {
                        let mut state = dispose_state.lock();
                        if state.is_turn_active(&session_id.0) {
                            send_reply(
                                &task_slot,
                                Err("ephemeral session turn became active during disposal"
                                    .to_string()),
                            );
                            return;
                        }
                        if !state.is_ephemeral(&session_id.0) {
                            send_reply(&task_slot, Err("session is not ephemeral".to_string()));
                            return;
                        }
                        state.dispose_session(&session_id.0)
                    };
                    if let Some(cleared) = disposed.cleared_commands {
                        crate::acp::events::emit_background_commands(
                            &dispose_sinks,
                            &dispose_agent_id,
                            &session_id.0,
                            cleared,
                        );
                    }
                    disposed.permissions.cancel_now();
                    for question in disposed.questions {
                        let _ = question.responder.respond(serde_json::json!({
                            "questionId": question.question_id,
                            "cancelled": true,
                        }));
                    }
                    for elicitation in disposed.elicitations {
                        cancel_elicitation(elicitation);
                    }
                    // A promotable warm-pool session carries the injected plan
                    // server — drop its registration on dispose (no-op for
                    // non-promotable one-shots).
                    dispose_plan_server.unregister_session(&dispose_agent_id.0, &session_id.0);
                    send_reply(&task_slot, Ok(()));
                });
            }

            AcpCommand::Steer {
                session_id,
                turn_id,
                content,
                reply,
            } => {
                super::steer::run_steer(&cx, &driver_state, session_id, turn_id, content, reply);
            }

            AcpCommand::CancelPrompt {
                session_id,
                turn_id,
                in_circles,
                reply,
            } => {
                // Signal the active turn to wind down (bounding its wait) and
                // resolve any pending permissions for this session as cancelled.
                // No prompt starts before this arm is done: this loop starts them.
                let pending = {
                    let mut state = driver_state.lock();
                    if (turn_id.is_some() && state.active_turn_id(&session_id.0) != turn_id)
                        || in_circles
                            .is_some_and(|times| !state.stop_in_circles(&session_id.0, times))
                    {
                        None
                    } else {
                        if in_circles.is_none() {
                            state.signal_cancel(&session_id.0);
                        }
                        Some(state.drain_session(&session_id.0))
                    }
                };
                let Some(pending) = pending else {
                    let _ = reply.send(Ok(false));
                    continue;
                };
                host_plan_server.cancel_asks_for_session(&session_id.0);
                pending.cancel().await;
                // Issue #411: cancel also resolves any outstanding questions for
                // the session (the agent abandons them; first-class outcome).
                let pending_questions = driver_state.lock().drain_session_questions(&session_id.0);
                for question in pending_questions {
                    let _ = question.responder.respond(serde_json::json!({
                        "questionId": question.question_id,
                        "cancelled": true,
                    }));
                }
                for elicitation in driver_state
                    .lock()
                    .end_turn_elicitations(&session_id.0)
                {
                    cancel_elicitation(elicitation);
                }
                crate::acp::session::child_requests::flush_child_requests(&driver_state);
                let result = cx.send_notification(CancelNotification::new(&session_id));
                // Stop with no prompt turn open ends the agent's own work at
                // once instead of after the quiet period. An agent that keeps
                // going reports working again with its next update. Clients
                // hear the end even when no work is recorded here: each
                // `agent_working` is emitted after the state lock is released,
                // so a `true` can land after the `false` that ended its work,
                // and Stop is how the user clears that.
                let stopped_working = {
                    let mut state = driver_state.lock();
                    let no_turn = !state.is_turn_active(&session_id.0);
                    if no_turn {
                        state.unprompted().end(&session_id.0);
                    }
                    no_turn
                };
                if stopped_working {
                    host_plan_server.end_unprompted_work(&agent_id.0, &session_id.0);
                    crate::acp::events::emit_agent_working(&sinks, &agent_id, &session_id.0, false);
                }
                let _ = reply.send(result.map(|()| true).map_err(|e| e.to_string()));
            }

            AcpCommand::StopSubagent {
                root_session_id,
                subagent_id,
                reply,
            } => {
                use crate::acp::subagents::{
                    stop_plan, StopPlan, StopSubagentError, StopSubagentOutcome,
                };
                let child = {
                    let mut state = driver_state.lock();
                    let records = state.subagent_records();
                    stop_plan(records.find(&root_session_id, &subagent_id)).map(|plan| match plan {
                        StopPlan::CancelSession(child) => Some(child.to_string()),
                        StopPlan::AlreadyEnded => None,
                    })
                };
                let result = match child {
                    Ok(Some(child)) => {
                        let sent = cx.send_notification(CancelNotification::new(&SessionId::new(child.as_str())));
                        if sent.is_ok() {
                            super::child_requests::end_of(&driver_state, &child).await;
                        }
                        sent.map(|()| StopSubagentOutcome::Sent)
                            .map_err(|error| StopSubagentError::Failed(error.to_string()))
                    }
                    Ok(None) => Ok(StopSubagentOutcome::AlreadyEnded),
                    Err(refusal) => Err(refusal),
                };
                let _ = reply.send(result);
            }

            AcpCommand::StopSubagentsIn {
                root_session_id,
                turns,
            } => {
                let children = driver_state.lock().stoppable_in(&root_session_id, &turns);
                for child in children {
                    let cancel = CancelNotification::new(&SessionId::new(child.as_str()));
                    if let Err(error) = cx.send_notification(cancel) {
                        log::warn!("[acp] a subagent of a stopped job was not told: {error}");
                    }
                }
            }

            AcpCommand::UpsertSubagent {
                record,
                content,
                allow_resume,
                reply,
            } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_state = driver_state.clone();
                let req_persistence = persistence.clone();
                let req_sinks = sinks.clone();
                let req_agent_id = agent_id.clone();
                spawn_request(&cx, slot, async move {
                    let now = crate::acp::session_persistence::now_millis();
                    let updates = {
                        let mut state = req_state.lock();
                        super::native_subagents::orchestrated_updates_with(
                            &mut state,
                            record,
                            content.as_deref(),
                            now,
                            allow_resume,
                        )
                    };
                    let result = super::native_subagents::deliver_routed(
                        &req_state,
                        req_persistence.as_ref(),
                        &req_sinks,
                        &req_agent_id,
                        updates,
                    )
                    .await
                    .map_err(|e| e.to_string());
                    send_reply(&task_slot, result);
                });
            }

            AcpCommand::SetMode {
                session_id,
                mode_id,
                reply,
            } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                let req_sinks = sinks.clone();
                let req_agent_id = agent_id.clone();
                let req_state = driver_state.clone();
                spawn_request(&cx, slot, async move {
                    let mode_id = agent_client_protocol::v1::schema::SessionModeId::new(mode_id);
                    let request = SetSessionModeRequest::new(&session_id, mode_id.clone());
                    let switch = req_state.lock().mode_switches().begin(&session_id.0);
                    let answer = req_cx.send_request(request).block_task().await;
                    match answer {
                        Ok(_) => {
                            let reported = req_state.lock().mode_switches().took_mode(
                                switch,
                                &session_id.0,
                                &mode_id.0,
                            );
                            // The durable log learns the switch here: the
                            // agent need not echo a `current_mode_update`.
                            // One it did send says which mode it is in.
                            let mode_id = reported.by_mode.clone().map_or(mode_id, Into::into);
                            let event = events::ModeUpdateEvent {
                                agent_id: req_agent_id,
                                session_id,
                                current_mode_id: mode_id,
                                available_modes: Vec::new(),
                            };
                            events::fan_out(
                                &req_sinks,
                                Some(event.session_id.0.as_str()),
                                events::EVENT_MODE_UPDATE,
                                &event,
                            );
                            send_reply(&task_slot, Ok(reported.all()));
                        }
                        Err(e) => {
                            req_state.lock().mode_switches().end(switch);
                            send_reply(&task_slot, Err(e.to_string()));
                        }
                    }
                });
            }

            AcpCommand::SetModel {
                session_id,
                model_id,
                reopens,
                reply,
            } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                let req_sinks = sinks.clone();
                let req_agent_id = agent_id.clone();
                let req_state = driver_state.clone();
                spawn_request(&cx, slot, async move {
                    // ACP 0.14 removed `session/set_model`; the model is now a
                    // `select`-kind config option (category = Model). Its configId
                    // is the agent-provided option id (cached at session/new from
                    // the agent's `config_options`), falling back to the `"model"`
                    // convention when the agent didn't advertise one. `model_id` is
                    // the option value id the renderer picked.
                    //
                    // Issue #822: a session whose models came only from the legacy
                    // `models` field has no Model config option to set; it switches
                    // with the legacy `session/set_model` request instead (Hermes
                    // Agent). On success the updated list is fanned out as
                    // `models_update`, so every client and the durable log (the
                    // reload controls and the session index model) see it.
                    let (config_id, legacy_only) = {
                        let state = req_state.lock();
                        (
                            state.model_config_id(&session_id.0),
                            state.is_legacy_models(&session_id.0),
                        )
                    };
                    if legacy_only {
                        let result = send_legacy_set_model(&req_cx, &session_id.0, &model_id).await;
                        match &result {
                            Ok(()) => {
                                log::info!(
                                    "[acp] session {} switched model via legacy session/set_model",
                                    crate::logging::redact_session_id(&session_id.0)
                                );
                                let models = {
                                    let mut state = req_state.lock();
                                    state.turn_models().switch(&session_id.0, &model_id);
                                    state.switch_legacy_model(&session_id.0, &model_id)
                                };
                                if let Some(models) = models {
                                    let event = events::ModelsUpdateEvent {
                                        agent_id: req_agent_id,
                                        session_id: session_id.clone(),
                                        models,
                                    };
                                    events::fan_out(
                                        &req_sinks,
                                        Some(event.session_id.0.as_str()),
                                        events::EVENT_MODELS_UPDATE,
                                        &event,
                                    );
                                }
                            }
                            Err(_) => log::warn!(
                                "[acp] session {} legacy session/set_model failed",
                                crate::logging::redact_session_id(&session_id.0)
                            ),
                        }
                        send_reply(&task_slot, result.map(|()| false));
                        return;
                    }
                    let config_id = config_id.unwrap_or_else(|| "model".to_string());
                    let option = config_id.clone();
                    let request = SetSessionConfigOptionRequest::new(
                        &session_id,
                        config_id,
                        model_id.as_str(),
                    );
                    let switch = req_state.lock().mode_switches().begin(&session_id.0);
                    match req_cx.send_request(request).block_task().await {
                        Ok(response) => {
                            let during_reopen = {
                                let mut state = req_state.lock();
                                state.turn_models().switch(&session_id.0, &model_id);
                                state.mode_switches().took_options(
                                    switch,
                                    &session_id.0,
                                    &serde_json::json!(response.config_options),
                                );
                                let model = Value::from(model_id);
                                reopens.note_pick(&req_agent_id, &session_id, &option, &model)
                            };
                            let event = ConfigOptionsUpdateEvent {
                                agent_id: req_agent_id,
                                session_id,
                                config_options: response.config_options.clone(),
                            };
                            events::fan_out(
                                &req_sinks,
                                Some(event.session_id.0.as_str()),
                                events::EVENT_CONFIG_OPTIONS_UPDATE,
                                &event,
                            );
                            send_reply(&task_slot, Ok(during_reopen));
                        }
                        Err(e) => {
                            req_state.lock().mode_switches().end(switch);
                            send_reply(&task_slot, Err(e.to_string()));
                        }
                    }
                });
            }

            AcpCommand::SetConfigOption {
                session_id,
                config_id,
                value,
                reopens,
                reply,
            } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                let req_sinks = sinks.clone();
                let req_agent_id = agent_id.clone();
                let req_persistence = persistence.clone();
                let req_state = driver_state.clone();
                let picked_model = match &value {
                    ConfigOptionValue::Text(text)
                        if driver_state
                            .lock()
                            .model_config_id(&session_id.0)
                            .is_some_and(|id| id == config_id) =>
                    {
                        Some(text.clone())
                    }
                    _ => None,
                };
                spawn_request(&cx, slot, async move {
                    let (option, asked) = (config_id.clone(), value.to_json());
                    let request = match &value {
                        ConfigOptionValue::Text(text) => SetSessionConfigOptionRequest::new(
                            &session_id,
                            config_id,
                            text.as_str(),
                        ),
                        ConfigOptionValue::Bool(flag) => {
                            SetSessionConfigOptionRequest::new(&session_id, config_id, *flag)
                        }
                    };
                    let switch = req_state.lock().mode_switches().begin(&session_id.0);
                    let result = if profile.lenient_config_option_ack {
                        match UntypedMessage::new("session/set_config_option", &request) {
                            Ok(message) => req_cx
                                .send_request(message)
                                .block_task()
                                .await
                                .map_err(|e| e.to_string())
                                .and_then(factory_config_option_result),
                            Err(e) => Err(e.to_string()),
                        }
                    } else {
                        req_cx
                            .send_request(request)
                            .block_task()
                            .await
                            .map(|response| Some(response.config_options))
                            .map_err(|e| e.to_string())
                    };
                    let (during_reopen, reported) = {
                        let mut state = req_state.lock();
                        let during_reopen = result.is_ok()
                            && reopens.note_pick(&req_agent_id, &session_id, &option, &asked);
                        let (switches, session) = (state.mode_switches(), &session_id.0);
                        let reported = match &result {
                            Ok(Some(options)) => {
                                let options = serde_json::json!(options);
                                switches.took_options(switch, session, &options)
                            }
                            Ok(None) => switches.took_option(switch, session, &option, &asked),
                            Err(_) => switches.end(switch),
                        };
                        (during_reopen, reported.all())
                    };
                    match result {
                        Ok(Some(config_options)) => {
                            // Keep the cached Model-selector configId fresh in case
                            // the agent reorganized its config options.
                            if let Some(id) = events::model_config_id_from_options(Some(
                                config_options.as_slice(),
                            )) {
                                req_state
                                    .lock()
                                    .set_model_config_id(session_id.0.clone(), id);
                            }
                            // A Model `select` option supersedes a legacy-only
                            // model list. Same rule as `resolve_models` (first
                            // Model-category option must be a `select`), so a
                            // non-select Model option keeps the legacy marker.
                            if advertises_model_config_option(Some(config_options.as_slice())) {
                                req_state.lock().clear_legacy_models(&session_id.0);
                            }
                            req_state
                                .lock()
                                .turn_models()
                                .note_options(&session_id.0, &config_options);
                            let event = ConfigOptionsUpdateEvent {
                                agent_id: req_agent_id,
                                session_id,
                                config_options: config_options.clone(),
                            };
                            events::fan_out(
                                &req_sinks,
                                Some(event.session_id.0.as_str()),
                                events::EVENT_CONFIG_OPTIONS_UPDATE,
                                &event,
                            );
                            let options = Some(config_options);
                            let set = OptionSet {
                                options,
                                reported,
                                during_reopen,
                            };
                            send_reply(&task_slot, Ok(set));
                        }
                        Ok(None) => {
                            log::info!(
                                "[acp] Factory Droid accepted a config option without a snapshot"
                            );
                            if let Some(model) = picked_model {
                                req_state
                                    .lock()
                                    .turn_models()
                                    .switch(&session_id.0, &model);
                            }
                            let known = options_after_ack(
                                &req_state,
                                req_persistence.as_ref(),
                                &session_id.0,
                                &option,
                                &asked,
                            )
                            .await;
                            if let Some(config_options) = known {
                                let event = ConfigOptionsUpdateEvent {
                                    agent_id: req_agent_id,
                                    session_id,
                                    config_options,
                                };
                                events::fan_out(
                                    &req_sinks,
                                    Some(event.session_id.0.as_str()),
                                    events::EVENT_CONFIG_OPTIONS_UPDATE,
                                    &event,
                                );
                            }
                            let options = None;
                            let set = OptionSet {
                                options,
                                reported,
                                during_reopen,
                            };
                            send_reply(&task_slot, Ok(set));
                        }
                        Err(e) => send_reply(&task_slot, Err(e)),
                    }
                });
            }

            AcpCommand::RespondPermission {
                request_id,
                outcome,
                reply,
            } => {
                let pending = {
                    let mut state = driver_state.lock();
                    let pending = state.take_permission(&request_id);
                    // A cancelled permission's call never runs.
                    if let Some(permission) = pending
                        .as_ref()
                        .filter(|_| matches!(outcome, RequestPermissionOutcome::Cancelled))
                    {
                        state
                            .background_commands()
                            .permission_cancelled(&permission.session_id, &permission.tool_call_id);
                    }
                    pending
                };
                match pending {
                    Some(permission) => {
                        let option = serde_json::to_value(&outcome).ok()
                            .and_then(|v| v.get("optionId").and_then(serde_json::Value::as_str).map(str::to_string));
                        let result = permission
                            .responder
                            .respond(RequestPermissionResponse::new(outcome));
                        if let Some(store) = crate::crew::installed() {
                            let saved = if result.is_ok() {
                                store.answered(&request_id, option)
                            } else {
                                store.requests.expire(std::slice::from_ref(&request_id))
                            };
                            if saved.is_err() { log::warn!("[crew-approvals] response state could not be saved"); }
                        }
                        let _ = reply.send(result.map_err(|e| e.to_string()));
                    }
                    None => {
                        let _ =
                            reply.send(Err(format!("unknown permission request: {request_id}")));
                    }
                }
            }

            AcpCommand::AnswerQuestion {
                question_id,
                values,
                reply,
            } => {
                // Issue #411: resolve the parked `_session/question` responder
                // exactly once. `Some(values)` → the selected option values;
                // `None` → cancelled. Unknown id (already resolved / drained)
                // mirrors the permission race-loser path.
                let pending = driver_state.lock().take_question(&question_id);
                match pending {
                    Some(question) => {
                        let payload = match &values {
                            Some(values) => serde_json::json!({
                                "questionId": question_id,
                                "values": values,
                            }),
                            None => serde_json::json!({
                                "questionId": question_id,
                                "cancelled": true,
                            }),
                        };
                        let result = question.responder.respond(payload);
                        let _ = reply.send(result.map_err(|e| e.to_string()));
                    }
                    None => {
                        // Issue #784: an `ask_user` call parked by the host MCP server.
                        if host_plan_server.answer_ask(&question_id, values) {
                            let _ = reply.send(Ok(()));
                        } else {
                            let _ =
                                reply.send(Err(format!("unknown question request: {question_id}")));
                        }
                    }
                }
            }

            AcpCommand::Authenticate {
                method_id,
                credential,
                reply,
            } => {
                let slot = reply_slot(reply);
                let meta = match &credential {
                    None => None,
                    Some(AuthCredential::Gateway(gateway)) => Some(gateway_auth_meta(gateway)),
                    Some(AuthCredential::ApiKey(key)) => match api_key_shapes.get(&method_id) {
                        Some(shape) => Some(api_key_auth_meta(*shape, key)),
                        None => {
                            log::warn!(
                                "[acp] agent {agent_id}: refused an API key for '{method_id}', \
                                 which does not take one"
                            );
                            send_reply(
                                &slot,
                                Err(format!(
                                    "sign-in method '{method_id}' does not take an API key"
                                )),
                            );
                            continue;
                        }
                    },
                };
                let task_slot = slot.clone();
                let log_agent_id = agent_id.clone();
                let req_state = driver_state.clone();
                let req_sinks = sinks.clone();
                driver_state.lock().sign_in().begin_authenticate();
                let mut request = AuthenticateRequest::new(method_id.clone());
                if let Some(meta) = meta {
                    request = request.meta(meta);
                }
                let codex = super::codex_gateway::is_codex(&agent_id);
                let pending = super::auth_cancel::send(&cx, &agent_id, request, codex);
                spawn_request(&cx, slot, async move {
                    let carrying = match &credential {
                        None => "",
                        Some(AuthCredential::Gateway(_)) => " with a gateway",
                        Some(AuthCredential::ApiKey(_)) => " with a typed API key",
                    };
                    log::info!(
                        "[acp] agent {log_agent_id} authenticating via '{method_id}'{carrying}"
                    );
                    let result = pending.outcome(credential.as_ref()).await;
                    if result.is_ok() {
                        super::codex_gateway::signed_in(&log_agent_id, credential.as_ref());
                    }
                    let raised = req_state.lock().sign_in().end_authenticate();
                    if let Some(prompt) = raised {
                        super::sign_in::settle_sign_in(
                            &req_sinks,
                            &log_agent_id,
                            prompt,
                            "authenticate ended",
                        );
                    }
                    send_reply(&task_slot, result);
                });
            }

            AcpCommand::Logout { reply } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                let log_agent_id = agent_id.clone();
                spawn_request(&cx, slot, async move {
                    log::info!("[acp] agent {log_agent_id} logout");
                    let result = req_cx
                        .send_request(LogoutRequest::new())
                        .block_task()
                        .await
                        .map(|_| ())
                        .map_err(|e| e.to_string());
                    if result.is_ok() {
                        super::codex_gateway::signed_out(&log_agent_id);
                    }
                    send_reply(&task_slot, result);
                });
            }

            AcpCommand::DeleteSession { session_id, reply } => {
                let slot = reply_slot(reply);
                let task_slot = slot.clone();
                let req_cx = cx.clone();
                // No new turn starts until the delete is answered.
                let ending = EndingSession {
                    state: driver_state.clone(),
                    persistence: persistence.clone(),
                    plan_server: host_plan_server.clone(),
                    sinks: sinks.clone(),
                    agent_id: agent_id.clone(),
                    session_id: session_id.clone(),
                    left_copy: None,
                    _reserved: ClosingReservation::new(
                        driver_state.clone(),
                        session_id.0.to_string(),
                    ),
                };
                spawn_request(&cx, slot, async move {
                    let request = DeleteSessionRequest::new(&session_id);
                    let request = req_cx.send_request(request).block_task();
                    let result = ending.delete(request).await;
                    send_reply(&task_slot, result);
                });
            }

            AcpCommand::RespondElicitation {
                request_id,
                action,
                content,
                reply,
            } => {
                let pending = super::outliving::take_elicitation(
                    &driver_state,
                    &sinks,
                    &host_plan_server,
                    &agent_id,
                    &request_id,
                    &action,
                    content.as_ref(),
                );
                if let Some(elicitation) = pending {
                    let response = elicitation_response(&action, content);
                    let result = elicitation.responder.respond(response);
                    let _ = reply.send(result.map_err(|e| e.to_string()));
                    continue;
                }
                let answered = driver_state
                    .lock()
                    .sign_in()
                    .answer(&request_id, action == "accept");
                let Some(answered) = answered else {
                    let _ = reply.send(Err(format!("unknown elicitation request: {request_id}")));
                    continue;
                };
                log::info!("[acp] agent {agent_id} sign-in prompt {request_id} answered: {action}");
                let result = match answered.responder {
                    Some(responder) => responder
                        .respond(elicitation_response(&action, None))
                        .map_err(|e| e.to_string()),
                    None => Ok(()),
                };
                if answered.settled {
                    super::sign_in::announce_sign_in_resolved(&sinks, &agent_id, request_id);
                }
                let _ = reply.send(result);
            }
        }
    }

    Ok(())
}

/// Clears the agent's `ask_user` idle signal however the command loop ends.
struct IdleSignalGuard {
    server: Arc<crate::acp::host_mcp::parent::HostPlanServer>,
    agent_id: String,
}

impl Drop for IdleSignalGuard {
    fn drop(&mut self) {
        self.server.clear_idle_signal(&self.agent_id);
    }
}

/// Spawn an agent→client request task on the connection, keeping the command
/// loop free to service other commands (notably `RespondPermission`) while it
/// runs (the C1 fix).
///
/// The request's `reply` sender lives in a shared [`ReplySlot`]: the spawned
/// task sends the real result through it, but if spawning fails (the connection
/// is winding down) this helper sends an explicit error instead of dropping the
/// sender — otherwise the caller would see the generic "agent thread dropped
/// the reply" rather than the real cause (L5).
///
/// The spawned task itself must always resolve to `Ok(())`; a spawned task that
/// returns `Err` would tear down the whole connection.
pub(super) fn spawn_request<T, Fut>(cx: &ConnectionTo<Agent>, slot: ReplySlot<T>, task: Fut)
where
    T: Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    if let Err(e) = cx.spawn(async move {
        task.await;
        Ok(())
    }) {
        send_reply(&slot, Err(format!("failed to dispatch request: {e}")));
    }
}

/// A reply sender shared between a spawned request task and the command loop so
/// the loop can still surface a real error if the task fails to spawn (L5).
/// Whichever side resolves first takes the sender; the other becomes a no-op.
pub(super) type ReplySlot<T> = Arc<Mutex<Option<oneshot::Sender<Result<T, String>>>>>;

/// Wrap a reply sender in a shared, take-once slot.
pub(super) fn reply_slot<T>(reply: oneshot::Sender<Result<T, String>>) -> ReplySlot<T> {
    Arc::new(Mutex::new(Some(reply)))
}

/// Send through a [`ReplySlot`] exactly once; subsequent sends are ignored.
pub(super) fn send_reply<T>(slot: &ReplySlot<T>, value: Result<T, String>) {
    if let Some(tx) = slot.lock().take() {
        let _ = tx.send(value);
    }
}

/// The `initialize` every agent gets.
pub(super) fn host_initialize(
    allow_terminal: bool,
    native_subagents: bool,
    prompt_suggestions: bool,
) -> Result<UntypedMessage, String> {
    let request = InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(client::client_capabilities(allow_terminal))
        .client_info(Implementation::new("troupe", env!("CARGO_PKG_VERSION")).title("Troupe"));
    initialize_message_with(&request, native_subagents, prompt_suggestions)
}

/// Typed initialize plus the capabilities set as raw JSON: Codex gateway
/// auth, prompt suggestions, and (verified Claude and Codex adapters) native
/// subagent sessions.
#[cfg(test)]
pub(super) fn initialize_message(
    request: &InitializeRequest,
    native_subagents: bool,
) -> Result<UntypedMessage, String> {
    initialize_message_with(request, native_subagents, true)
}

pub(super) fn initialize_message_with(
    request: &InitializeRequest,
    native_subagents: bool,
    prompt_suggestions: bool,
) -> Result<UntypedMessage, String> {
    let mut value = serde_json::to_value(request).map_err(|error| error.to_string())?;
    if native_subagents {
        super::native_subagents::advertise_subagents(&mut value);
    }
    if prompt_suggestions {
        super::prompt_suggestions::advertise_prompt_suggestions(&mut value);
    }
    if let Some(auth) = value
        .get_mut("clientCapabilities")
        .and_then(|caps| caps.get_mut("auth"))
        .and_then(|auth| auth.as_object_mut())
    {
        auth.insert("gateway".to_string(), serde_json::json!({}));
    }
    UntypedMessage::new("initialize", &value).map_err(|error| error.to_string())
}

/// The answer to `request`, typed and raw: the schema has no field for the
/// `usage` some agents add, which telemetry counts.
async fn send_prompt(
    cx: &ConnectionTo<Agent>,
    request: &PromptRequest,
) -> Result<(PromptResponse, Value), agent_client_protocol::Error> {
    let message = request.to_untyped_message()?;
    let method = message.method.clone();
    let raw = cx.send_request(message).block_task().await?;
    Ok((PromptResponse::from_json(&method, raw.clone())?, raw))
}

/// A plan limit becomes a turn error, so the host and the renderer can
/// switch accounts: the failure message an Antigravity turn ended on
/// (`failure`), else a Codex plan limit on the prompt result. Any other
/// result keeps its stop reason.
fn plan_limit_outcome(
    response: &PromptResponse,
    failure: Option<crate::acp::antigravity_accounts::usage::AntigravityTurnFailure>,
    model: Option<crate::telemetry::model_kind::ModelKind>,
) -> Result<StopReason, events::AcpErrorDetail> {
    if let Some(failure) = failure {
        return Err(events::AcpErrorDetail::antigravity_turn_failure(
            failure,
            model,
            chrono::Utc::now().timestamp_millis(),
        ));
    }
    codex_plan_limit_outcome(response)
}

/// A Codex plan-limit on the prompt result becomes a turn error, so the
/// renderer can switch accounts. Any other result keeps its stop reason.
fn codex_plan_limit_outcome(
    response: &PromptResponse,
) -> Result<StopReason, events::AcpErrorDetail> {
    let kind = response.meta.as_ref().and_then(|meta| {
        crate::acp::codex_accounts::usage::codex_plan_limit_kind(&serde_json::Value::Object(
            meta.clone(),
        ))
    });
    if let Some(kind) = kind {
        return Err(events::AcpErrorDetail::codex_plan_limit(kind));
    }
    Ok(response.stop_reason)
}

fn api_key_auth_meta(shape: ApiKeyShape, key: &ApiKey) -> Meta {
    let value = match shape {
        ApiKeyShape::Object => serde_json::json!({ "apiKey": key.secret() }),
        ApiKeyShape::Text => serde_json::Value::String(key.secret().to_string()),
    };
    Meta::from_iter([("api-key".to_string(), value)])
}

pub(super) fn gateway_auth_meta(gateway: &GatewayAuthInput) -> Meta {
    let mut body = serde_json::Map::new();
    body.insert(
        "baseUrl".to_string(),
        serde_json::Value::String(gateway.base_url.clone()),
    );
    if let Some(key) = gateway.api_key.as_ref().filter(|key| !key.is_empty()) {
        body.insert(
            "headers".to_string(),
            serde_json::json!({ "Authorization": format!("Bearer {key}") }),
        );
    }
    Meta::from_iter([("gateway".to_string(), serde_json::Value::Object(body))])
}

pub(super) fn cancel_elicitation(item: PendingElicitation) {
    let _ = item
        .responder
        .respond(CreateElicitationResponse::new(ElicitationAction::Cancel));
}

pub(crate) fn elicitation_response(
    action: &str,
    content: Option<serde_json::Map<String, Value>>,
) -> CreateElicitationResponse {
    match action {
        "accept" => {
            let mut fields = BTreeMap::new();
            if let Some(content) = content {
                for (key, value) in content {
                    let converted = match value {
                        Value::Bool(flag) => Some(ElicitationContentValue::Boolean(flag)),
                        Value::String(text) => Some(ElicitationContentValue::String(text)),
                        Value::Number(number) => number
                            .as_i64()
                            .map(ElicitationContentValue::Integer)
                            .or_else(|| number.as_f64().map(ElicitationContentValue::Number)),
                        // Multi-select answers arrive as string arrays (issue
                        // #935). An array holding ANY non-string element is
                        // unrepresentable — the key is dropped, no panic.
                        Value::Array(items) => items
                            .into_iter()
                            .map(|item| match item {
                                Value::String(text) => Some(text),
                                _ => None,
                            })
                            .collect::<Option<Vec<String>>>()
                            .map(ElicitationContentValue::StringArray),
                        _ => None,
                    };
                    match converted {
                        Some(converted) => {
                            fields.insert(key, converted);
                        }
                        None => {
                            // Counts only — answer keys/values are payload.
                            log::warn!(
                                "[acp] elicitation response dropped an unrepresentable \
                                 content value"
                            );
                        }
                    }
                }
            }
            CreateElicitationResponse::new(ElicitationAcceptAction::new().content(fields))
        }
        "decline" => CreateElicitationResponse::new(ElicitationAction::Decline),
        _ => CreateElicitationResponse::new(ElicitationAction::Cancel),
    }
}

fn init_failure(message: &str, class: AgentFailureClass) -> Result<InitOutcome, InitFailure> {
    Err(InitFailure {
        message: message.to_string(),
        class: Some(class),
    })
}
