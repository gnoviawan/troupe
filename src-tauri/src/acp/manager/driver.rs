use super::exit::announced_reason;
use super::*;
use crate::acp::agent_process::TreeKillAgent;
use crate::acp::session::child_requests::ChildRequestKind;
use crate::acp::session::RequestElicitationRoute;
use crate::acp::v2_bridge::wire::{find_program_of, Offer};

/// Entry point for an agent's dedicated driver thread.
///
/// Builds a current-thread Tokio runtime and drives the ACP connection to
/// completion. All `!Send`-sensitive connection work is confined here.
///
/// On exit (for any reason — clean shutdown, agent crash, or initialize
/// failure) the thread reaps itself from the registry and, if it had actually
/// spawned (`spawned` is true), emits the appropriate disconnect/close events.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_agent(
    config: AgentConfig,
    sinks: Vec<Arc<dyn EventSink>>,
    codex_agent: Arc<crate::acp::codex_agent::CodexAgentService>,
    host_plan_server: Arc<crate::acp::host_mcp::parent::HostPlanServer>,
    mcp_registry: crate::automation::mcp::ProjectMcpServers,
    agent_id: AgentId,
    command_rx: mpsc::UnboundedReceiver<AcpCommand>,
    init_tx: oneshot::Sender<Result<InitOutcome, InitFailure>>,
    agents: Arc<Mutex<HashMap<AgentId, AgentEntry>>>,
    reaped: Arc<AtomicBool>,
    exit: Arc<ExitSignal>,
    start_error: Arc<Mutex<Option<String>>>,
    stderr_ring: Arc<StderrRing>,
    persistence: Option<Arc<SessionPersistence>>,
    sessions: SubagentSessions,
) {
    warn_if_pidfd_reaper();
    let _claude_status = super::claude_status::Attached::of(&agent_id);
    // True once `initialize` succeeded and the agent was surfaced to the
    // renderer via `acp:agent_spawned`. We only emit disconnect/error events
    // for agents the renderer actually saw (L4/F5).
    let spawned = Arc::new(AtomicBool::new(false));
    // Shared with the connection handlers and the command loop. Created here so
    // that, even if the agent crashes and `main_fn` is dropped mid-await, this
    // teardown code can still drain leaked permissions and discover which
    // sessions were active for `acp:session_closed`.
    let driver_state = Arc::new(Mutex::new(DriverState::new()));

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = init_tx.send(Err(InitFailure {
                message: format!("failed to build runtime: {e}"),
                class: None,
            }));
            *start_error.lock() = Some(format!("failed to build runtime: {e}"));
            return;
        }
    };

    let profile = AgentRuntimeProfile::for_spawn(&config, sessions);
    let _gateway = super::codex_gateway::attach(&agent_id, &config, &agents);
    let agent_kind = agent_kind(&config).to_string();
    let agent_command = config.command.clone();
    host_plan_server.limit_asks_of(&agent_id.0, &config);
    let result = runtime.block_on(drive_connection(
        config,
        sinks.clone(),
        codex_agent.clone(),
        host_plan_server.clone(),
        mcp_registry,
        agent_id.clone(),
        command_rx,
        init_tx,
        spawned.clone(),
        driver_state.clone(),
        persistence.clone(),
        profile,
        stderr_ring.clone(),
    ));

    host_plan_server.forget_ask_limit(&agent_id.0);
    let was_spawned = spawned.load(Ordering::Acquire);

    // Drain any permissions that leaked because the connection ended (crash /
    // disconnect) without the loop resolving them. The connection is gone, so
    // responding may fail silently — that is fine; the point is to not hold the
    // responders forever (H3).
    let (leaked, active_sessions, active_session_count) = {
        let mut state = driver_state.lock();
        (
            state.drain_all(),
            state.active_session_ids(),
            state.active_session_count(),
        )
    };
    // A connection teardown can drop an in-flight prompt task before its normal
    // completion cleanup runs. Remove every surviving session's auth, cache,
    // and route so stale MCP children cannot target a later session.
    for session_id in &active_sessions {
        host_plan_server.unregister_session(&agent_id.0, session_id);
    }
    leaked.cancel_now();
    // Issue #411: resolve leaked questions as cancelled too (the connection is
    // gone, so responding may fail silently — the point is to not hold the
    // responders forever).
    let leaked_questions = driver_state.lock().drain_all_questions();
    for question in leaked_questions {
        let _ = question.responder.respond(serde_json::json!({
            "questionId": question.question_id,
            "cancelled": true,
        }));
    }

    // The SDK dropped the command loop and every spawned turn task when the
    // connection closed, so a turn that was still active never reached its own
    // terminator. Append one `crashed` `prompt_complete` per active turn
    // BEFORE the writers are finalized, so reopen never reports the turn open
    // (ACPM-F1). On process shutdown the `interrupted` marker owns that role
    // (`SessionPersistence::shutdown` scans for the unterminated turn), so the
    // markers are only drained.
    if persistence
        .as_ref()
        .is_some_and(|persistence| persistence.is_process_shutdown())
    {
        driver_state.lock().drain_active_turns();
    } else {
        emit_crash_terminators(&driver_state, &sinks, &agent_id);
    }
    native_subagents::settle_orphaned_runs(
        &runtime,
        &driver_state,
        persistence.as_ref(),
        &sinks,
        &agent_id,
    );
    subagent_settle::settle_native_work(
        &runtime,
        &driver_state,
        persistence.as_ref(),
        &sinks,
        &agent_id,
    );

    // Self-reap: remove our own registry entry so a crashed/EOFed agent does
    // not linger in `list_agents` with a dead command channel. We do NOT join
    // our own handle here (a thread cannot join itself); `kill`/`kill_all` may
    // still hold the handle, and joining a finished thread returns promptly.
    // The `reaped` flag (set under the same lock the registrar checks) closes
    // the race where init succeeded but the agent exited before registration.
    {
        let mut map = agents.lock();
        reaped.store(true, Ordering::Release);
        map.remove(&agent_id);
    }
    host_plan_server.forget_agent(&agent_id.0);
    codex_agent.forget_live_agent(&agent_id);
    // Only surface lifecycle events for an agent the renderer actually saw.
    // A kill, reap or crash is announced to every sink with its reason; only
    // process shutdown (`kill_all`) stays silent.
    let exit_reason = announced_reason(exit.get());

    // If the agent never finished initializing, the connection error IS the
    // start-failure reason (e.g. the subprocess could not be spawned). Record it
    // BEFORE the lifecycle gate below so the awaiting `spawn` caller can surface
    // the real error instead of the generic "did not initialize" message. This
    // must run regardless of `was_spawned`/the exit reason (those gate only
    // the renderer-facing lifecycle events).
    if !was_spawned {
        if let Err(detail) = &result {
            *start_error.lock() = Some(detail.message.clone());
        }
    }

    let mut persistence_failures = Vec::new();
    if let Some(persistence) = &persistence {
        // #842 / #880: `stopReason: interrupted` means the server or desktop
        // app is exiting, and replay shows that as a restart note. A single
        // agent Stop/kill, crash, or disconnect keeps the plain finalize
        // (no marker). `kill_all` sets the process-shutdown flag first and
        // leaves these writers installed so `SessionPersistence::shutdown`
        // can drain queued chunks, append the marker, and persist `Closed`.
        if persistence.is_process_shutdown() {
            // The count comes from `active_session_count()` (the session-roots
            // map length read under the same lock), not `active_sessions.len()`
            // — CodeQL taints the id vector and would flag even its `.len()`
            // flowing into the log sink.
            log::info!(
                "[acp] process shutdown: leaving {active_session_count} session writer(s) for the interrupted-marker close"
            );
        } else {
            for session in &active_sessions {
                let status = if result.is_err() {
                    PersistedSessionStatus::Error
                } else {
                    PersistedSessionStatus::Closed
                };
                if let Err(error) = runtime.block_on(persistence.finalize_session_for(
                    session,
                    status,
                    Some(agent_id.0.as_str()),
                )) {
                    // Story 8 (web honesty): the teardown finalize's job is
                    // already done when the writer is stopped (its own Shutdown
                    // arm drained + persisted the metadata) or the session's
                    // runtime is already gone (finalized/deleted concurrently).
                    // Both are benign window-close outcomes, not persistence
                    // failures — route them at info so a clean close does not
                    // emit shutdown-time "failed to finalize" errors. Every
                    // other error (I/O, corrupt, unhealthy queue) is a real
                    // failure and stays on the error channel.
                    if matches!(
                        error,
                        SessionPersistenceError::WriterStopped
                            | SessionPersistenceError::SessionNotFound
                    ) {
                        log::info!(
                            "[acp] session {} writer already stopped or gone; durable record already persisted",
                            crate::logging::redact_session_id(session)
                        );
                    } else {
                        persistence_failures.push(format!(
                            "session {}: {error}",
                            crate::logging::redact_session_id(session)
                        ));
                    }
                }
            }
        }
    }
    if !persistence_failures.is_empty() {
        log::error!(
            "[acp] failed to finalize {} persisted session(s): {}",
            persistence_failures.len(),
            persistence_failures.join("; ")
        );
    }

    if let (true, Some(reason)) = (was_spawned, exit_reason) {
        if reason == AgentExitReason::Crashed {
            if let Err(detail) = result {
                // The crash log names the agent kind, the command basename and
                // the stderr tail; arguments and environment never reach it.
                let logged = if profile.mask_failure_details {
                    "connection failed (details withheld)"
                } else {
                    detail.message.as_str()
                };
                log_agent_failure(
                    "agent crashed",
                    &agent_kind,
                    &agent_command,
                    logged,
                    &stderr_ring,
                );
                crate::telemetry::record_agent_failure(
                    profile.telemetry_agent,
                    crate::telemetry::catalog::AgentFailureClass::Crashed,
                    crate::telemetry::catalog::AgentStage::Running,
                );
                // Story 1.9 FR26: emit the typed `AgentCrashed` event BEFORE
                // `agent_error` (back-compat) + the session/agent close events.
                // The renderer distinguishes "crash" (→ `status: 'error'` +
                // manual restart) from a clean disconnect. Outstanding turn
                // oneshots fail with this.
                if profile.mask_failure_details {
                    // The renderer gets the generic message (agents may echo env
                    // values); the host log keeps the specific detail.
                    log::warn!("[acp] Factory Droid connection failed: {}", detail.message);
                }
                // Masking hides details: drop the structured code/data too.
                let detail = if profile.mask_failure_details {
                    detail.masked("Factory Droid connection failed")
                } else {
                    detail
                };
                let crashed = detail.clone().into_agent_crashed(agent_id.clone(), None);
                events::fan_out(&sinks, None, events::EVENT_AGENT_CRASHED, &crashed);

                let event = detail.into_agent_error(agent_id.clone(), None);
                // Teardown error is agent-level (no session) → sid = None.
                events::fan_out(&sinks, None, events::EVENT_AGENT_ERROR, &event);
            }
        }

        for session in active_sessions {
            let event = SessionClosedEvent {
                agent_id: agent_id.clone(),
                session_id: SessionId::new(session),
                reason,
            };
            events::fan_out(
                &sinks,
                Some(event.session_id.0.as_str()),
                events::EVENT_SESSION_CLOSED,
                &event,
            );
        }

        let event = AgentDisconnectedEvent { agent_id, reason };
        // Agent-level lifecycle event → sid = None.
        events::fan_out(&sinks, None, events::EVENT_AGENT_DISCONNECTED, &event);
    }

    // tokio reads Windows pipes on this runtime's blocking pool, and a read
    // returns only once every writer has closed the pipe. A worker that broke
    // away from the agent's job can hold stderr open long after the agent is
    // gone; dropping the runtime would wait on that read with no bound and
    // hold this thread past `kill`'s join bound. The read thread is left to
    // finish when the worker closes the pipe.
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN_GRACE);
}

