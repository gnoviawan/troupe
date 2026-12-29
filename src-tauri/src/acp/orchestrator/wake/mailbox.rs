//! The wake mailboxes: per root chat, the notices that wait, the delivery in
//! flight, what the parent already read, the wake streak and the retries.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;

use super::{WakeNotice, MAX_WAKE_STREAK, WAKE_TURN_PREFIX};
use crate::acp::orchestrator::run::RunId;
use crate::crew::rooms::WorkFor;

/// Whom each chat turn that has sub-agents to report is for.
pub(crate) type ForWhom = HashMap<String, WorkFor>;

/// First delay of the retry that re-attempts a wake the root chat could not
/// take (no live agent owns it, or the prompt was refused); it doubles up to
/// [`MAX_RETRY_DELAY`].
const FIRST_RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(5);
const MAX_RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(60);
/// Retries before a chat waits for its next prompt to flush (about 40 min).
pub(super) const MAX_RETRIES: u32 = 40;

/// Exclusive delivery state of one root chat's mailbox. Making `Idle`,
/// `Starting`, and `InFlight` enum variants prevents concurrent delivery tasks
/// from overlapping and ties an in-flight turn id strictly to `InFlight`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum DeliveryState {
    /// No wake delivery is running or in flight.
    Idle,
    /// A delivery task claimed the mailbox and is probing root chat readiness
    /// before taking the pending batch. `recheck` records a flush trigger that
    /// arrived during the async probe so it is never lost.
    Starting { recheck: bool },
    /// A wake prompt with `turn_id` is being submitted or running on the root
    /// chat. Cleared when its `acp:prompt_complete` arrives (or if submission
    /// fails). `recheck` records another turn completing while submission raced
    /// a `Busy` error.
    InFlight { turn_id: String, recheck: bool },
}

/// Per-root-chat wake mailbox.
struct RootMailbox {
    /// Settled notices in arrival order.
    pending: VecDeque<WakeNotice>,
    /// Notices whose wake the chat refused for good. They wait until the chat
    /// did something else or another notice comes, so they do not hold up the
    /// ones after them.
    refused: Vec<WakeNotice>,
    /// Runs that have already produced a wake notice for this chat (at most
    /// one notice per settle).
    enqueued: HashSet<RunId>,
    /// Runs whose terminal state the parent already read via `subagent_wait`
    /// or `subagent_status` (suppresses pending or late-arriving settled notices).
    acknowledged: HashSet<RunId>,
    /// Questions already answered or cancelled; their pending notices are
    /// dropped and a late restore does not bring them back.
    resolved_questions: HashSet<String>,
    delivery: DeliveryState,
    /// Consecutive autonomous wake turns with no user prompt in between.
    streak: u32,
    /// Incremented on every non-wake prompt reset so a failed delivery never
    /// decrements a freshly-reset streak.
    streak_epoch: u64,
    /// Ensures the loop-guard warning is logged once per streak saturation.
    limit_logged: bool,
    /// The id of the retry timer that is pending for this chat.
    retry: Option<u64>,
    /// Retries since the last accepted prompt on this chat.
    retries: u32,
}

