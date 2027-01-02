use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::mpsc;

use super::decide::{self, ChatHolder, LimitContext, LimitDecision, ResumePlan, SHORTEST_WINDOW};
use super::relaunch::Relaunch;
use super::schedule::{Schedule, ScheduledResume};
use super::windows::{self, ChatModel, Handled, TurnLimits};
use super::{
    resume_notice, switch_notice, window_name, AccountRef, ClaudeLimitAction,
    ClaudeLimitActionEvent, Input, LimitedAccounts, TurnClock, CLAUDE_CONFIG_ID,
};
use crate::acp::claude_accounts::usage::ClaudeRateLimit;
use crate::acp::claude_accounts::ClaudeAccountsSnapshot;
use crate::acp::claude_agent::ClaudeLaunchAuth;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::events::EVENT_CLAUDE_LIMIT_ACTION;
use crate::acp::manager::PromptAcceptHook;
use crate::acp::{AcpManager, SignInCheck};
use crate::logging::redact_session_id;
use crate::web::WsRelaySink;

/// How long a due resume waits for the held turn it cancelled to end.
const CANCEL_WAIT: Duration = Duration::from_secs(10);

/// The agent repeats its usage update; each limit is handled once.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Attempt {
    session_id: String,
    resets_at: Option<i64>,
    account_id: String,
}

pub(crate) struct Supervisor {
    pub(super) acp: Arc<AcpManager>,
    pub(super) relay: Arc<WsRelaySink>,
    pub(super) schedule: Schedule,
    grace: Duration,
    limited: Arc<LimitedAccounts>,
    attempts: HashSet<Attempt>,
    turns: TurnLimits,
    pub(super) clock: Arc<TurnClock>,
}

impl Supervisor {
    pub(crate) fn new(
        acp: Arc<AcpManager>,
        relay: Arc<WsRelaySink>,
        schedule: Schedule,
        grace: Duration,
        clock: Arc<TurnClock>,
        limited: Arc<LimitedAccounts>,
    ) -> Self {
        // A resume loaded from disk was not held when it was scheduled. Hold
        // it now so a reap after a client reopens the chat keeps the recipe.
        for session_id in schedule.session_ids() {
            acp.keep_launch_recipe(&session_id, true);
        }
        Self {
            acp,
            relay,
            schedule,
            grace,
            limited,
            attempts: HashSet::new(),
            turns: TurnLimits::default(),
            clock,
        }
    }

    pub(crate) async fn run(mut self, mut inbox: mpsc::UnboundedReceiver<Input>) {
        loop {
            let wait = self.schedule.next_at().map(|at| {
                let due = epoch(at) + self.grace;
                due.duration_since(SystemTime::now()).unwrap_or_default()
            });
            // Inputs first: a turn, a close or a cancel that arrived with the
            // timer must reach the schedule before a resume acts on it.
            tokio::select! {
                biased;
                input = inbox.recv() => match input {
                    Some(input) => self.handle(input).await,
                    None => break,
                },
                () = sleep_or_forever(wait) => self.resume_due().await,
            }
        }
    }

    async fn handle(&mut self, input: Input) {
        match input {
            Input::Limit {
                agent_id,
                session_id,
                limit,
                undecided,
            } => {
                self.on_limit(agent_id, session_id, limit).await;
                drop(undecided);
            }
            Input::SetResume {
                session_id,
                at,
                reply,
            } => {
                let _ = reply.send(self.set_resume(&session_id, at));
            }
            Input::TurnStarted { session_id, seq } => {
                self.drop_resume(&session_id, "a turn of the chat started", true);
                self.turns.started(&session_id.0);
                self.clock.settle(&session_id.0, seq);
            }
            Input::Closed {
                session_id,
                deleted,
            } => {
                self.turns.forget(&session_id.0);
                self.drop_resume(&session_id, "the chat was closed", !deleted);
            }
            Input::AgentStopped { agent_id } => {
                log::debug!("[claude-limit] agent {agent_id} stopped");
                self.forget_unheld_recipes();
            }
        }
    }

    /// Forget the recipe of every chat whose agent stopped and that neither
    /// supervisor is holding for a scheduled resume.
    fn forget_unheld_recipes(&self) {
        self.acp.forget_recipes_without_agent();
    }

    pub(super) fn hold_recipe(&self, session_id: &str) {
        self.acp.keep_launch_recipe(session_id, true);
    }

