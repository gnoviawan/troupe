//! Host-initiated parent wake for settled sub-agents: when an orchestrated
//! sub-agent settles, Troupe sends its root chat a prompt carrying the result,
//! starting a new turn if the chat is idle or queuing it until the active turn
//! finishes.
//!
//! Uses only the universal ACP primitive — a new prompt turn via
//! [`crate::web::prompt_turn::accept_prompt_turn`] after the active turn ends
//! (no mid-turn steering). Every root chat has one typed mailbox under
//! [`WakeRegistry`] that keeps pending notices, in-flight delivery state,
//! dedupe/acknowledgement sets, and the consecutive autonomous-wake streak.

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock, Weak};

use agent_client_protocol::schema::v1::{ContentBlock, Meta, TextContent};

use crate::acp::config::SessionId;
use crate::acp::events;
use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::ledger::OwedWake;
use crate::acp::orchestrator::run::{
    CallerRef, ChildRun, MessageParentError, RunId, RunState, StopOrigin,
};
use crate::acp::subagents::SubagentWorkspace;
use crate::acp::work_turn::WorkTurn;
use crate::crew::rooms::{installed_work_for, is_for_a_group};
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnError, PromptTurnRequest,
    TurnOrigin,
};
use crate::web::sink::{AcpEvent, EventSink};

mod mailbox;
#[cfg(test)]
use mailbox::MAX_RETRIES;
pub(crate) use mailbox::{ForWhom, WakeRegistry};

/// Prefix of every host-initiated sub-agent wake turn id.
pub(crate) const WAKE_TURN_PREFIX: &str = "subagent-wake-";

/// Maximum consecutive autonomous wake turns with no user prompt in between.
pub(crate) const MAX_WAKE_STREAK: u32 = 30;

/// Maximum UTF-8 bytes of one run's result text inlined in a wake prompt.
pub(crate) const MAX_INLINE_RESULT_BYTES: usize = 16_000;

/// `_meta` key on the recorded wake prompt carrying the structured timeline event.
pub(crate) const SUBAGENT_UPDATE_META_KEY: &str = "troupe.dev/subagentUpdate";

/// Maximum UTF-8 bytes of one settled run's result excerpt in the structured event.
const MAX_UPDATE_RESULT_BYTES: usize = 600;
/// Maximum UTF-8 bytes of one message in the structured event.
const MAX_UPDATE_MESSAGE_BYTES: usize = 2_000;

/// Opening instruction line of every wake prompt.
pub(crate) const WAKE_PROMPT_HEADER: &str = "[Troupe] Sub-agent update. You started these \
sub-agents; act on their results, then end your turn when nothing is left.";

/// The run a notice reports, rendered the same way for every notice kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WakeRun {
    pub(crate) run_id: RunId,
    pub(crate) title: String,
    pub(crate) agent_name: String,
    pub(crate) agent_id: String,
    pub(crate) config_id: Option<String>,
    /// The chat turn the run worked for. Here also once the ledger dropped
    /// the run.
    pub(crate) work: WorkTurn,
}

/// One sub-agent update waiting to be reported to its root chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WakeNotice {
    /// A terminal run result. At most one is queued per run, and reading it
    /// through `subagent_wait`/`subagent_status` acknowledges it.
    Settled {
        run: WakeRun,
        state: RunState,
        result: Option<String>,
        error: Option<String>,
        workspace: Option<SubagentWorkspace>,
        /// Plain-text task-graph transition line; never part of the structured meta.
        graph_line: Option<String>,
        /// The debt the run ledger holds until the chat took this notice
        /// (see `durable.rs`).
        owed: Option<OwedWake>,
    },
    /// A message the run sent its orchestrator with `message_parent`.
    Message { run: WakeRun, message: String },
    /// An `ask_user` question the run has open.
    Question {
        run: WakeRun,
        question_id: String,
        question: String,
        options: Vec<String>,
    },
}