impl RootMailbox {
    fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            refused: Vec::new(),
            enqueued: HashSet::new(),
            acknowledged: HashSet::new(),
            resolved_questions: HashSet::new(),
            delivery: DeliveryState::Idle,
            streak: 0,
            streak_epoch: 0,
            limit_logged: false,
            retry: None,
            retries: 0,
        }
    }

    /// Queue `notice`, unless it reports a run or a question that needs none
    /// any more. Returns whether it was queued.
    fn push(&mut self, notice: WakeNotice) -> bool {
        if notice
            .question_id()
            .is_some_and(|id| self.resolved_questions.contains(id))
        {
            return false;
        }
        if notice.is_settled()
            && (self.acknowledged.contains(notice.run_id())
                || !self.enqueued.insert(notice.run_id().clone()))
        {
            return false;
        }
        self.take_refused_back();
        self.pending.push_back(notice);
        if let DeliveryState::Starting { recheck } | DeliveryState::InFlight { recheck, .. } =
            &mut self.delivery
        {
            *recheck = true;
        }
        true
    }

    /// Whether `notice` still says something nobody read or answered.
    fn is_news(&self, notice: &WakeNotice) -> bool {
        let was_read = notice.is_settled() && self.acknowledged.contains(notice.run_id());
        let is_closed = notice
            .question_id()
            .is_some_and(|id| self.resolved_questions.contains(id));
        !was_read && !is_closed
    }

    /// Drop every waiting notice that `wanted` does not keep.
    fn keep(&mut self, wanted: impl Fn(&WakeNotice) -> bool) {
        self.pending.retain(&wanted);
        self.refused.retain(&wanted);
    }

    fn is_in_flight(&self, turn_id: &str) -> bool {
        matches!(&self.delivery, DeliveryState::InFlight { turn_id: active, .. } if active == turn_id)
    }

    /// The chat did not take a wake: it does not count, unless a user's prompt
    /// began a new count meanwhile.
    fn undo_streak(&mut self, streak_epoch: u64) {
        if self.streak_epoch == streak_epoch {
            self.streak = self.streak.saturating_sub(1);
        }
    }

    fn put_first(&mut self, notices: Vec<WakeNotice>) {
        for notice in notices.into_iter().rev() {
            if self.is_news(&notice) {
                self.pending.push_front(notice);
            }
        }
    }

    fn take_refused_back(&mut self) {
        let refused = std::mem::take(&mut self.refused);
        self.put_first(refused);
    }
}

/// Notices claimed for the wake turn `turn_id`, with the streak metadata
/// needed for logging and rollback if submission fails.
pub(crate) struct TakenBatch {
    pub(crate) turn_id: String,
    pub(crate) notices: Vec<WakeNotice>,
    pub(crate) streak: u32,
    pub(crate) streak_epoch: u64,
}

/// Thread-safe registry of per-root-chat wake mailboxes.
#[derive(Default)]
pub(crate) struct WakeRegistry {
    mailboxes: Mutex<HashMap<String, RootMailbox>>,
    /// Id of the next retry timer.
    next_retry: AtomicU64,
}

/// A retry timer to start.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Retry {
    pub(crate) id: u64,
    pub(crate) delay: std::time::Duration,
}

impl WakeRegistry {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Enqueue a notice for `root`. Only a settled notice dedupes to one per
    /// run and is suppressed by `subagent_wait`/`subagent_status`; messages
    /// and questions always arrive in their own order. Returns `true` when
    /// the notice was queued.
    pub(crate) fn enqueue(&self, root: &str, notice: WakeNotice) -> bool {
        self.enqueue_all(root, vec![notice])
    }

    /// [`Self::enqueue`] for several notices at once, so no delivery takes
    /// only some of them. Returns `true` when any was queued.
    pub(crate) fn enqueue_all(&self, root: &str, notices: Vec<WakeNotice>) -> bool {
        let mut mailboxes = self.mailboxes.lock();
        let mailbox = mailboxes
            .entry(root.to_string())
            .or_insert_with(RootMailbox::new);
        let mut queued = false;
        for notice in notices {
            queued |= mailbox.push(notice);
        }
        queued
    }

    /// A `subagent_send` resumed `run`: its next settle is a new result, so
    /// it may queue a notice again even though an earlier one went out or
    /// was read.
    pub(crate) fn reopen_run(&self, root: &str, run: &RunId) {
        if let Some(mailbox) = self.mailboxes.lock().get_mut(root) {
            mailbox.enqueued.remove(run);
            mailbox.acknowledged.remove(run);
        }
    }

    /// Record that the parent already observed `run`'s terminal state, dropping
    /// a pending settled notice and suppressing a late enqueue from an
    /// in-flight `finish`. Messages and questions of the same run survive:
    /// they are not the result the parent read.
    pub(crate) fn acknowledge(&self, root: &str, run: &RunId) {
        let mut mailboxes = self.mailboxes.lock();
        let mailbox = mailboxes
            .entry(root.to_string())
            .or_insert_with(RootMailbox::new);
        mailbox.acknowledged.insert(run.clone());
        mailbox.keep(|notice| !notice.is_settled() || notice.run_id() != run);
    }

    /// Record that `question_id` resolved, dropping its pending notice. The
    /// id stays resolved so a notice restored after a failed delivery cannot
    /// report a question the user or parent already closed.
    pub(crate) fn drop_question(&self, root: &str, question_id: &str) {
        let mut mailboxes = self.mailboxes.lock();
        let Some(mailbox) = mailboxes.get_mut(root) else {
            return;
        };
        mailbox.resolved_questions.insert(question_id.to_string());
        mailbox.keep(|notice| notice.question_id().is_none_or(|id| id != question_id));
    }