/// The v2 offer of an agent the user switched v2 on for. An agent that does
/// not take it starts twice, and the host's own `initialize` waits for that.
fn v2_offer(
    profile: &mut AgentRuntimeProfile,
    allow_terminal: bool,
    agent: &McpServer,
    stderr_ring: &Arc<StderrRing>,
) -> Option<Offer> {
    if !profile.offers_v2 {
        return None;
    }
    let initialize = host_initialize(
        allow_terminal,
        profile.native_subagents,
        super::prompt_suggestions::enabled(),
    )
    .ok()?;
    let Some(limit) = v2_offer_limit(profile.init_timeout, profile.exit_grace) else {
        log::warn!(
            "[acp-v2] the start timeout of {:?} leaves no time to offer ACP v2",
            profile.init_timeout
        );
        return None;
    };
    profile.init_timeout += limit + profile.exit_grace;
    let stderr_ring = stderr_ring.clone();
    Some(Offer {
        initialize: initialize.params,
        limit,
        find_program: find_program_of(agent),
        refused: Arc::new(move || stderr_ring.clear()),
    })
}

/// How long the driver runtime waits for its blocking pool on the way out.
/// Reads of exited processes return at once, so only a pipe still held by an
/// outside process ever uses it up.
const RUNTIME_SHUTDOWN_GRACE: Duration = Duration::from_secs(1);