impl WakeNotice {
    fn run_id(&self) -> &RunId {
        match self {
            Self::Settled { run, .. } | Self::Message { run, .. } | Self::Question { run, .. } => {
                &run.run_id
            }
        }
    }

    pub(super) fn work(&self) -> &WorkTurn {
        match self {
            Self::Settled { run, .. } | Self::Message { run, .. } | Self::Question { run, .. } => {
                &run.work
            }
        }
    }

    fn is_settled(&self) -> bool {
        matches!(self, Self::Settled { .. })
    }

    fn owed(&self) -> Option<&OwedWake> {
        match self {
            Self::Settled { owed, .. } => owed.as_ref(),
            Self::Message { .. } | Self::Question { .. } => None,
        }
    }

    /// The turn an earlier host already sent this notice in.
    fn sent_turn(&self) -> Option<&str> {
        self.owed()?.turn_id.as_deref()
    }

    fn question_id(&self) -> Option<&str> {
        match self {
            Self::Question { question_id, .. } => Some(question_id),
            Self::Settled { .. } | Self::Message { .. } => None,
        }
    }
}

/// The turn one of the reported runs worked for whose rule the wake keeps, for
/// the chat may have done other work since, or none this host knows of. All of
/// them are for the same group or for none, except in a wake that an earlier
/// host put together: there one that has it ask first counts, or else one of a
/// group. The member's own turn counts only when it is known of every run:
/// one that is not known may be a group's, and then the answer is `None`.
fn asks_as(notices: &[WakeNotice]) -> Option<String> {
    let works = || notices.iter().map(WakeNotice::work);
    let of_a_group = |work: &WorkTurn| work.get().filter(|turn| is_for_a_group(turn));
    let own = || {
        let turns: Option<Vec<String>> = works().map(WorkTurn::get).collect();
        turns?.into_iter().next()
    };
    works()
        .find_map(WorkTurn::asking)
        .or_else(|| works().find_map(of_a_group))
        .or_else(own)
}

/// Host event sink that connects `AcpManager`'s root-chat lifecycle events
/// (`acp:prompt_complete`, accepted prompts) to the
/// orchestrator's wake mailbox. Constructed before `AcpManager` and attached
/// once [`OrchestratorEngine`] is built.
#[derive(Default)]
pub struct WakeSink {
    engine: OnceLock<Weak<OrchestratorEngine>>,
}

impl WakeSink {
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub(crate) fn attach(&self, engine: &Arc<OrchestratorEngine>) {
        let _ = self.engine.set(Arc::downgrade(engine));
    }
}

impl EventSink for WakeSink {
    fn emit(&self, event: &AcpEvent) {
        let Some(sid) = event.sid.as_deref() else {
            return;
        };
        let Some(engine) = self.engine.get().and_then(Weak::upgrade) else {
            return;
        };
        if event.type_ == events::EVENT_PROMPT_COMPLETE {
            let turn_id = event
                .payload
                .get("turnId")
                .and_then(serde_json::Value::as_str)
                .filter(|id| !id.is_empty());
            engine.on_root_prompt_complete(sid, turn_id);
        }
    }

    fn note_prompt_accepted(&self, session_id: &str, turn_id: Option<&str>, _origin: TurnOrigin) {
        if let Some(engine) = self.engine.get().and_then(Weak::upgrade) {
            engine.on_root_prompt_accepted(session_id, turn_id);
        }
    }

    fn note_turn_claim_released(&self, session_id: &str) {
        if let Some(engine) = self.engine.get().and_then(Weak::upgrade) {
            engine.on_prompt_resolved(session_id);
        }
    }
}

/// A settled run, or one stopped because its chat closed, must not recreate
/// the closed chat's mailbox. Nobody hears of a stopped job either.
fn accepts_notices(entry: &ChildRun) -> bool {
    entry.is_live() && !entry.stop_origin.is_some_and(StopOrigin::tells_nobody)
}