    /// Drop what waits for `root` and `is_its` names. A run among it does not
    /// report the same end again.
    pub(crate) fn drop_notices(&self, root: &str, is_its: impl Fn(&WakeNotice) -> bool) {
        if let Some(mailbox) = self.mailboxes.lock().get_mut(root) {
            mailbox.keep(|notice| !is_its(notice));
        }
    }

    /// Claim the `Idle -> Starting` transition for `root` if notices are
    /// pending and the consecutive-wake guard allows another wake.
    pub(crate) fn begin_delivery(&self, root: &str) -> bool {
        let mut mailboxes = self.mailboxes.lock();
        let Some(mailbox) = mailboxes.get_mut(root) else {
            return false;
        };
        if mailbox.pending.is_empty() || !matches!(mailbox.delivery, DeliveryState::Idle) {
            return false;
        }
        if mailbox.streak >= MAX_WAKE_STREAK {
            if !mailbox.limit_logged {
                mailbox.limit_logged = true;
                log::warn!(
                    "[orchestrator] chat {} reached the {MAX_WAKE_STREAK}-wake streak limit; \
                     holding pending sub-agent updates until the user sends a prompt",
                    crate::logging::redact_session_id(root)
                );
            }
            return false;
        }
        mailbox.delivery = DeliveryState::Starting { recheck: false };
        true
    }

    /// Release `Starting -> Idle` when the root chat is not ready yet (no live
    /// owner or active turn). Returns `true` when a
    /// flush trigger arrived during the readiness probe and notices remain.
    pub(crate) fn abort_starting(&self, root: &str) -> bool {
        let mut mailboxes = self.mailboxes.lock();
        let Some(mailbox) = mailboxes.get_mut(root) else {
            return false;
        };
        match mailbox.delivery {
            DeliveryState::Starting { recheck } => {
                mailbox.delivery = DeliveryState::Idle;
                recheck && !mailbox.pending.is_empty()
            }
            DeliveryState::Idle | DeliveryState::InFlight { .. } => false,
        }
    }

    /// The turns the pending notices of `root` are of.
    pub(crate) fn pending_turns(&self, root: &str) -> HashSet<String> {
        let mailboxes = self.mailboxes.lock();
        let pending = mailboxes.get(root).into_iter().flat_map(|m| &m.pending);
        pending.filter_map(|notice| notice.work().get()).collect()
    }

    /// Transition `Starting -> InFlight { turn_id }` and take the first pending
    /// notice as one batch with all others for the same group, or for the same
    /// lack of one, which `for_whom` tells: a wake is one turn, so it has the
    /// rule of one group and shows in one. Those an earlier host already sent
    /// in a turn go out on their own, together and under that turn's id, so a
    /// chat that took it does not run it again. Returns `None` (returning to
    /// `Idle`) if the mailbox was closed, emptied, or hit the wake cap during
    /// the probe.
    pub(crate) fn take_for_delivery(&self, root: &str, for_whom: &ForWhom) -> Option<TakenBatch> {
        let mut mailboxes = self.mailboxes.lock();
        let mailbox = mailboxes.get_mut(root)?;
        if !matches!(mailbox.delivery, DeliveryState::Starting { .. }) {
            return None;
        }
        if mailbox.pending.is_empty() || mailbox.streak >= MAX_WAKE_STREAK {
            if mailbox.streak >= MAX_WAKE_STREAK
                && !mailbox.pending.is_empty()
                && !mailbox.limit_logged
            {
                mailbox.limit_logged = true;
                log::warn!(
                    "[orchestrator] chat {} reached the {MAX_WAKE_STREAK}-wake streak limit; \
                     holding pending sub-agent updates until the user sends a prompt",
                    crate::logging::redact_session_id(root)
                );
            }
            mailbox.delivery = DeliveryState::Idle;
            return None;
        }
        let first = mailbox.pending.front()?;
        let sent = first.sent_turn().map(str::to_string);
        let work = first.work().get();
        let whom = |work: &Option<String>| work.as_ref().and_then(|turn| for_whom.get(turn));
        // A turn that is not in `for_whom` came just now and goes on its own.
        let goes_along = |notice: &WakeNotice| {
            let other = notice.work().get();
            other == work || whom(&work).is_some_and(|first| whom(&other) == Some(first))
        };
        let (notices, later): (Vec<_>, Vec<_>) = std::mem::take(&mut mailbox.pending)
            .into_iter()
            .partition(|notice| {
                notice.sent_turn() == sent.as_deref() && (sent.is_some() || goes_along(notice))
            });
        mailbox.pending = later.into();
        let turn_id = sent.unwrap_or_else(|| format!("{WAKE_TURN_PREFIX}{}", uuid::Uuid::new_v4()));
        mailbox.streak += 1;
        let streak = mailbox.streak;
        let streak_epoch = mailbox.streak_epoch;
        mailbox.delivery = DeliveryState::InFlight {
            turn_id: turn_id.clone(),
            recheck: false,
        };
        Some(TakenBatch {
            turn_id,
            notices,
            streak,
            streak_epoch,
        })
    }