    pub(super) fn release_recipe(&self, session_id: &str) {
        self.acp.keep_launch_recipe(session_id, false);
        self.forget_unheld_recipes();
    }

    /// Drop the chat's scheduled resume; `announce` tells its clients.
    fn drop_resume(&mut self, session_id: &SessionId, why: &str, announce: bool) {
        let Some(entry) = self.schedule.remove(&session_id.0) else {
            return;
        };
        log::info!(
            "[claude-limit] scheduled resume of chat {} dropped: {why}",
            redact_session_id(&session_id.0)
        );
        self.release_recipe(&session_id.0);
        if announce {
            self.emit(
                session_id,
                &entry.project_id,
                ClaudeLimitAction::ResumeCancelled,
            );
        }
    }

    async fn on_limit(&mut self, agent_id: AgentId, session_id: SessionId, limit: ClaudeRateLimit) {
        let chat = redact_session_id(&session_id.0);
        let Some(launch) = self.acp.agent_launch(&agent_id) else {
            log::info!("[claude-limit] chat {chat} reached a limit on an agent the host did not launch for a client; skipped");
            return;
        };
        if launch.config.config_id.as_deref() != Some(CLAUDE_CONFIG_ID) {
            return;
        }
        let ClaudeLaunchAuth::Account(agent_account) = launch.claude else {
            log::info!("[claude-limit] chat {chat} reached a limit on credentials that no account switch changes; skipped");
            return;
        };
        let Some(project_id) = launch.project_id else {
            log::info!("[claude-limit] chat {chat} reached a limit outside a project; skipped");
            return;
        };
        let claude = self.acp.claude_agent();
        if let Some(handled) = self
            .turns
            .handled(&session_id.0, &agent_account)
            .filter(|handled| handled.resets_at.is_some())
        {
            self.extend_limit(&session_id, handled, &limit);
            return;
        }
        // A prompt that starts during either read belongs to a newer turn.
        // Moving the chat would cancel that turn, so the move is skipped.
        let turn_mark = self.clock.now();
        let snapshot = match claude.profile_list().await {
            Ok(snapshot) => snapshot,
            Err(error) => {
                log::warn!("[claude-limit] chat {chat}: could not read the accounts: {error}");
                return;
            }
        };
        let chat_account = snapshot
            .account_for(Some(&project_id), Some(&session_id.0))
            .to_string();
        let usage = if snapshot.auto_switch && agent_account == chat_account {
            claude.accounts_usage(true).await.unwrap_or_else(|error| {
                log::warn!("[claude-limit] usage read failed: {error}");
                Vec::new()
            })
        } else {
            Vec::new()
        };
        let model = if usage.is_empty() {
            ChatModel::default()
        } else {
            ChatModel::of_chat(&self.acp, &session_id.0).await
        };
        let usage = windows::for_model(&usage, &model);
        let (resets_at, kind) = windows::blocking_reset(
            &limit,
            usage.iter().find(|u| u.account_id == agent_account),
            &model,
        );
        let attempt = Attempt {
            session_id: session_id.0.clone(),
            resets_at,
            account_id: agent_account.clone(),
        };
        let handled = Handled {
            account_id: agent_account.clone(),
            resets_at,
            scheduled: None,
        };
        if !self.attempts.insert(attempt.clone()) {
            self.turns.note(&session_id.0, handled);
            return;
        }
        let now = SystemTime::now();
        self.limited.mark(
            &agent_account,
            resets_at.map_or(now + SHORTEST_WINDOW, epoch),
        );
        if self.clock.started_since(&session_id.0, turn_mark) {
            // The account stays limited. This signal did not move the chat,
            // so a later limit for the same reset can still switch or resume.
            self.attempts.remove(&attempt);
            log::info!(
                "[claude-limit] chat {chat} started a newer turn during the limit check; left alone"
            );
            return;
        }
        self.turns.note(&session_id.0, handled.clone());
        let candidates =
            decide::rank_alternatives(&decide::candidates(&snapshot, &usage, Some(&agent_account)));
        let decision = decide::decide(&LimitContext {
            agent_account: &agent_account,
            chat_account: &chat_account,
            auto_switch: snapshot.auto_switch,
            candidates: &candidates,
            limited_until: &self.limited.snapshot(),
            resets_at: resets_at.map(epoch),
            now,
        });
        log::info!("[claude-limit] chat {chat} reached its limit: {decision:?}");
        let window = window_name(kind.as_deref());
        let name = |id: &str| account_ref(&snapshot, id);
        match decision {
            LimitDecision::Switch { to } => {
                let applied = claude
                    .set_chat_account(
                        &project_id,
                        &session_id.0,
                        Some(&to),
                        Some(&agent_account),
                        SignInCheck::Required,
                    )
                    .await;
                match applied {
                    Ok(true) => {
                        let (from, to) = (name(&agent_account), name(&to));
                        let notice = switch_notice(&from.name, &to.name, window);
                        self.move_chat(&session_id, &project_id, &agent_id, from, to, notice)
                            .await;
                    }
                    Ok(false) => log::info!(
                        "[claude-limit] chat {chat} changed its account first; it continues there"
                    ),
                    Err(error) => {
                        self.attempts.remove(&attempt);
                        log::warn!(
                            "[claude-limit] switching the account of chat {chat} failed: {}",
                            scrub(&error, &session_id)
                        );
                        self.emit(
                            &session_id,
                            &project_id,
                            ClaudeLimitAction::Failed { reason: error },
                        );
                    }
                }
            }
            LimitDecision::Restart => {
                let (from, to) = (name(&agent_account), name(&chat_account));
                let notice = switch_notice(&from.name, &to.name, window);
                self.move_chat(&session_id, &project_id, &agent_id, from, to, notice)
                    .await;
            }
            LimitDecision::ResumeAt { at } => {
                let at = epoch_secs(at);
                self.hold_recipe(&session_id.0);
                self.schedule.insert(ScheduledResume {
                    session_id: session_id.0.clone(),
                    project_id: project_id.clone(),
                    at,
                    account_id: Some(agent_account),
                    window: kind,
                    turn_mark: self.clock.now(),
                    retry: None,
                });
                self.turns.note(
                    &session_id.0,
                    Handled {
                        scheduled: Some(at),
                        ..handled
                    },
                );
                self.emit(
                    &session_id,
                    &project_id,
                    ClaudeLimitAction::ResumeScheduled { at: at * 1000 },
                );
            }
            LimitDecision::Ignore { .. } => {}
        }
    }