/// The run ends among `notices` the ledger owes a wake for.
fn owed_ends(notices: &[WakeNotice]) -> Vec<(String, u64)> {
    notices
        .iter()
        .filter_map(|notice| Some((notice.run_id().0.clone(), notice.owed()?.ended_at)))
        .collect()
}

impl OrchestratorEngine {
    /// Enqueue a `message_parent` notice of the calling depth-1 sub-agent and
    /// trigger delivery to its root chat.
    pub(crate) fn message_parent(
        self: &Arc<Self>,
        caller: CallerRef,
        message: String,
    ) -> Result<(), MessageParentError> {
        let (root, run) = {
            let ledger = self.ledger.lock();
            let Some(entry) = ledger
                .run_with_session(&caller)
                .filter(|entry| accepts_notices(entry))
            else {
                return Err(MessageParentError::NotASubagent);
            };
            if entry.depth != 1 {
                return Err(MessageParentError::Nested);
            }
            (
                entry.root.clone(),
                WakeRun {
                    run_id: entry.run.clone(),
                    title: entry.title.clone(),
                    agent_name: entry.identity.name.clone(),
                    agent_id: entry.identity.agent_id.clone(),
                    config_id: entry.identity.config_id.clone(),
                    work: entry.work.clone(),
                },
            )
        };
        log::info!(
            "[orchestrator] run {} messaged chat {}",
            crate::logging::redact_session_id(run.run_id.as_str()),
            crate::logging::redact_session_id(&root)
        );
        self.enqueue_and_deliver(root, WakeNotice::Message { run, message });
        Ok(())
    }

    /// Enqueue an orchestrated depth-1 sub-agent's open question for its root
    /// chat. Returns the root chat when queued; `None` for a plain chat
    /// session or a nested run.
    pub(crate) fn enqueue_question_wake(
        self: &Arc<Self>,
        caller: CallerRef,
        question_id: String,
        question: String,
        options: Vec<String>,
    ) -> Option<String> {
        let (root, run) = {
            let ledger = self.ledger.lock();
            let entry = ledger
                .run_with_session(&caller)
                .filter(|entry| accepts_notices(entry))?;
            if entry.depth != 1 {
                return None;
            }
            (
                entry.root.clone(),
                WakeRun {
                    run_id: entry.run.clone(),
                    title: entry.title.clone(),
                    agent_name: entry.identity.name.clone(),
                    agent_id: entry.identity.agent_id.clone(),
                    config_id: entry.identity.config_id.clone(),
                    work: entry.work.clone(),
                },
            )
        };
        log::info!(
            "[orchestrator] run {} raised a question in chat {}",
            crate::logging::redact_session_id(run.run_id.as_str()),
            crate::logging::redact_session_id(&root)
        );
        let notice = WakeNotice::Question {
            run,
            question_id,
            question,
            options,
        };
        let queued = self.enqueue_and_deliver(root.clone(), notice);
        queued.then_some(root)
    }

    /// Drop a question notice because the question resolved before its wake.
    pub(crate) fn drop_question_notice(&self, root: &str, question_id: &str) {
        self.wake.drop_question(root, question_id);
    }

    /// Record a run's notice and trigger a wake delivery attempt. Returns
    /// `true` when the notice was queued (a duplicated or resolved one is
    /// not, and nothing is owed for it any more).
    pub(super) fn enqueue_and_deliver(self: &Arc<Self>, root: String, notice: WakeNotice) -> bool {
        let owed = owed_ends(std::slice::from_ref(&notice));
        let queued = self.wake.enqueue(&root, notice);
        if queued {
            self.spawn_try_deliver(root);
        } else {
            self.clear_owed_wakes(&owed);
        }
        queued
    }