    /// The chat refused the wake turn `turn_id` for good: keep its `notices`
    /// aside. Returns whether others are left to deliver.
    pub(crate) fn set_aside(
        &self,
        root: &str,
        turn_id: &str,
        notices: Vec<WakeNotice>,
        streak_epoch: u64,
    ) -> bool {
        let mut mailboxes = self.mailboxes.lock();
        let Some(mailbox) = mailboxes.get_mut(root) else {
            return false;
        };
        if !mailbox.is_in_flight(turn_id) {
            return false;
        }
        mailbox.delivery = DeliveryState::Idle;
        mailbox.undo_streak(streak_epoch);
        mailbox.refused.extend(notices);
        !mailbox.pending.is_empty()
    }

    /// Put `notices` back at the front of `root`'s pending queue (skipping any
    /// acknowledged in the meantime), release `InFlight { turn_id } -> Idle`,
    /// and undo the streak bump if no user prompt reset it meanwhile. Returns
    /// whether a flush trigger arrived during the failed attempt.
    pub(crate) fn restore_failed_delivery(
        &self,
        root: &str,
        turn_id: &str,
        notices: Vec<WakeNotice>,
        streak_epoch: u64,
    ) -> bool {
        let mut mailboxes = self.mailboxes.lock();
        let Some(mailbox) = mailboxes.get_mut(root) else {
            return false;
        };
        let recheck = match &mailbox.delivery {
            DeliveryState::InFlight {
                turn_id: active,
                recheck,
            } if active == turn_id => *recheck,
            _ => return false,
        };
        mailbox.delivery = DeliveryState::Idle;
        mailbox.put_first(notices);
        mailbox.undo_streak(streak_epoch);
        recheck && !mailbox.pending.is_empty()
    }

    /// Handle `acp:prompt_complete` on `root`. Clears `InFlight` when its turn
    /// id matches, marks `recheck` if a delivery probe is running, and returns
    /// `true` when the caller should spawn a delivery attempt.
    pub(crate) fn on_prompt_complete(&self, root: &str, completed_turn_id: Option<&str>) -> bool {
        let mut mailboxes = self.mailboxes.lock();
        let Some(mailbox) = mailboxes.get_mut(root) else {
            return false;
        };
        // After a wake of others the chat would only refuse them again.
        if !completed_turn_id.is_some_and(|id| id.starts_with(WAKE_TURN_PREFIX)) {
            mailbox.take_refused_back();
        }
        match &mut mailbox.delivery {
            DeliveryState::Idle => !mailbox.pending.is_empty(),
            DeliveryState::Starting { recheck } => {
                *recheck = true;
                false
            }
            DeliveryState::InFlight { turn_id, recheck } => {
                if completed_turn_id == Some(turn_id.as_str()) {
                    mailbox.delivery = DeliveryState::Idle;
                    !mailbox.pending.is_empty()
                } else {
                    *recheck = true;
                    false
                }
            }
        }
    }

    /// Handle a turnless claim
    /// releasing on `root`. Returns `true` when the caller should spawn a
    /// delivery attempt.
    pub(crate) fn on_flush_trigger(&self, root: &str) -> bool {
        let mut mailboxes = self.mailboxes.lock();
        let Some(mailbox) = mailboxes.get_mut(root) else {
            return false;
        };
        match &mut mailbox.delivery {
            DeliveryState::Idle => !mailbox.pending.is_empty(),
            DeliveryState::Starting { recheck } | DeliveryState::InFlight { recheck, .. } => {
                *recheck = true;
                false
            }
        }
    }