    /// The same turn reported its limit again with a later reset: the account
    /// stays limited, and a scheduled resume waits, until then. The decision
    /// already taken stands.
    fn extend_limit(
        &mut self,
        session_id: &SessionId,
        mut handled: Handled,
        limit: &ClaudeRateLimit,
    ) {
        let Some(at) = limit.resets_at else {
            return;
        };
        let slack = crate::acp::claude_accounts::live::SAME_RESET_SECS;
        if handled
            .resets_at
            .is_some_and(|known| at <= known.saturating_add(slack))
        {
            return;
        }
        log::info!(
            "[claude-limit] chat {} reported a later reset in the same turn",
            redact_session_id(&session_id.0)
        );
        self.limited.mark(&handled.account_id, epoch(at));
        self.attempts.insert(Attempt {
            session_id: session_id.0.clone(),
            resets_at: Some(at),
            account_id: handled.account_id.clone(),
        });
        handled.resets_at = Some(at);
        if let Some(mut entry) = handled
            .scheduled
            .and_then(|was| self.schedule.get_at(&session_id.0, was))
        {
            entry.at = at;
            entry.window.clone_from(&limit.kind);
            let project_id = entry.project_id.clone();
            self.schedule.insert(entry);
            handled.scheduled = Some(at);
            self.emit(
                session_id,
                &project_id,
                ClaudeLimitAction::ResumeScheduled { at: at * 1000 },
            );
        }
        self.turns.note(&session_id.0, handled);
    }