/// Handle an inbound `session/update` notification from the agent: drop a
/// repeated command list, nudge the active turn's idle deadline, apply the
/// story-3 replay-window suppression, bind tool calls, apply the AD-8 title
/// gate, then fan out to the sinks.
///
/// Extracted from the connection-builder closure so the routing logic can be
/// unit-tested without a live connection (cf. `gate_load_session`).
pub(super) async fn handle_session_notification(
    state: &Mutex<DriverState>,
    persistence: Option<&Arc<SessionPersistence>>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    mut notification: agent_client_protocol::v1::schema::SessionNotification,
) -> Result<(), agent_client_protocol::Error> {
    let Some(update) = super::update_gate::for_clients(notification.update) else {
        return Ok(());
    };
    notification.update = update;
    let session_id = notification.session_id.0.to_string();
    // The rest of a load an import gave up on: the store dropped its session.
    if state.lock().is_abandoned_import(&session_id) {
        state.lock().import_push(&session_id, notification.update);
        return Ok(());
    }
    // A command list that repeats the last one fanned out for the session
    // (same set, any order) is dropped here, before the idle nudge and before
    // the relay allocates a seq: no live event, no durable record, no seq
    // hole. Devin re-sends its unchanged list every ~15 s.
    if let agent_client_protocol::v1::schema::SessionUpdate::AvailableCommandsUpdate(update) =
        &notification.update
    {
        if state
            .lock()
            .is_repeated_commands_update(&session_id, &update.available_commands)
        {
            return Ok(());
        }
    }
    // Any inbound session/update is agent activity — nudge the active turn's
    // idle deadline so a streaming turn never hits the idle timeout.
    // Best-effort: a no-op when no turn is active for this session. Admission
    // (`try_begin_turn` / `try_begin_replay_window`) forbids an active turn
    // overlapping a replay window; the idle nudge stays unconditional as
    // defense-in-depth.
    state.lock().signal_idle(&session_id);
    // Story 3 replay contract: while a `session/load` / `session/resume`
    // replay window is open, drop replayed history (message chunks and tool
    // calls). The persisted JSONL log stays the sole history source. Session
    // state updates (plan, commands, mode, config, usage, session info) are
    // not history and still fan out.
    if is_replayed_history(&notification.update) {
        let imported = {
            let mut state = state.lock();
            if state.is_import_window(&session_id) {
                state.import_push(&session_id, notification.update.clone())
            } else if state.note_replayed_update(&session_id) {
                return Ok(());
            } else {
                None
            }
        };
        if let Some(steps) = imported {
            let failed =
                super::import_steps::record_import_steps(sinks, agent_id, &session_id, steps);
            state.lock().note_import_failures(&session_id, failed);
            return Ok(());
        }
    }
    // Before it is recorded: the host did that when it sent the prompt.
    if state
        .lock()
        .is_copy_of_prompt(&session_id, &notification.update)
    {
        log::debug!(
            "[acp] session {}: dropped the agent's copy of a prompt",
            crate::logging::redact_session_id(&session_id)
        );
        return Ok(());
    }
    // Antigravity reports a used-up quota and other failures as turn text.
    // Mark the session so the turn's end becomes an error (`command_loop`).
    let reported = state
        .lock()
        .quota_hits()
        .note(&session_id, &notification.update);
    if let Some(what) = reported {
        log::info!(
            "[acp-antigravity] session {} reported {what}",
            crate::logging::redact_session_id(&session_id)
        );
    }
    if let agent_client_protocol::v1::schema::SessionUpdate::ConfigOptionUpdate(update) =
        &notification.update
    {
        let mut state = state.lock();
        state
            .turn_models()
            .note_options(&session_id, &update.config_options);
        state
            .mode_switches()
            .note_options(&session_id, &serde_json::json!(update.config_options));
    }
    if let agent_client_protocol::v1::schema::SessionUpdate::CurrentModeUpdate(update) =
        &notification.update
    {
        state
            .lock()
            .mode_switches()
            .note(&session_id, &update.current_mode_id.0);
    }
    let paths = |locations: &[agent_client_protocol::v1::schema::ToolCallLocation]| {
        locations.iter().map(|l| l.path.clone()).collect::<Vec<_>>()
    };
    let tool_call = match &notification.update {
        agent_client_protocol::v1::schema::SessionUpdate::ToolCall(tool_call) => Some((
            tool_call.tool_call_id.0.to_string(),
            Some(tool_call.kind),
            Some(paths(&tool_call.locations)),
            crate::acp::session::claude_tool_name(tool_call.meta.as_ref()),
        )),
        agent_client_protocol::v1::schema::SessionUpdate::ToolCallUpdate(update) => Some((
            update.tool_call_id.0.to_string(),
            update.fields.kind,
            update.fields.locations.as_deref().map(paths),
            crate::acp::session::claude_tool_name(update.meta.as_ref()),
        )),
        _ => None,
    };
    // An update while no prompt turn runs is the agent working on its own
    // (`session::unprompted`). `sweep_unprompted_work` reports its end. Only a
    // session the driver holds counts, and a subagent dispatch never does:
    // the host stamps only changed dispatch records, so the registry decides.
    // The same rule picks the commands it leaves running
    // (`session::background_commands`), in or out of a turn.
    let (started_working, background_commands) = {
        let mut state = state.lock();
        let is_dispatch = tool_call
            .as_ref()
            .is_some_and(|(call, ..)| state.subagent_records().get(&session_id, call).is_some());
        let tracked = !is_dispatch && state.session_root(&session_id).is_some();
        let started_working = tracked
            && !state.is_turn_active(&session_id)
            && state.unprompted().note(
                &session_id,
                &notification.update,
                tokio::time::Instant::now(),
            );
        let commands = tracked
            .then(|| {
                state.background_commands().note(
                    &session_id,
                    &notification.update,
                    crate::web::store::unix_ms(),
                )
            })
            .flatten();
        (started_working, commands)
    };
    if started_working {
        crate::acp::events::emit_agent_working(sinks, agent_id, &session_id, true);
    }
    if let Some(commands) = background_commands {
        crate::acp::events::emit_background_commands(sinks, agent_id, &session_id, commands);
    }
    if let Some((tool_call_id, kind, paths, name)) = tool_call {
        let mut state = state.lock();
        state.note_tool_call(&session_id, &tool_call_id, kind, paths, name);
        state.bind_tool_call(tool_call_id, session_id.clone());
    }
    // AD-8: gate native `session_info_update` fan-out. When the host already
    // owns a higher-precedence title (`BackgroundGenerated` from a prior
    // background-gen flow, or a future `LocalAlias`), suppress the agent's
    // title so the background title survives in the renderer. OpenCode
    // compaction and retry markers travel on the same notification; those
    // still fan out, with the title field omitted. The durable defense in
    // `append_record` is the second layer; this is the fan-out defense.
    let protected_title = is_protected_title_source(
        persistence
            .and_then(|p| p.metadata(&session_id).ok())
            .and_then(|m| m.title_source)
            .as_ref(),
    );
    if protected_title
        && matches!(
            &notification.update,
            agent_client_protocol::v1::schema::SessionUpdate::SessionInfoUpdate(_)
        )
    {
        let notices = session_info_notices(&notification.update);
        if notices.compaction.is_none() && notices.retry.is_none() {
            log::debug!(
                "[acp] session {}: suppressed native session_info_update (title_source is BackgroundGenerated/LocalAlias)",
                crate::logging::redact_session_id(&session_id)
            );
            return Ok(());
        }
        log::debug!(
            "[acp] session {}: forwarded opencode markers without the protected title",
            crate::logging::redact_session_id(&session_id)
        );
        let event = crate::acp::events::SessionInfoUpdateEvent {
            agent_id: agent_id.clone(),
            session_id: crate::acp::SessionId::new(session_id.clone()),
            title: None,
            compaction: notices.compaction,
            retry: notices.retry,
        };
        crate::acp::events::fan_out(
            sinks,
            Some(event.session_id.0.as_str()),
            crate::acp::events::EVENT_SESSION_INFO_UPDATE,
            &event,
        );
        return Ok(());
    }
    super::claude_status::note_update(agent_id, &notification, |s| state.lock().is_turn_active(s));
    client::emit_session_update(sinks, agent_id, notification);
    Ok(())
}

fn session_info_notices(
    update: &agent_client_protocol::v1::schema::SessionUpdate,
) -> crate::acp::events::OpenCodeNotices {
    match update {
        agent_client_protocol::v1::schema::SessionUpdate::SessionInfoUpdate(info) => {
            crate::acp::events::opencode_notices(info.meta.as_ref())
        }
        _ => crate::acp::events::OpenCodeNotices::default(),
    }
}

/// Report the end of agent work outside a prompt turn
/// (`session::unprompted`): sleep until a working session can go quiet, then
/// drop its host tool route and tell every sink which sessions did. Waits
/// without a timer while no session can go quiet.
pub(super) async fn sweep_unprompted_work(
    state: Arc<Mutex<DriverState>>,
    sinks: Vec<Arc<dyn EventSink>>,
    host_plan_server: Arc<crate::acp::host_mcp::parent::HostPlanServer>,
    agent_id: AgentId,
) {
    let wake = state.lock().unprompted().wake();
    loop {
        let deadline = state.lock().unprompted().next_deadline();
        match deadline {
            None => wake.notified().await,
            Some(deadline) => {
                tokio::select! {
                    () = tokio::time::sleep_until(deadline) => {}
                    () = wake.notified() => {}
                }
            }
        }
        let quiet = state
            .lock()
            .unprompted()
            .take_quiet(tokio::time::Instant::now());
        for session_id in quiet {
            host_plan_server.end_unprompted_work(&agent_id.0, &session_id);
            crate::acp::events::emit_agent_working(&sinks, &agent_id, &session_id, false);
        }
    }
}