    /// Defensive clear for `InFlight { turn_id }` when `complete_prompt_turn`
    /// returns without a matching `prompt_complete` having cleared it first.
    pub(crate) fn clear_if_in_flight(&self, root: &str, turn_id: &str) -> bool {
        let mut mailboxes = self.mailboxes.lock();
        let Some(mailbox) = mailboxes.get_mut(root) else {
            return false;
        };
        if mailbox.is_in_flight(turn_id) {
            mailbox.delivery = DeliveryState::Idle;
            !mailbox.pending.is_empty()
        } else {
            false
        }
    }

    /// Arm a retry for `root` when notices are pending and no retry timer is
    /// pending. Returns the timer to start, or `None` when nothing is pending,
    /// a timer is already pending, or the retries ran out.
    pub(crate) fn arm_retry(&self, root: &str) -> Option<Retry> {
        let mut mailboxes = self.mailboxes.lock();
        let mailbox = mailboxes.get_mut(root)?;
        if mailbox.pending.is_empty() || mailbox.retry.is_some() || mailbox.retries >= MAX_RETRIES {
            return None;
        }
        let delay = FIRST_RETRY_DELAY
            .saturating_mul(1 << mailbox.retries.min(4))
            .min(MAX_RETRY_DELAY);
        mailbox.retries += 1;
        let id = self.next_retry.fetch_add(1, Ordering::Relaxed);
        mailbox.retry = Some(id);
        Some(Retry { id, delay })
    }

    /// The retry timer `id` of `root` fired. Returns whether it still counts.
    pub(crate) fn disarm_retry(&self, root: &str, id: u64) -> bool {
        let mut mailboxes = self.mailboxes.lock();
        let mailbox = mailboxes.get_mut(root);
        mailbox.is_some_and(|mailbox| mailbox.retry.take_if(|armed| *armed == id).is_some())
    }

    /// Someone stopped a wake of `root`: the retry timer that is pending from
    /// an earlier refusal no longer counts.
    pub(crate) fn cancel_retry(&self, root: &str) {
        if let Some(mailbox) = self.mailboxes.lock().get_mut(root) {
            mailbox.retry = None;
        }
    }

    /// Reset the retry budget on any accepted prompt, and the consecutive-wake
    /// streak when the prompt is not a wake.
    pub(crate) fn on_prompt_accepted(&self, root: &str, turn_id: Option<&str>) {
        let mut mailboxes = self.mailboxes.lock();
        let Some(mailbox) = mailboxes.get_mut(root) else {
            return;
        };
        mailbox.retries = 0;
        if turn_id.is_some_and(|id| id.starts_with(WAKE_TURN_PREFIX)) {
            return;
        }
        mailbox.streak = 0;
        mailbox.limit_logged = false;
        mailbox.streak_epoch = mailbox.streak_epoch.wrapping_add(1);
    }

    /// Whether a wake of `root` is on its way, or is tried again by itself. One
    /// that waits for the chat's next turn is not.
    pub(crate) fn wakes_soon(&self, root: &str) -> bool {
        self.mailboxes.lock().get(root).is_some_and(|mailbox| {
            mailbox.delivery != DeliveryState::Idle
                || (mailbox.retry.is_some() && !mailbox.pending.is_empty())
        })
    }

    /// Dispose the root chat's mailbox on chat close.
    pub(crate) fn dispose_root(&self, root: &str) -> bool {
        self.mailboxes.lock().remove(root).is_some()
    }

    #[cfg(test)]
    pub(crate) fn has_mailbox(&self, root: &str) -> bool {
        self.mailboxes.lock().contains_key(root)
    }

    #[cfg(test)]
    pub(crate) fn pending_count(&self, root: &str) -> usize {
        self.mailboxes
            .lock()
            .get(root)
            .map_or(0, |mailbox| mailbox.pending.len() + mailbox.refused.len())
    }

    #[cfg(test)]
    pub(crate) fn streak(&self, root: &str) -> u32 {
        self.mailboxes
            .lock()
            .get(root)
            .map_or(0, |mailbox| mailbox.streak)
    }
}