    fn set_resume(&mut self, session_id: &SessionId, at: Option<SystemTime>) -> Result<(), String> {
        let chat = redact_session_id(&session_id.0);
        match at {
            Some(at) => {
                let (recipe, added) = self
                    .acp
                    .keep_present_launch_recipe(session_id)
                    .ok_or_else(|| "This chat is not open on the host.".to_string())?;
                let ClaudeLaunchAuth::Account(account_id) = &recipe.launch.claude else {
                    if added {
                        self.acp.keep_launch_recipe(&session_id.0, false);
                    }
                    return Err(
                        "This chat does not run on a Claude account Troupe manages.".to_string()
                    );
                };
                if recipe.launch.config.config_id.as_deref() != Some(CLAUDE_CONFIG_ID) {
                    if added {
                        self.acp.keep_launch_recipe(&session_id.0, false);
                    }
                    return Err(
                        "This chat does not run on a Claude account Troupe manages.".to_string()
                    );
                }
                let account_id = account_id.clone();
                let project_id = recipe.launch.project_id.clone().unwrap_or_default();
                let at = epoch_secs(at);
                self.schedule.insert(ScheduledResume {
                    session_id: session_id.0.clone(),
                    project_id: project_id.clone(),
                    at,
                    account_id: Some(account_id),
                    window: None,
                    turn_mark: self.clock.now(),
                    retry: None,
                });
                log::info!("[claude-limit] chat {chat} continues at {at} (asked by a client)");
                self.emit(
                    session_id,
                    &project_id,
                    ClaudeLimitAction::ResumeScheduled { at: at * 1000 },
                );
            }
            None => self.drop_resume(session_id, "a client cancelled it", true),
        }
        Ok(())
    }

    async fn resume_due(&mut self) {
        let now = SystemTime::now()
            .checked_sub(self.grace)
            .unwrap_or(UNIX_EPOCH);
        while let Some(entry) = self.schedule.take_next_due(epoch_secs(now)) {
            if crate::crew::is_over(&entry.session_id) {
                // A crew member went on with another AI in another chat.
                self.release_recipe(&entry.session_id);
                continue;
            }
            self.resume(entry).await;
        }
    }

    /// A turn of the chat started after its resume was scheduled: the user or
    /// an automation continued it, so the resume must not touch that turn.
    fn turn_started_since(&self, entry: &ScheduledResume) -> bool {
        let started = self.clock.started_since(&entry.session_id, entry.turn_mark);
        if started {
            log::info!(
                "[claude-limit] chat {} started a turn after its resume was scheduled; left alone",
                redact_session_id(&entry.session_id)
            );
        }
        started
    }