/// History variants replayed by `session/load` (and sometimes, incorrectly,
/// by `session/resume`). State variants stay live during the replay window.
fn is_replayed_history(update: &agent_client_protocol::v1::schema::SessionUpdate) -> bool {
    use agent_client_protocol::v1::schema::SessionUpdate;
    matches!(
        update,
        SessionUpdate::UserMessageChunk(_)
            | SessionUpdate::AgentMessageChunk(_)
            | SessionUpdate::AgentThoughtChunk(_)
            | SessionUpdate::ToolCall(_)
            | SessionUpdate::ToolCallUpdate(_)
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn drive_connection(
    config: AgentConfig,
    sinks: Vec<Arc<dyn EventSink>>,
    codex_agent: Arc<crate::acp::codex_agent::CodexAgentService>,
    host_plan_server: Arc<crate::acp::host_mcp::parent::HostPlanServer>,
    mcp_registry: crate::automation::mcp::ProjectMcpServers,
    agent_id: AgentId,
    command_rx: mpsc::UnboundedReceiver<AcpCommand>,
    init_tx: oneshot::Sender<Result<InitOutcome, InitFailure>>,
    spawned: Arc<AtomicBool>,
    driver_state: Arc<Mutex<DriverState>>,
    persistence: Option<Arc<SessionPersistence>>,
    mut profile: AgentRuntimeProfile,
    stderr_ring: Arc<StderrRing>,
) -> Result<(), events::AcpErrorDetail> {
    // Forward the agent subprocess's stdio to the log at `debug` (opt-in via
    // `RUST_LOG`). stderr is where agents print auth/login prompts and runtime
    // errors, so it is logged verbatim. stdin/stdout carry the JSON-RPC protocol
    // trace which can include `authenticate` payloads (API keys, OAuth tokens),
    // so by default those are redacted to direction + byte length — enough to
    // confirm streaming/traffic without writing secrets to disk.
    //
    // Set `TROUPE_ACP_TRACE_RAW=1` to log the full stdin/stdout JSON-RPC bodies
    // (diagnostics only — may write secrets to the log; never enable in normal
    // use). Combine with a debug log level to see the trace.
    // Headless browser-open shim (spec-acp-terminal-auth): install a per-agent
    // shim dir of browser-open scripts (`xdg-open`, `gio`, `open`, …) that
    // append the URL to a `urls` sink instead of launching a browser. The dir
    // is injected into the agent's PATH/BROWSER by `to_mcp_server`, and a
    // watcher thread fans each captured URL out as `acp:browser_open_request`
    // so the renderer can show it + accept a paste-back redirect.
    //
    // Always injected on POSIX (spec-acp-terminal-auth): a uniform path — on
    // the desktop app the modal's "Open" button completes the localhost
    // callback natively, on headless termul-server the paste-back replays it.
    // When the gate is off (non-POSIX) or install fails, `shim_dir` is `None`
    // and the agent's browser-open behaves exactly as before.
    #[cfg(unix)]
    let shim_dir = crate::acp::browser_shim::install_shim(&agent_id);
    #[cfg(not(unix))]
    let shim_dir: Option<std::path::PathBuf> = None;

    // Watcher: poll the shim's `urls` sink and fan each captured URL out as an
    // agent-level `acp:browser_open_request`. Dropping the handle stops the
    // thread; it also self-terminates when the shim dir is removed at teardown.
    let vendor = crate::acp::vendor::Setup::of(&config, profile.headless, shim_dir.is_some())
        .map(|setup| setup.with_launch(super::claude_signals::launch(&config, &agent_id, &profile, persistence.as_ref())));
    let opencode = vendor.as_ref().is_some_and(|setup| setup.is_opencode());
    let _known = super::opencode_safety::watch(&driver_state, &config, &agent_id);
    #[cfg(unix)]
    let _shim_watcher = shim_dir.as_ref().map(|dir| {
        let sinks = vendor.as_ref().map_or_else(|| sinks.clone(), |v| v.shim_sinks(&sinks));
        crate::acp::browser_shim::ShimWatcher::spawn(agent_id.clone(), dir.clone(), sinks)
    });

    if config.config_id.as_deref() == Some(crate::acp::antigravity_agent::ANTIGRAVITY_ACP_CONFIG_ID)
    {
        driver_state.lock().quota_hits().enable();
    }
    super::session_ext::prepare(&driver_state, &config);
    let debug_agent_id = agent_id.clone();
    // Windows has no browser-open shim: Antigravity opens the browser itself
    // and prints the sign-in URL to stderr, which is how the sign-in dialog
    // gets its Open/Copy fallback (see `acp::stderr_sign_in`).
    #[cfg(not(unix))]
    let (stderr_sinks, stderr_agent_name) = (sinks.clone(), config.name.clone());
    let redact_output = profile.redact_output;
    let trace_raw = !redact_output
        && crate::brand_env::value("ACP_TRACE_RAW")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let server = config.to_mcp_server(shim_dir.as_deref());
    let mut v2_offer = v2_offer(&mut profile, config.allow_terminal, &server, &stderr_ring);
    if let Some(offer) = v2_offer.as_mut() {
        log::info!("[acp-v2] agent {agent_id}: offering ACP v2 (preview)");
        super::codex_gateway::advertise_in(&agent_id, &mut offer.initialize);
    }
    // `TreeKillAgent` is `AcpAgent` on unix; on Windows it puts the agent in a
    // kill-on-close Job Object so killing it also reaps self-spawned workers.
    let claude = super::claude_signals::adapter(&config, &agent_id, persistence.as_ref());
    let signals = claude.is_some() || opencode || vendor.as_ref().is_some_and(|v| v.signals());
    let agent = TreeKillAgent::new(server)
        .with_exit_grace(profile.exit_grace)
        .with_named_mcp_calls(crate::acp::antigravity_cli::is_cli_launch(&config))
        .with_claude_oneshot_auth(profile.takes_ask_rules)
        .with_v2_offer(v2_offer)
        .with_vendor(vendor)
        .with_filter(claude)
        .with_debug(
            move |line: &str, direction: LineDirection| match direction {
                LineDirection::Stderr => {
                    #[cfg(not(unix))]
                    if let Some(url) = crate::acp::stderr_sign_in::sign_in_url(line) {
                        crate::acp::stderr_sign_in::emit_agent_opened(
                            &stderr_sinks,
                            &debug_agent_id,
                            &stderr_agent_name,
                            url,
                        );
                    }
                    stderr_ring.push(line);
                    if redact_output {
                        log::debug!("[acp] {debug_agent_id} stderr ({} bytes)", line.len());
                    } else {
                        log::debug!("[acp] {debug_agent_id} stderr {line}");
                    }
                }
                LineDirection::Stdin => {
                    if trace_raw {
                        log::debug!("[acp] {debug_agent_id} -> {line}");
                    } else {
                        log::debug!("[acp] {debug_agent_id} -> ({} bytes)", line.len());
                    }
                }
                LineDirection::Stdout => {
                    if trace_raw {
                        log::debug!("[acp] {debug_agent_id} <- {line}");
                    } else {
                        log::debug!("[acp] {debug_agent_id} <- ({} bytes)", line.len());
                    }
                }
            },
        );

    // Per-handler clones (handlers must be `Send` and may be called repeatedly).
    // Each handler gets its own clone of the sink fan-out; `Arc` clones are
    // cheap and `Vec::clone` is N Arc clones (N is tiny: 1 sink in desktop mode
    // today, 2 once Story 1.10 adds the shared-live WS sink).
    let notif_sinks = sinks.clone();
    let notif_agent_id = agent_id.clone();
    let notif_state = driver_state.clone();
    // Lives as long as this connection: dropping the handle aborts it.
    let _unprompted_sweeper =
        tokio_util::task::AbortOnDropHandle::new(tokio::spawn(sweep_unprompted_work(
            driver_state.clone(),
            sinks.clone(),
            host_plan_server.clone(),
            agent_id.clone(),
        )));
    let _child_requests = (profile.native_subagents || (opencode && !profile.headless))
        .then(|| super::child_requests::watch(&driver_state, &sinks, &agent_id));
    if super::gates::is_claude_agent_acp(&config) {
        driver_state.lock().subagent_records().set_no_native_usage();
    }
    let notif_plan_server = host_plan_server.clone();
    // AD-8: capture persistence into the notification closure so the host can
    // gate `session_info_update` fan-out on `title_source`. When a background
    // title (`BackgroundGenerated`) or a future local alias (`LocalAlias`) owns
    // the title, a native agent `session_info_update` is suppressed here (the
    // durable defense in `append_record` is the second layer).
    let notif_persistence = persistence.clone();
    let raw_sinks = sinks.clone();
    let raw_agent_id = agent_id.clone();
    let raw_state = driver_state.clone();
    let raw_persistence = persistence.clone();
    let cursor_sinks = sinks.clone();
    let cursor_agent_id = agent_id.clone();
    let cursor_state = driver_state.clone();
    let cursor_persistence = persistence.clone();
    let perm_sinks = sinks.clone();
    let perm_agent_id = agent_id.clone();
    let perm_state = driver_state.clone();
    let question_sinks = sinks.clone();
    let question_agent_id = agent_id.clone();
    let question_state = driver_state.clone();
    let elicit_sinks = sinks.clone();
    let elicit_agent_id = agent_id.clone();
    let elicit_state = driver_state.clone();
    let elicit_asks = host_plan_server.clone();
    let quota_sinks = sinks.clone();
    let quota_agent_id = agent_id.clone();
    let auth_watch = super::auth_status::AuthStatusWatch::new(&config, &codex_agent, &agent_id);
    let complete_sinks = sinks.clone();
    let complete_agent_id = agent_id.clone();
    let complete_state = driver_state.clone();
    let read_state = driver_state.clone();
    let write_state = driver_state.clone();

    // Terminal capability (P6b): a per-agent registry of ACP command-runner
    // terminals. Handlers are always registered, but they only do work when the
    // agent opted in (`allow_terminal`); the real gate is the capability
    // advertisement (default false), so a compliant agent never calls these
    // unless allowed. The registry is torn down with the driver thread.
    let allow_terminal = config.allow_terminal;
    let terminals = Arc::new(Mutex::new(crate::acp::terminal::TerminalRegistry::new()));
    let term_create = terminals.clone();
    let term_create_state = driver_state.clone();
    let term_output = terminals.clone();
    let term_output_state = driver_state.clone();
    let term_wait = terminals.clone();
    let term_wait_state = driver_state.clone();
    let term_kill = terminals.clone();
    let term_kill_state = driver_state.clone();
    let term_release = terminals.clone();
    let term_release_state = driver_state.clone();
    let loop_terminals = terminals.clone();

    // Clones moved into the command loop (`main_fn`).
    let loop_sinks = sinks.clone();
    let loop_host_plan_server = host_plan_server;
    let loop_agent_id = agent_id.clone();
    let loop_state = driver_state.clone();
    let loop_spawned = spawned.clone();

    // Not `Client.v1()`, which answers an agent on another protocol version
    // itself: `run_command_loop` tells the user which version it asks for.
    let connection_result = agent_client_protocol::Builder::new(Client)
        .name(format!("termul-acp-{agent_id}"))
        // Before the typed handler, for every agent: subagent session traffic
        // is claimed and re-addressed to its chat, and tool calls get their
        // subagent records; everything else passes on unchanged.
        .on_receive_notification(
            async move |raw: super::native_subagents::RawSessionUpdate, cx| {
                // A predicted next prompt has no typed variant here;
                // it is claimed here and never reaches the typed handler.
                if super::prompt_suggestions::deliver_prompt_suggestions(
                    &raw_sinks,
                    &raw_agent_id,
                    &raw.0,
                ) {
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                if super::session_ext::claim_update(&raw_state, &raw.0) {
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                if signals && super::claude_signals::deliver(&raw_state, raw_persistence.as_ref(), &raw_sinks, &raw_agent_id, &raw.0).await? {
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                raw_state.lock().note_crew_notification(&raw.0);
                let claimed = super::native_subagents::deliver_session_update(
                    &raw_state,
                    raw_persistence.as_ref(),
                    &raw_sinks,
                    &raw_agent_id,
                    &raw.0,
                )
                .await?;
                if claimed {
                    return Ok(agent_client_protocol::Handled::Yes);
                }
                Ok(agent_client_protocol::Handled::No {
                    message: (raw, cx),
                    retry: false,
                })
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: agent_client_protocol::v1::schema::SessionNotification,
                        _cx| {
                let session_id = notification.session_id.0.to_string();
                let result = handle_session_notification(
                    &notif_state,
                    notif_persistence.as_ref(),
                    &notif_sinks,
                    &notif_agent_id,
                    notification,
                )
                .await;
                // Work the agent does on its own (Claude Code waking up after
                // a background shell) may call host tools such as Computer
                // Use; route them like a prompt turn's until it goes quiet.
                if notif_state.lock().unprompted().is_working(&session_id) {
                    notif_plan_server.begin_unprompted_work(&notif_agent_id.0, &session_id);
                }
                result
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: agent_client_protocol::v1::schema::CompleteElicitationNotification,
                        _cx| {
                super::sign_in::complete_sign_in(
                    &complete_state,
                    &complete_sinks,
                    &complete_agent_id,
                    &notification,
                );
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |update: super::quota::QuotaStatusUpdate, _cx| {
                super::quota::deliver_quota(&codex_agent, &quota_sinks, &quota_agent_id, &update);
                super::claude_status::deliver_quota(&quota_agent_id, &update.0);
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |update: super::auth_status::AuthStatusUpdate, _cx| {
                auth_watch.deliver(&update);
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: agent_client_protocol::v1::schema::RequestPermissionRequest,
                        responder,
                        _cx| {
                let agent_client_protocol::v1::schema::RequestPermissionRequest {
                    session_id,
                    mut tool_call,
                    options,
                    meta,
                    ..
                } = request;
                super::update_gate::strip_tool_fields(&mut tool_call.fields);
                let session_string = perm_state.lock().chat_session_for(session_id.0.as_ref());
                let crew = crate::crew::installed();
                // A member's `subagent_start` children resolve through their
                // parent and root chat, so the always-asks guard holds for them.
                let chats = perm_state.lock().crew_chat_candidates(session_id.0.as_ref());
                let member_id = crew.as_ref().and_then(|store| store.member_for_chats(&chats)).map(|id| id.to_string());
                // Looked at after the member: one let go in between counts.
                let member_left = member_id.is_none() && crew.as_ref().is_some_and(|store| store.member_left(&chats));
                let place_asks = crew.as_ref().is_some_and(|store| chats.iter().any(|chat| store.asks_for_its_place(chat)));
                let is_own_idea = crew.as_ref().is_some_and(|store| chats.iter().any(|chat| store.is_for_own_ideas(chat)));
                let for_a_teammate = crew.as_ref().is_some_and(|store| chats.iter().any(|chat| store.asks_without_a_turn(chat)));
                // The turn that began the work: a sub-agent's own, or that of
                // what the chat does or did last, for the host goes on with a
                // turn under other ids and work outlives its turn.
                let (child_work, beside, active) = {
                    let state = perm_state.lock();
                    let session = session_id.0.as_ref();
                    (state.subagent_work(session), state.works_beside(session), state.active_turn_id(&session_string))
                };
                // It asks when any work asks that it may be doing.
                let child_asks = child_work.iter().chain(&beside).any(|turn| crate::crew::rooms::must_ask(turn));
                let turn_id = child_work.or_else(|| crate::crew::rooms::work_turn(&session_string, active));
                // Without a look at what the user wrote on their phone, and with it.
                let asks_anyway = member_id.is_some()
                    && (place_asks || turn_id.is_none() && for_a_teammate
                        || turn_id.iter().chain(&beside).any(|turn| crate::crew::rooms::asks_first(turn)));
                let unseen = turn_id.iter().chain(&beside).find_map(|turn| crate::crew::rooms::unseen_in(turn))
                    .or_else(|| crate::crew::rooms::unseen_without_a_turn(&session_string))
                    .filter(|_| member_id.is_some());
                let asks_first = asks_anyway || unseen.is_some();
                let (kind, tool_name, title, mut guard_context) = {
                    let mut state = perm_state.lock();
                    state.note_crew_question(session_id.0.as_ref(), meta.as_ref(), &tool_call);
                    state.crew_tool_details(session_id.0.as_ref(), &tool_call)
                };
                guard_context.began_alone = member_id.is_some()
                    && (is_own_idea || beside.iter().any(|turn| crate::crew::rooms::may_be_alone(turn, for_a_teammate))
                        || turn_id.as_deref().map_or_else(crate::crew::rooms::cannot_tell_work, crate::crew::rooms::began_alone));
                guard_context.on_phone = turn_id.iter().chain(&beside).any(|turn| crate::crew::rooms::began_on_phone(turn));
                guard_context.unseen = unseen.map(|talk| crate::crew::approvals::BecauseUnseen { talk, asks_anyway });
                guard_context.own_tool = crate::crew::host_tools::never_asks(tool_call.meta.as_ref());
                let kind = kind.and_then(|k| serde_json::to_value(k).ok()).and_then(|v| v.as_str().map(str::to_string));
                let raw_title = title.unwrap_or_default();
                // The ledger and default rule labels keep only a redacted title;
                // the guard still reads the original.
                guard_context.payment_title = crate::crew::approvals::mentions_payment(&raw_title);
                let title = crate::crew::approvals::redact_title(&raw_title, tool_name.as_deref(), kind.as_deref());
                let mut crew_request = crate::crew::requests::ApprovalRequest {
                    request_id: format!("perm-{}", uuid::Uuid::new_v4()),
                    agent_id: perm_agent_id.0.clone(),
                    session_id: session_string.clone(),
                    turn_id,
                    member_id,
                    created_at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
                    tool_call_id: tool_call.tool_call_id.0.to_string(),
                    kind,
                    title,
                    mcp_server: tool_name.as_deref().and_then(crate::crew::approvals::mcp_server),
                    tool_name,
                    options: options.iter().filter_map(|o| serde_json::to_value(o).ok()).collect(),
                    preview: guard_context.preview.clone(),
                    draft: None,
                    always_asks: None,
                    rule_id: None,
                    beyond_offer: false,
                    found: Default::default(),
                    unseen: None,
                    state: crate::crew::requests::RequestState::Pending,
                    answer: None,
                    resolved_at: None,
                };
                // Before anybody is told of it. The host's own tools send
                // nothing to anybody.
                if let Some(store) = crew.as_ref().filter(|_| crew_request.member_id.is_some() && !guard_context.own_tool) {
                    let asked = perm_state.lock().crew_arguments(session_id.0.as_ref(), &tool_call);
                    crew_request.found = if asked.are_gone {
                        log::warn!("[crew-approvals] the arguments of a call are gone, so it asks without a look into them");
                        crate::crew::check::Found::unread()
                    } else {
                        store.look_into(&crew_request, asked.arguments.as_ref())
                    };
                    guard_context.looks_wrong = crew_request.found.needs_screen();
                    // After that, so a rule lets a call with a picture through.
                    store.name_files(&mut crew_request, asked.arguments.as_ref());
                }
                // Crew policy is authoritative: a guard refusal must not fall
                // through to a profile's broader auto-approval policy.
                let approved = if crew_request.member_id.is_some() {
                    crew.as_ref().and_then(|store| match store.approve_request(&mut crew_request, &guard_context, &mcp_registry(""), asks_first) {
                        Ok(option) => option.map(|id| RequestPermissionOutcome::Selected(
                            agent_client_protocol::v1::schema::SelectedPermissionOutcome::new(id),
                        )),
                        Err(_) => {
                            log::warn!("[crew-approvals] host policy failed closed");
                            None
                        }
                    })
                } else if member_left || child_asks {
                    // Work of a member who was let go asks, whatever the
                    // sub-agent's profile says.
                    None
                } else {
                    perm_state.lock().auto_approval(session_id.0.as_ref(), &tool_call, &options)
                };
                if let Some(outcome) = approved {
                    // The host's own tools leave no ledger entry.
                    let recorded = crew_request.state == crate::crew::requests::RequestState::AutoAllowed;
                    if recorded || crew_request.member_id.is_none() {
                        log::info!(
                            "[acp] {perm_agent_id} session {}: tool call {} allowed once by {}",
                            crate::logging::redact_session_id(session_id.0.as_ref()),
                            tool_call.tool_call_id.0,
                            if recorded { "Crew host policy" } else { "its sub-agent profile" }
                        );
                    }
                    if responder.respond(RequestPermissionResponse::new(outcome)).is_err() {
                        if let Some(store) = crew.as_ref().filter(|_| recorded) {
                            if store.requests.expire(std::slice::from_ref(&crew_request.request_id)).is_err() {
                                log::warn!("[crew-approvals] failed automatic handoff expiry could not be synced");
                            }
                        }
                    }
                    return Ok(());
                }
                if perm_state.lock().is_ephemeral(&session_string) {
                    let decision =
                        perm_state
                            .lock()
                            .answer_permission(&session_string, &tool_call, &options);
                    let outcome = match decision {
                        Some(decision) => {
                            log::info!(
                                "[acp] {perm_agent_id} headless session {}: {} {:?} tool call {}",
                                crate::logging::redact_session_id(&session_string),
                                if decision.allowed { "allowed" } else { "refused" },
                                decision.kind,
                                tool_call.tool_call_id.0
                            );
                            // Before the agent hears it: whoever runs the
                            // session may forbid even asking.
                            let session_id = SessionId::new(session_string);
                            let refused_tool = (!decision.allowed).then(|| {
                                crate::acp::oneshot::RefusedTool::new(decision.kind, crew_request.title)
                            });
                            events::fan_out(
                                &perm_sinks,
                                Some(session_id.0.as_str()),
                                events::EVENT_PERMISSION_RESOLVED,
                                &events::PermissionResolvedEvent {
                                    agent_id: perm_agent_id.clone(),
                                    session_id: session_id.clone(),
                                    request_id: crew_request.request_id,
                                    answered_by: Some("host".to_string()),
                                    refused_tool,
                                },
                            );
                            decision.outcome
                        }
                        None => RequestPermissionOutcome::Cancelled,
                    };
                    let _ = responder.respond(RequestPermissionResponse::new(outcome));
                    return Ok(());
                }
                // A permission request is agent activity — the turn is waiting
                // on user input, not wedged. Nudge the idle deadline so a
                // user-input wait doesn't false-fire the idle timeout.
                {
                    // The chat's turn, and an orchestrated child's own one.
                    let mut state = perm_state.lock();
                    state.signal_idle(&session_string);
                    state.signal_idle(session_id.0.as_ref());
                }
                let (request_id, turn_id, owned) = {
                    let mut state = perm_state.lock();
                    state.bind_tool_call(
                        tool_call.tool_call_id.0.to_string(),
                        session_string.clone(),
                    );
                    let request_id = state.register_permission(
                        session_string.clone(),
                        tool_call.tool_call_id.0.to_string(),
                        responder,
                    );
                    let asker = Some(session_id.0.as_ref());
                    let owned = super::child_requests::own(&mut state, &request_id, asker, ChildRequestKind::Permission);
                    (request_id, state.active_turn_id(&session_string), owned)
                };
                crew_request.request_id = request_id.clone();
                crew_request.state = crate::crew::requests::RequestState::Pending;
                crew_request.resolved_at = None;
                if crew_request.member_id.is_some() {
                    perm_state.lock().fill_in_arguments(session_id.0.as_ref(), &mut tool_call);
                }
                crew_request.attach_draft(tool_call.fields.raw_input.as_ref());
                // History only: a ledger failure never keeps the card from the
                // user. A turn that ended between registering and recording
                // drained an id the ledger did not hold yet; expire it now.
                if let Some(store) = &crew {
                    // What a group's chat asks in late work shows there, not at
                    // the turn that ended.
                    if let Some(entry) = crate::crew::rooms::shown_in(&session_string) {
                        store.requests.show_in(&request_id, entry);
                    }
                    if crew_request.member_id.is_some() {
                        store.requests.keep_checks(&request_id, guard_context);
                    }
                    store.requests.record_delivery(crew_request, || perm_state.lock().has_pending_permission(&request_id));
                    store.look_at_files(&request_id);
                }
                let event = events::PermissionRequestEvent {
                    agent_id: perm_agent_id.clone(),
                    session_id: SessionId::new(session_string),
                    request_id,
                    tool_call,
                    options,
                    turn_id,
                };
                super::child_requests::fan_out(
                    &perm_state,
                    owned,
                    &perm_sinks,
                    event.session_id.0.as_str(),
                    events::EVENT_PERMISSION_REQUEST,
                    &event,
                );
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: CursorTaskRequest, responder, _cx| {
                let delivered = super::native_subagents::deliver_cursor_task(
                    &cursor_state,
                    cursor_persistence.as_ref(),
                    &cursor_sinks,
                    &cursor_agent_id,
                    &request.0,
                )
                .await;
                let _ = responder.respond(serde_json::json!({}));
                delivered
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: AskUserQuestionRequest, responder, _cx| {
                // Issue #411: a structured question from the agent. Register the
                // parked `Responder<serde_json::Value>` (mirroring permissions),
                // fan out `acp:question_request`, and resolve the responder when
                // the user answers via `acp_answer_question` / `answer_question`.
                let session_string = question_state.lock().chat_session_for(&request.session_id);
                if question_state.lock().is_ephemeral(&session_string) {
                    let _ = responder.respond(serde_json::json!({
                        "cancelled": true,
                    }));
                    return Ok(());
                }
                // A structured question is agent activity — the turn is waiting
                // on user input, not wedged. Nudge the idle deadline so a
                // user-input wait doesn't false-fire the idle timeout.
                {
                    let mut state = question_state.lock();
                    state.signal_idle(&session_string);
                    state.signal_idle(&request.session_id);
                }
                let (question_id, owned) = {
                    let mut state = question_state.lock();
                    let id = state.register_question(session_string.clone(), responder);
                    let owned = super::child_requests::own(&mut state, &id, Some(&request.session_id), ChildRequestKind::Question);
                    (id, owned)
                };
                let event = events::AskUserQuestionEvent {
                    agent_id: question_agent_id.clone(),
                    session_id: SessionId::new(session_string),
                    question_id,
                    question: request.question,
                    allow_free_text: None,
                    multi_select: None,
                    options: request
                        .options
                        .into_iter()
                        .map(|o| events::QuestionOption {
                            value: o.value,
                            label: o.label,
                            description: o.description,
                            cardinality: o.cardinality,
                        })
                        .collect(),
                };
                super::child_requests::fan_out(
                    &question_state,
                    owned,
                    &question_sinks,
                    event.session_id.0.as_str(),
                    events::EVENT_QUESTION_REQUEST,
                    &event,
                );
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: agent_client_protocol::v1::schema::CreateElicitationRequest,
                        responder,
                        _cx| {
                use agent_client_protocol::v1::schema::{
                    CreateElicitationResponse, ElicitationAction, ElicitationMode, ElicitationScope,
                };
                let asker = super::child_requests::asker(request.scope());
                let session_string = match request.scope() {
                    ElicitationScope::Session(session) => {
                        elicit_state.lock().chat_session_for(session.session_id.0.as_ref())
                    }
                    ElicitationScope::Request(_) => {
                        let url_mode = match &request.mode {
                            ElicitationMode::Url(url_mode) => Some(url_mode),
                            _ => None,
                        };
                        let route = {
                            let mut state = elicit_state.lock();
                            let sole_turn = state.sole_active_turn_session();
                            state.sign_in().route(url_mode.is_some(), sole_turn)
                        };
                        match (route, url_mode) {
                            (RequestElicitationRoute::SignIn, Some(url_mode)) => {
                                super::sign_in::hold_sign_in(
                                    &elicit_state,
                                    &elicit_sinks,
                                    &elicit_agent_id,
                                    url_mode,
                                    request.message.clone(),
                                    responder,
                                );
                                return Ok(());
                            }
                            (RequestElicitationRoute::Session(session_id), _) => session_id,
                            _ => {
                                log::warn!(
                                    "[acp] request-scoped elicitation is not tied to one active turn; cancelling"
                                );
                                let _ = responder.respond(CreateElicitationResponse::new(
                                    ElicitationAction::Cancel,
                                ));
                                return Ok(());
                            }
                        }
                    }
                    _ => {
                        log::warn!("[acp] elicitation scope is unsupported; cancelling");
                        let _ = responder
                            .respond(CreateElicitationResponse::new(ElicitationAction::Cancel));
                        return Ok(());
                    }
                };
                if session_string.is_empty() {
                    log::warn!("[acp] elicitation has no session id; cancelling");
                    let _ = responder
                        .respond(CreateElicitationResponse::new(ElicitationAction::Cancel));
                    return Ok(());
                }
                if elicit_state.lock().is_ephemeral(&session_string) {
                    if crate::acp::vendor::translated(request.meta.as_ref()) {
                        let _ = responder.respond_with_result(Err(
                            agent_client_protocol::Error::method_not_found(),
                        ));
                        return Ok(());
                    }
                    let _ = responder
                        .respond(CreateElicitationResponse::new(ElicitationAction::Cancel));
                    return Ok(());
                }
                elicit_state.lock().signal_idle(&session_string);
                if let (Some(questions), Some(asker)) = (super::opencode_safety::questions::bridged(&elicit_state, &request, asker.as_deref(), &session_string), asker.clone()) {
                    super::opencode_safety::questions::ask(elicit_asks.clone(), elicit_agent_id.0.clone(), asker, session_string, questions, responder);
                    return Ok(());
                }
                let allow_other = events::elicitation_allow_other(request.meta.as_ref());
                let (mode, url, fields, dropped_fields) = match &request.mode {
                    ElicitationMode::Form(form) => {
                        let Some(fields) = events::elicitation_fields(
                            &form.requested_schema,
                            allow_other,
                        ) else {
                            log::warn!(
                                "[acp] elicitation form drops a required field; cancelling"
                            );
                            let _ = responder.respond(CreateElicitationResponse::new(
                                ElicitationAction::Cancel,
                            ));
                            return Ok(());
                        };
                        let dropped = form
                            .requested_schema
                            .properties
                            .len()
                            .saturating_sub(fields.len());
                        ("form".to_string(), None, fields, dropped)
                    }
                    ElicitationMode::Url(url_mode) => {
                        if let Err(refused) = crate::acp::safe_url::check_safe_url(
                            &url_mode.url,
                            crate::acp::safe_url::Opener::Remote,
                        ) {
                            log::warn!("[acp] url elicitation cancelled: {refused}");
                            let _ = responder.respond(CreateElicitationResponse::new(
                                ElicitationAction::Cancel,
                            ));
                            return Ok(());
                        }
                        ("url".to_string(), Some(url_mode.url.clone()), Vec::new(), 0)
                    }
                    ElicitationMode::Other(_) | _ => {
                        let _ = responder
                            .respond(CreateElicitationResponse::new(ElicitationAction::Cancel));
                        return Ok(());
                    }
                };
                let message = request.message.clone();
                // The answer to an open question of an idle chat is a prompt of
                // the user, and a group's chat takes none of those.
                let may_stay_open = !crate::crew::is_place_chat(&session_string);
                let (request_id, owned, async_delivery) = {
                    let mut state = elicit_state.lock();
                    let id = state.register_elicitation(session_string.clone(), responder);
                    let owned = super::child_requests::own(&mut state, &id, asker.as_deref(), ChildRequestKind::Elicitation);
                    let open = owned.is_none() && may_stay_open && super::outliving::keep_open(&mut state, &id, &request);
                    (id, owned, open)
                };
                // Boundary log: counts/kinds only — field names/values and the
                // message text are user-visible payload, never logged.
                let kinds: Vec<&str> = fields.iter().map(|field| field.kind.as_str()).collect();
                log::info!(
                    "[acp] elicitation request {request_id}: \
                     {} field(s) ({dropped_fields} dropped), allowOther={allow_other}, \
                     kinds={kinds:?}",
                    fields.len()
                );
                let event = events::ElicitationRequestEvent {
                    agent_id: elicit_agent_id.clone(),
                    session_id: SessionId::new(session_string),
                    request_id,
                    mode,
                    message,
                    url,
                    fields,
                    allow_other,
                    async_delivery,
                };
                super::child_requests::fan_out(
                    &elicit_state,
                    owned,
                    &elicit_sinks,
                    event.session_id.0.as_str(),
                    events::EVENT_ELICITATION_REQUEST,
                    &event,
                );
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: agent_client_protocol::v1::schema::ReadTextFileRequest,
                        responder,
                        cx| {
                // Resolve the session's workspace root (the sandbox boundary)
                // and perform the (blocking) read off the dispatch loop so a
                // large file can't stall connection I/O (M1).
                let root = {
                    let state = read_state.lock();
                    if state.is_headless(request.session_id.0.as_ref()) {
                        let denied = Err(agent_client_protocol::Error::method_not_found());
                        let _ = responder.respond_with_result(denied);
                        return Ok(());
                    }
                    state.session_root(request.session_id.0.as_ref())
                };
                cx.spawn(async move {
                    let result = client::handle_read_text_file(&request, root.as_deref()).await;
                    let _ = responder.respond_with_result(result);
                    Ok(())
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: agent_client_protocol::v1::schema::WriteTextFileRequest,
                        responder,
                        cx| {
                let root = {
                    let state = write_state.lock();
                    if state.is_headless(request.session_id.0.as_ref()) {
                        let denied = Err(agent_client_protocol::Error::method_not_found());
                        let _ = responder.respond_with_result(denied);
                        return Ok(());
                    }
                    state.session_root(request.session_id.0.as_ref())
                };
                cx.spawn(async move {
                    let result = client::handle_write_text_file(&request, root.as_deref()).await;
                    let _ = responder.respond_with_result(result);
                    Ok(())
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: agent_client_protocol::v1::schema::CreateTerminalRequest,
                        responder,
                        _cx| {
                use agent_client_protocol::v1::schema::CreateTerminalResponse;
                if !allow_terminal
                    || term_create_state
                        .lock()
                        .is_headless(request.session_id.0.as_ref())
                {
                    let denied: Result<CreateTerminalResponse, agent_client_protocol::Error> =
                        Err(agent_client_protocol::Error::method_not_found());
                    let _ = responder.respond_with_result(denied);
                    return Ok(());
                }
                // Default the cwd to the session's workspace root when the agent
                // doesn't specify one.
                let session_root = term_create_state
                    .lock()
                    .session_root(request.session_id.0.as_ref());
                let cwd = request.cwd.clone().or(session_root);
                let env: Vec<(String, String)> = request
                    .env
                    .iter()
                    .map(|e| (e.name.clone(), e.value.clone()))
                    .collect();
                let result = term_create
                    .lock()
                    .create(
                        &request.command,
                        &request.args,
                        &env,
                        cwd.as_deref(),
                        request.output_byte_limit,
                    )
                    .map(CreateTerminalResponse::new)
                    .map_err(|e| agent_client_protocol::Error::internal_error().data(e));
                let _ = responder.respond_with_result(result);
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: agent_client_protocol::v1::schema::TerminalOutputRequest,
                        responder,
                        _cx| {
                use agent_client_protocol::v1::schema::TerminalOutputResponse;
                if term_output_state
                    .lock()
                    .is_headless(request.session_id.0.as_ref())
                {
                    let denied: Result<TerminalOutputResponse, agent_client_protocol::Error> =
                        Err(agent_client_protocol::Error::method_not_found());
                    let _ = responder.respond_with_result(denied);
                    return Ok(());
                }
                let result = term_output
                    .lock()
                    .output(&request.terminal_id)
                    .map(|(output, truncated, exit)| {
                        TerminalOutputResponse::new(output, truncated).exit_status(exit)
                    })
                    .map_err(|e| agent_client_protocol::Error::internal_error().data(e));
                let _ = responder.respond_with_result(result);
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: agent_client_protocol::v1::schema::WaitForTerminalExitRequest,
                        responder,
                        cx| {
                use agent_client_protocol::v1::schema::WaitForTerminalExitResponse;
                if term_wait_state
                    .lock()
                    .is_headless(request.session_id.0.as_ref())
                {
                    let denied: Result<WaitForTerminalExitResponse, agent_client_protocol::Error> =
                        Err(agent_client_protocol::Error::method_not_found());
                    let _ = responder.respond_with_result(denied);
                    return Ok(());
                }
                let registry = term_wait.clone();
                // Await off the dispatch path so other terminal ops stay
                // responsive. The child handle is taken out from under the lock
                // first, so the registry mutex is NOT held across the await.
                cx.spawn(async move {
                    let taken = registry.lock().take_child_for_wait(&request.terminal_id);
                    let result = match taken {
                        Err(e) => Err(agent_client_protocol::Error::internal_error().data(e)),
                        Ok(None) => {
                            // Already exited: return the cached status.
                            match registry.lock().cached_exit(&request.terminal_id) {
                                Some(status) => Ok(WaitForTerminalExitResponse::new(status)),
                                None => Err(agent_client_protocol::Error::internal_error()
                                    .data("terminal has no exit status")),
                            }
                        }
                        Ok(Some(mut child)) => match child.wait().await {
                            Ok(status) => {
                                let exit = crate::acp::terminal::to_exit_status(status);
                                registry
                                    .lock()
                                    .record_exit(&request.terminal_id, exit.clone());
                                Ok(WaitForTerminalExitResponse::new(exit))
                            }
                            Err(e) => Err(agent_client_protocol::Error::internal_error()
                                .data(format!("failed to wait for terminal: {e}"))),
                        },
                    };
                    let _ = responder.respond_with_result(result);
                    Ok(())
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: agent_client_protocol::v1::schema::KillTerminalRequest,
                        responder,
                        _cx| {
                use agent_client_protocol::v1::schema::KillTerminalResponse;
                if term_kill_state
                    .lock()
                    .is_headless(request.session_id.0.as_ref())
                {
                    let denied: Result<KillTerminalResponse, agent_client_protocol::Error> =
                        Err(agent_client_protocol::Error::method_not_found());
                    let _ = responder.respond_with_result(denied);
                    return Ok(());
                }
                let result = term_kill
                    .lock()
                    .kill(&request.terminal_id)
                    .map(|()| KillTerminalResponse::new())
                    .map_err(|e| agent_client_protocol::Error::internal_error().data(e));
                let _ = responder.respond_with_result(result);
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: agent_client_protocol::v1::schema::ReleaseTerminalRequest,
                        responder,
                        _cx| {
                use agent_client_protocol::v1::schema::ReleaseTerminalResponse;
                if term_release_state
                    .lock()
                    .is_headless(request.session_id.0.as_ref())
                {
                    let denied: Result<ReleaseTerminalResponse, agent_client_protocol::Error> =
                        Err(agent_client_protocol::Error::method_not_found());
                    let _ = responder.respond_with_result(denied);
                    return Ok(());
                }
                let result = term_release
                    .lock()
                    .release(&request.terminal_id)
                    .map(|()| ReleaseTerminalResponse::new())
                    .map_err(|e| agent_client_protocol::Error::internal_error().data(e));
                let _ = responder.respond_with_result(result);
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(agent, async move |cx: ConnectionTo<Agent>| {
            let loop_result = run_command_loop(
                cx,
                command_rx,
                init_tx,
                loop_sinks,
                loop_host_plan_server,
                loop_agent_id,
                loop_state,
                loop_spawned,
                allow_terminal,
                persistence,
                profile,
                loop_terminals.clone(),
            )
            .await;
            // Driver thread is winding down — kill any live terminal children so
            // they don't outlive the agent.
            loop_terminals.lock().release_all();
            loop_result
        })
        .await;

    // Teardown: stop the sink watcher (drop joins its thread) and remove the
    // shim dir so no stale scripts/URLs outlive the agent. POSIX only —
    // elsewhere `shim_dir` is `None`, no watcher ran, and there is nothing to
    // remove.
    #[cfg(unix)]
    {
        drop(_shim_watcher);
        crate::acp::browser_shim::remove_shim(&agent_id);
    }

    connection_result.map_err(events::AcpErrorDetail::from)
}