    /// Queue notices together and leave their delivery to the retry timer.
    pub(super) fn enqueue_for_retry(self: &Arc<Self>, root: String, notices: Vec<WakeNotice>) {
        if self.wake.enqueue_all(&root, notices) {
            self.schedule_retry(root);
        }
    }

    /// The chat took a wake turn with `notices`: the owed ones are settled.
    fn note_told(&self, notices: &[WakeNotice]) {
        self.clear_owed_wakes(&owed_ends(notices));
    }

    /// Flush queued wakes after a root chat turn ends.
    pub(crate) fn on_root_prompt_complete(self: &Arc<Self>, root: &str, turn_id: Option<&str>) {
        if self.wake.on_prompt_complete(root, turn_id) {
            self.spawn_try_deliver(root.to_string());
        }
    }

    /// Reset the consecutive-wake streak when a non-wake prompt is accepted on
    /// `root`.
    pub(crate) fn on_root_prompt_accepted(&self, root: &str, turn_id: Option<&str>) {
        self.wake.on_prompt_accepted(root, turn_id);
    }

    /// Flush queued wakes when a turnless claim
    /// on `root` clears.
    pub(crate) fn on_prompt_resolved(self: &Arc<Self>, root: &str) {
        if self.wake.on_flush_trigger(root) {
            self.spawn_try_deliver(root.to_string());
        }
    }

    /// Re-attempt delivery later: the root chat could not take the wake for a
    /// reason no flush trigger reports (no live owner yet, a refused prompt).
    fn schedule_retry(self: &Arc<Self>, root: String) {
        let Some(retry) = self.wake.arm_retry(&root) else {
            return;
        };
        let engine = Arc::clone(self);
        self.handle.spawn(async move {
            tokio::time::sleep(retry.delay).await;
            if engine.wake.disarm_retry(&root, retry.id) {
                engine.spawn_try_deliver(root);
            }
        });
    }

    fn spawn_try_deliver(self: &Arc<Self>, root: String) {
        if self.relay.is_none() {
            return;
        }
        let engine = Arc::clone(self);
        self.handle.spawn(async move {
            engine.try_deliver(root).await;
        });
    }

    /// Whether `root` is about to get a wake, so its agent is needed.
    pub(crate) fn wakes_soon(&self, root: &str) -> bool {
        self.wake.wakes_soon(root)
    }

    /// Whether a sub-agent of `root` works, or what it did is about to be told.
    pub(crate) fn has_work_for(&self, root: &str) -> bool {
        self.wakes_soon(root) || !self.ledger.lock().live_runs_of_root(root).is_empty()
    }

    /// `root` is a crew member's chat that takes no new turn, so nobody would
    /// ever read what its sub-agents did.
    fn drop_wakes_of_ended(&self, root: &str) {
        self.wake.dispose_root(root);
        self.forget_owed_wakes_of(root);
        log::info!(
            "[orchestrator] chat {} has ended; its sub-agent updates are dropped",
            crate::logging::redact_session_id(root)
        );
    }