    async fn resume(&mut self, entry: ScheduledResume) {
        let session_id = SessionId(entry.session_id.clone());
        let chat = redact_session_id(&entry.session_id);
        let finish = |this: &Self| this.release_recipe(&entry.session_id);
        if !crate::acp::limit_recovery::can_resume(&self.acp, &session_id, CLAUDE_CONFIG_ID).await {
            log::warn!("[claude-limit] chat {chat} was due to continue, but the host restarted since and cannot reopen it; it continues when a client reopens it");
            self.emit(
                &session_id,
                &entry.project_id,
                ClaudeLimitAction::Failed {
                    reason: "The host restarted while this chat waited for its limit to reset. Send a message to continue."
                        .to_string(),
                },
            );
            finish(self);
            return;
        }
        let cancelled = |this: &Self| {
            this.emit(
                &session_id,
                &entry.project_id,
                ClaudeLimitAction::ResumeCancelled,
            );
            this.release_recipe(&entry.session_id);
        };
        // Held before the owner is read, so a client reopen in flight lands
        // first and one that starts now waits for this resume.
        let moving = self.acp.begin_host_move(&session_id).await;
        let claude = self.acp.claude_agent();
        let snapshot = claude.profile_list().await.ok();
        let chat_account = snapshot.as_ref().map(|s| {
            s.account_for(Some(&entry.project_id), Some(&entry.session_id))
                .to_string()
        });
        let owner = self.live_owner(&session_id, None).await;
        let from_agent_id = owner.as_ref().map(|agent| agent.0.clone()).or_else(|| {
            self.acp
                .persistence()?
                .metadata(&entry.session_id)
                .ok()?
                .runtime_agent_id
        });
        let launch = owner
            .as_ref()
            .and_then(|agent| self.acp.agent_launch(agent));
        let holder = match (&owner, &launch) {
            (None, _) => ChatHolder::Nobody,
            (Some(_), Some(launch))
                if launch.config.config_id.as_deref() == Some(CLAUDE_CONFIG_ID) =>
            {
                match &launch.claude {
                    ClaudeLaunchAuth::Account(id) => ChatHolder::Account(id),
                    _ => ChatHolder::Other,
                }
            }
            (Some(_), _) => ChatHolder::Other,
        };
        let plan =
            decide::plan_resume(holder, entry.account_id.as_deref(), chat_account.as_deref());
        log::info!("[claude-limit] chat {chat} is due to continue: {plan:?}");
        if plan == ResumePlan::Skip || self.turn_started_since(&entry) {
            cancelled(self);
            return;
        }
        let agent_id = match (plan, owner) {
            (ResumePlan::Continue, Some(agent)) => {
                if self
                    .acp
                    .is_turn_active(&agent, session_id.clone())
                    .await
                    .unwrap_or(false)
                {
                    // The turn the driver reports may be one that started
                    // since the check above.
                    if self.turn_started_since(&entry) {
                        cancelled(self);
                        return;
                    }
                    let _ = self.acp.cancel_prompt(&agent, session_id.clone()).await;
                    let _ = tokio::time::timeout(
                        CANCEL_WAIT,
                        self.acp.wait_turn_idle(&agent, session_id.clone()),
                    )
                    .await;
                }
                agent
            }
            (_, owner) => match self.relaunch(&moving, &session_id, owner.as_ref()).await {
                Ok(Relaunch::Done(relaunched)) => relaunched,
                Ok(Relaunch::HeldElsewhere(holder)) => {
                    log::info!(
                        "[claude-limit] chat {chat} is open on agent {holder} now; left there"
                    );
                    cancelled(self);
                    return;
                }
                Err(reason) => {
                    log::warn!(
                        "[claude-limit] chat {chat} did not continue after the reset: {}",
                        scrub(&reason, &session_id)
                    );
                    self.emit(
                        &session_id,
                        &entry.project_id,
                        ClaudeLimitAction::Failed { reason },
                    );
                    finish(self);
                    return;
                }
            },
        };
        let notice = match &entry.retry {
            Some(retry) => retry.notice.clone(),
            None => {
                let account = match (&entry.account_id, &snapshot) {
                    (Some(id), Some(snapshot)) => account_ref(snapshot, id).name,
                    _ => "the account".to_string(),
                };
                let reset = chrono::DateTime::from_timestamp(entry.at, 0)
                    .map_or_else(String::new, |at| at.format("%H:%M UTC").to_string());
                resume_notice(&account, window_name(entry.window.as_deref()), &reset)
            }
        };
        // Only the first try holds the chat for a client that waits for it: an
        // agent that is to be closed for other apps is not while it is held.
        let held = entry.retry.is_none().then_some(moving);
        let resumed = ClaudeLimitAction::Resumed {
            from_agent_id,
            new_agent_id: agent_id.0.clone(),
        };
        let resumed = self.says(&session_id, &entry.project_id, resumed);
        let taken = self
            .send_notice(&agent_id, &session_id, &notice, Some(resumed))
            .await;
        drop(held);
        match taken {
            Ok(()) => finish(self),
            Err(why) => self.did_not_go_on(entry, notice, why),
        }
    }

    /// The live agent that holds the chat, other than `except`.
    pub(super) async fn live_owner(
        &self,
        session_id: &SessionId,
        except: Option<&AgentId>,
    ) -> Option<AgentId> {
        crate::acp::limit_runtime::live_owner(&self.acp, session_id, except).await
    }

    pub(super) fn emit(&self, session_id: &SessionId, project_id: &str, action: ClaudeLimitAction) {
        self.says(session_id, project_id, action)();
    }

    /// [`Self::emit`] at a moment that someone else picks.
    pub(super) fn says(
        &self,
        session_id: &SessionId,
        project_id: &str,
        action: ClaudeLimitAction,
    ) -> PromptAcceptHook {
        let acp = Arc::clone(&self.acp);
        let event = ClaudeLimitActionEvent {
            session_id: session_id.0.clone(),
            project_id: project_id.to_string(),
            action,
        };
        Box::new(move || {
            acp.record_session_event(&event.session_id, EVENT_CLAUDE_LIMIT_ACTION, &event);
        })
    }
}

pub(super) use crate::acp::limit_runtime::scrub;

fn account_ref(snapshot: &ClaudeAccountsSnapshot, id: &str) -> AccountRef {
    let name = snapshot
        .profiles
        .iter()
        .find(|account| account.id == id)
        .map_or_else(|| id.to_string(), |account| account.name.clone());
    AccountRef {
        id: id.to_string(),
        name,
    }
}

fn epoch(secs: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(u64::try_from(secs).unwrap_or(0))
}

pub(super) fn epoch_secs(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

async fn sleep_or_forever(wait: Option<Duration>) {
    match wait {
        Some(wait) => tokio::time::sleep(wait).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
#[path = "supervisor_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "limit_check_tests.rs"]
mod limit_check_tests;