    async fn try_deliver(self: Arc<Self>, root: String) {
        let Some(relay) = self.relay.clone() else {
            return;
        };
        loop {
            if crate::crew::is_over(&root) {
                self.drop_wakes_of_ended(&root);
                return;
            }
            if !self.wake.begin_delivery(&root) {
                return;
            }
            let session_id = SessionId(root.clone());
            // A stopped root chat is reopened from its saved session, as any
            // host send does; a deleted chat or a writer that cannot persist
            // stays refused. A running turn ends with `acp:prompt_complete`,
            // which flushes; a chat that could not reopen has no such
            // trigger, so it retries.
            let owner = crate::acp::chat_turn::owner_for_send(&self.manager, &session_id).await;
            let (ready_agent, retry) = match owner {
                Ok(agent_id) => {
                    let active = self
                        .manager
                        .is_turn_active(&agent_id, session_id.clone())
                        .await
                        .unwrap_or(true);
                    ((!active).then_some(agent_id), false)
                }
                Err(reason) => {
                    log::info!(
                        "[orchestrator] chat {} cannot take its wake yet: {reason}",
                        crate::logging::redact_session_id(&root)
                    );
                    (None, true)
                }
            };
            let Some(agent_id) = ready_agent else {
                if self.wake.abort_starting(&root) {
                    continue;
                }
                if retry {
                    self.schedule_retry(root);
                }
                return;
            };
            // Looked up before the mailboxes are locked: it reads the store.
            let turns = self.wake.pending_turns(&root).into_iter();
            let for_whom: ForWhom = turns
                .map(|turn| {
                    let whom = installed_work_for(&turn);
                    (turn, whom)
                })
                .collect();
            let Some(taken) = self.wake.take_for_delivery(&root, &for_whom) else {
                return;
            };
            let turn_id = taken.turn_id.clone();
            // On disk before the prompt goes out: the next boot sends the
            // same notices under the same id.
            if let Err(error) = self.note_wake_turn(&owed_ends(&taken.notices), &turn_id) {
                log::warn!(
                    "[orchestrator] the wake of chat {} waits until its turn is saved: {error}",
                    crate::logging::redact_session_id(&root)
                );
                self.wake.restore_failed_delivery(
                    &root,
                    &turn_id,
                    taken.notices,
                    taken.streak_epoch,
                );
                self.schedule_retry(root);
                return;
            }
            // A wake that is for itself goes on with nothing the host knows, so
            // it asks, whatever the chat did since.
            let works_for = asks_as(&taken.notices).unwrap_or_else(|| turn_id.clone());
            crate::crew::rooms::wakes_for(&root, &turn_id, works_for);
            let prompt = format_wake_prompt(&taken.notices);
            let content = vec![ContentBlock::Text(TextContent::new(prompt.clone()))];
            let record_content = vec![ContentBlock::Text(
                TextContent::new(prompt).meta(wake_update_meta(&taken.notices)),
            )];
            let request = PromptTurnRequest {
                agent_id,
                session_id,
                content,
                record_content,
                turn_id: Some(turn_id.clone()),
                origin: TurnOrigin::Host,
            };
            let chat = crate::logging::redact_session_id(&root);
            match accept_prompt_turn(&self.manager, &relay, request).await {
                Ok(PromptAdmission::Running(running)) => {
                    log::info!(
                        "[orchestrator] woke chat {chat} with {} sub-agent update(s) \
                         (streak {}/{MAX_WAKE_STREAK})",
                        taken.notices.len(),
                        taken.streak
                    );
                    self.note_told(&taken.notices);
                    let engine = Arc::clone(&self);
                    let acp = Arc::clone(&self.manager);
                    let root_done = root.clone();
                    let turn_done = turn_id.clone();
                    self.handle.spawn(async move {
                        match complete_prompt_turn(&acp, running).await {
                            Ok(reason) => log::info!(
                                "[orchestrator] wake turn of chat {chat} ended ({reason:?})"
                            ),
                            Err(_) => {
                                log::warn!("[orchestrator] wake turn of chat {chat} failed")
                            }
                        }
                        if engine.wake.clear_if_in_flight(&root_done, &turn_done) {
                            engine.spawn_try_deliver(root_done);
                        }
                    });
                    return;
                }
                Ok(PromptAdmission::Receipt(_)) => {
                    self.note_told(&taken.notices);
                    if self.wake.clear_if_in_flight(&root, &turn_id) {
                        continue;
                    }
                    return;
                }
                Err(error) => {
                    let is_busy = matches!(error, PromptTurnError::Busy { .. })
                        || matches!(
                            &error,
                            PromptTurnError::Failed(msg) if msg.starts_with("ACP_TURN_IN_PROGRESS")
                        );
                    log::warn!(
                        "[orchestrator] wake prompt for chat {chat} was not accepted ({})",
                        error.kind()
                    );
                    if matches!(error, PromptTurnError::Ended(_)) {
                        self.drop_wakes_of_ended(&root);
                        return;
                    }
                    // The chat says why; the updates go with its next turn. A
                    // retry would only say it again. Others may be for work
                    // that need not ask.
                    if matches!(error, PromptTurnError::CannotAsk(_)) {
                        let epoch = taken.streak_epoch;
                        let left = self.wake.set_aside(&root, &turn_id, taken.notices, epoch);
                        if left {
                            continue;
                        }
                        return;
                    }
                    let recheck = self.wake.restore_failed_delivery(
                        &root,
                        &turn_id,
                        taken.notices,
                        taken.streak_epoch,
                    );
                    if is_busy && recheck {
                        continue;
                    }
                    // Someone stopped it: all updates go with the next turn,
                    // not on the timer of an earlier refusal. Only the user's
                    // Stop reaches a wake (`cancel_prompt`), and it is for the
                    // whole chat, so other updates do not go on either. A
                    // busy chat may run no turn that ends and flushes: it is
                    // also busy while a close waits for the agent.
                    if matches!(error, PromptTurnError::Stopped) {
                        self.wake.cancel_retry(&root);
                    } else {
                        self.schedule_retry(root);
                    }
                    return;
                }
            }
        }
    }
}

fn state_label(state: RunState) -> &'static str {
    match state {
        RunState::Running => "running",
        RunState::RequiresAction => "requires_action",
        RunState::Completed => "completed",
        RunState::Cancelled => "cancelled",
        RunState::Failed => "failed",
        RunState::Interrupted => "interrupted",
    }
}

/// UTF-8 safe prefix cut at `max_bytes`. Returns `(slice, was_cut)`.
pub(crate) fn truncate_utf8_bytes(text: &str, max_bytes: usize) -> (&str, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut cut = max_bytes;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    (&text[..cut], true)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateRun<'a> {
    run_id: &'a str,
    title: &'a str,
    agent_name: &'a str,
    agent_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    config_id: Option<&'a str>,
}

#[derive(serde::Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum UpdateItem<'a> {
    Settled {
        #[serde(flatten)]
        run: UpdateRun<'a>,
        state: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        excerpt: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        diff_stat: Option<&'a str>,
    },
    Message {
        #[serde(flatten)]
        run: UpdateRun<'a>,
        text: &'a str,
    },
    Question {
        #[serde(flatten)]
        run: UpdateRun<'a>,
        question_id: &'a str,
        question: &'a str,
        options: &'a [String],
    },
}

fn update_run(run: &WakeRun) -> UpdateRun<'_> {
    UpdateRun {
        run_id: run.run_id.as_str(),
        title: &run.title,
        agent_name: &run.agent_name,
        agent_id: &run.agent_id,
        config_id: run.config_id.as_deref(),
    }
}

fn non_empty(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|value| !value.is_empty())
}

/// Structured renderer payload recorded beside, never instead of, the wake
/// prompt text the agent receives. The durable record carries it under ACP
/// `_meta`; live echoes and history payloads clone the raw JSON through.
fn wake_update_meta(notices: &[WakeNotice]) -> Meta {
    let items: Vec<UpdateItem<'_>> = notices
        .iter()
        .map(|notice| match notice {
            WakeNotice::Settled {
                run,
                state,
                result,
                error,
                workspace,
                ..
            } => UpdateItem::Settled {
                run: update_run(run),
                state: state_label(*state),
                excerpt: non_empty(result.as_ref())
                    .map(|result| truncate_utf8_bytes(result, MAX_UPDATE_RESULT_BYTES).0),
                error: non_empty(error.as_ref()),
                branch: workspace
                    .as_ref()
                    .and_then(|w| non_empty(w.branch.as_ref())),
                diff_stat: workspace
                    .as_ref()
                    .and_then(|w| non_empty(w.diff_stat.as_ref())),
            },
            WakeNotice::Message { run, message } => UpdateItem::Message {
                run: update_run(run),
                text: truncate_utf8_bytes(message, MAX_UPDATE_MESSAGE_BYTES).0,
            },
            WakeNotice::Question {
                run,
                question_id,
                question,
                options,
            } => UpdateItem::Question {
                run: update_run(run),
                question_id,
                question,
                options,
            },
        })
        .collect();
    Meta::from_iter([(
        SUBAGENT_UPDATE_META_KEY.to_string(),
        serde_json::json!({ "version": 1, "items": items }),
    )])
}

/// Format one or more sub-agent notices into a single plain-text wake prompt.
pub(crate) fn format_wake_prompt(notices: &[WakeNotice]) -> String {
    let mut out = String::from(WAKE_PROMPT_HEADER);
    for notice in notices {
        match notice {
            WakeNotice::Settled {
                run,
                state,
                result,
                error,
                workspace,
                graph_line,
                owed: _,
            } => {
                let _ = write!(
                    out,
                    "\n\n{} (subagentId: {}, agent: {}, state: {})",
                    run.title,
                    run.run_id.as_str(),
                    run.agent_name,
                    state_label(*state),
                );
                if let Some(graph_line) = graph_line {
                    let _ = write!(out, "\n{graph_line}");
                }
                if let Some(ws) = workspace {
                    if let Some(path) = &ws.path {
                        let _ = write!(out, "\nWorkspace path: {path}");
                    }
                    if let Some(branch) = &ws.branch {
                        let _ = write!(out, "\nWorkspace branch: {branch}");
                    }
                    if let Some(diff_stat) = &ws.diff_stat {
                        let _ = write!(out, "\nWorkspace diff: {diff_stat}");
                    }
                }
                if let Some(error) = error.as_deref().filter(|err| !err.is_empty()) {
                    let _ = write!(out, "\nError: {error}");
                }
                if let Some(result) = result.as_deref().filter(|text| !text.is_empty()) {
                    let (inlined, truncated) = truncate_utf8_bytes(result, MAX_INLINE_RESULT_BYTES);
                    let _ = write!(out, "\nResult:\n{inlined}");
                    if truncated {
                        let _ = write!(
                            out,
                            "\n[Result truncated at {MAX_INLINE_RESULT_BYTES} bytes; call \
                             subagent_wait with subagentId \"{}\" for the full result.]",
                            run.run_id.as_str()
                        );
                    }
                }
            }
            WakeNotice::Message { run, message } => {
                let _ = write!(
                    out,
                    "\n\n{} (subagentId: {}, agent: {}) says:\n{}\
                     \nReply with subagent_send.",
                    run.title,
                    run.run_id.as_str(),
                    run.agent_name,
                    message,
                );
            }
            WakeNotice::Question {
                run,
                question_id,
                question,
                options,
            } => {
                let _ = write!(
                    out,
                    "\n\n{} (subagentId: {}, agent: {}) asks (questionId: {}):\n{}",
                    run.title,
                    run.run_id.as_str(),
                    run.agent_name,
                    question_id,
                    question,
                );
                if !options.is_empty() {
                    out.push_str("\nOptions:");
                    for option in options {
                        let _ = write!(out, "\n- {option}");
                    }
                }
                out.push_str("\nYou may answer it with subagent_answer, or leave it for the user.");
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "wake_tests.rs"]
mod wake_tests;

#[cfg(test)]
#[path = "wake_reopen_tests.rs"]
mod wake_reopen_tests;

#[cfg(test)]
#[path = "wake_groups_tests.rs"]
mod wake_groups_tests;

#[cfg(test)]
#[path = "wake_owed_tests.rs"]
mod wake_owed_tests;

#[cfg(test)]
#[path = "stop_work_tests.rs"]
mod stop_work_tests;
