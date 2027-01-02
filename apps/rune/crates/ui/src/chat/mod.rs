//! The chat transcript (`components/chat/ChatMessageList.tsx` with `ChatMessage` and
//! `TurnActivity`): one virtual row per timeline row in the centred `max-w-3xl` column, inside
//! a scroll viewport that follows the end while it is at the end and holds the reader's place
//! when scrolled up (`ScrollSpec::stick_bottom`; virtual rows keep their first visible row),
//! with `MessageScrollerButton`'s "Scroll to latest" over the bottom while it is scrolled up, and
//! a mark per user message down its left edge to jump by (`marks.rs`).
//!
//! Tool calls draw as `ToolCallCard`s and thought runs as `ThoughtGroup`s; a subagent dispatch
//! draws nothing here, its row is in the agents tray above the composer (`agents_tray*.rs`). Scrolling up to the first row pages older messages in
//! (`loadOlderMessages`), and so does a cut history too short to fill the viewport; the virtual rows keep the reader's row in place across the prepend.
//! Back at the end, the window drops its backfill allowance (`clearSessionBackfill`).

pub mod agents_tray;
pub mod agents_tray_parts;
pub mod agents_tray_sheet;
pub mod agents_tray_view;
pub mod approval_args;
pub mod approvals;
pub mod attachments;
pub mod audio;
pub mod page;
pub mod picture;
pub mod playable;
pub mod prompt_card;
pub mod question;
pub(crate) mod question_card;
pub mod background;
mod cache;
pub mod comu_consent;
pub mod consent;
pub mod crew_post;
pub mod diff;
mod diff_offset;
pub mod exit_plan;
pub mod enter;
pub mod folds;
pub mod fork;
pub mod codex_reopen;
pub mod latest;
pub mod async_question;
pub mod elicitation;
pub mod elicitation_questions;
pub mod lifecycle;
pub mod lightbox;
mod marks;
pub mod notice;
pub mod opencode_notice;
pub mod opencode_asks;
pub mod opencode_tools;
pub mod plan;
pub mod older_status;
mod past_agents;
mod reveal;
mod rows;
pub mod sizes;
pub mod user_chips;
pub mod via;
pub mod watched;
pub mod selection;
pub mod subagent_detail;
pub mod subagent_panel;
pub mod subagent_update;
pub mod strips;
pub mod goal;
pub mod suggestion;
pub mod subagents;
mod switch;
pub mod thought;
pub use rows::FLASH;
pub use switch::strip_handoff_header;
pub mod timeline;
pub mod tool_call;
mod simple;
#[cfg(test)]
mod simple_tests;
mod tool_call_background;
pub mod trace;
pub mod tool_names;
mod codex_mcp;
pub mod tool_results;
pub mod tray_motion;
pub mod turn;
pub mod worktree_card;

#[cfg(test)]
mod agents_tray_tests;
#[cfg(test)]
mod agents_tray_view_tests;
#[cfg(test)]
mod agents_tray_nest_tests;
#[cfg(test)]
mod approvals_tests;
#[cfg(test)]
mod attachments_tests;
#[cfg(test)]
mod diff_tests;
#[cfg(test)]
mod async_question_tests;
#[cfg(test)]
mod elicitation_tests;
#[cfg(test)]
mod elicitation_questions_tests;
#[cfg(test)]
mod message_actions_tests;
#[cfg(test)]
mod codex_reopen_tests;
#[cfg(test)]
mod notice_tests;
#[cfg(test)]
mod plan_motion_tests;
#[cfg(test)]
mod plan_tests;
#[cfg(test)]
mod older_status_tests;
#[cfg(test)]
mod past_agents_tests;
#[cfg(test)]
mod phone_lines_tests;
#[cfg(test)]
mod prompt_card_tests;
#[cfg(test)]
mod row_cache_tests;
#[cfg(test)]
mod scroll_tests;
#[cfg(test)]
mod subagent_detail_tests;
#[cfg(test)]
mod subagent_panel_tests;
#[cfg(test)]
mod subagent_update_tests;
#[cfg(test)]
mod timeline_tests;
#[cfg(test)]
mod visible_keys_tests;
#[cfg(test)]
mod tool_call_tests;
#[cfg(test)]
mod trace_tests;
#[cfg(test)]
mod tool_names_tests;
#[cfg(test)]
mod turn_tests;
#[cfg(test)]
mod user_chips_tests;
#[cfg(test)]
mod enter_tests;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use model::acp;
use rune::{El, GrowthSpec, ScrollPos, ScrollSpec, col, el, text};
use theme::Tokens;

use crate::ThinBar as _;
use crate::markdown::Hooks;
use crate::type_::TEXT_SM;
pub use timeline::{Activity, Item, Row, RowKind, message_text, rows};

/// `LIST_PADDING_Y_PX`: room above the first row and below the last.
pub const LIST_PADDING_Y: f32 = 24.0;
/// `max-w-3xl`.
pub const COLUMN_MAX_W: f32 = 768.0;
/// How many older messages one scroll-up pages in (`loadOlderMessages(sessionId, 50)`).
pub const OLDER_PAGE: usize = 50;
/// The scroll viewport's key; a chat's is `chat-scroll-{session}`.
pub fn scroll_key(session_id: &str) -> String {
    format!("chat-scroll-{session_id}")
}

/// The column of all rows of a transcript, in its scroller.
pub fn rows_key(session_id: &str) -> String {
    format!("chat-rows-{session_id}")
}

/// A detail line the tray shows, and the newest one it is holding back.
#[derive(Clone, Debug, Default, PartialEq)]
struct ThrottledLine {
    shown: String,
    changed_at: f64,
    latest: String,
}

/// The tool card the agents tray last revealed, and when its ring started.
#[derive(Clone, Debug, Default, PartialEq)]
struct Ringed {
    key: String,
    nonce: u64,
    since: f64,
    lasts: f64,
}

/// What the reader set by hand: the open state of turns' activity rows, and the transcripts
/// scrolled up from their end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reader {
    /// Each turn's open state and the `active`, `attention` and `has_final` the view last saw
    /// it with (`TurnActivity`'s `open` and its effect; `turn.rs`).
    folds: std::cell::RefCell<BTreeMap<String, (bool, turn::Seen)>>,
    /// Per turn, how many steps show (`useTurnStepWindow`), once the reader asked for earlier ones.
    step_limits: BTreeMap<String, usize>,
    /// Per session, the timeline ids that arrived live (`useEnterTracker`; `enter.rs`).
    enter: std::cell::RefCell<BTreeMap<String, enter::Tracker>>,
    away: BTreeSet<String>,
    /// Chats whose whole transcript fits its viewport, as last laid out.
    fits: BTreeSet<String>,
    /// Sub-agent update events the reader folded or opened by hand, by message id.
    update_folds: BTreeMap<String, bool>,
    /// Sub-agent update events that opened by themselves for a waiting question.
    updates_auto_open: std::cell::RefCell<BTreeSet<String>>,
    /// Sub-agent update events showing their prompt text.
    update_prompts: BTreeSet<String>,
    /// Per session, the row count the reader last saw at the end (`seenCount`; `latest.rs`).
    seen: std::cell::RefCell<BTreeMap<String, usize>>,
    /// The options picked in the open questions.
    pub picks: approvals::Picks,
    /// Per session, the subagent dispatch whose panel is open.
    subagent_panels: BTreeMap<String, String>,
    /// Per session, the panels a nested subagent's panel opened over (`SubagentSurface`'s stack).
    subagent_stacks: BTreeMap<String, Vec<(String, Vec<String>)>>,
    /// Per session, the list the open panel's row sat in (`siblings`).
    subagent_siblings: BTreeMap<String, Vec<String>>,
    /// Per session, the key of the chat row the open detail came from, which takes focus back.
    subagent_openers: BTreeMap<String, String>,
    /// The panel the next subagent open stacks over, set by a row inside a panel.
    subagent_nesting: Option<(String, String)>,
    /// Subagent prompts (the task and follow-ups) the reader expanded, by session and turn key:
    /// tool-call ids are only unique within their session.
    subagent_prompts: BTreeSet<(String, String)>,
    /// The width the subagent panel's prompts last laid out in: a prompt is clamped when it
    /// wraps past three lines there (`PromptTurn` measures its rendered lines).
    subagent_prompt_width: Option<f32>,
    /// Per session, which way the last Previous or Next stepped (`siblingSwitch(dir)`), and how
    /// many steps the open detail has taken since it opened.
    subagent_steps: BTreeMap<String, (tray_motion::Dir, u32)>,
    /// Subagents a stop was sent for, until their record leaves running.
    stopping: BTreeMap<String, f64>,
    /// Tool call cards whose result the reader opened, by card key.
    tools_open: BTreeSet<String>,
    /// Edit diffs shown in full, as `{card key}-diff-{n}`.
    diffs_open: BTreeSet<String>,
    /// Per session, the plan bar the reader folded or opened, and whether the plan was
    /// finished then.
    plan_folds: BTreeMap<String, (bool, bool)>,
    /// Per session, the keys of the last plan shown (`previousList`): a list sharing none is new.
    plan_keys: BTreeMap<String, Vec<String>>,
    /// Plan entries showing their detail, by session and [`plan::entry_ids`].
    plan_entries: BTreeSet<(String, String)>,
    /// Per session, the error the reader dismissed (`dismissedError`).
    pub dismissed_error: BTreeMap<String, String>,
    /// Sessions whose error notice shows its details.
    pub error_details: BTreeSet<String>,
    /// What the reader entered in each open elicitation form, by request.
    forms: BTreeMap<String, elicitation::Form>,
    /// Thought groups the reader opened or closed by hand (`userOverride`), by group key.
    thought_folds: BTreeMap<String, bool>,
    /// Thought groups showing all their text (More).
    thoughts_expanded: BTreeSet<String>,
    /// Thought groups whose text overflows the collapsed box, from its last collapsed layout.
    thoughts_overflow: BTreeSet<String>,
    /// Thought boxes the reader scrolled up from their end.
    thoughts_away: BTreeSet<String>,
    /// Chats whose agents tray the reader expanded (local UI state, not persisted).
    tray_open: BTreeSet<String>,
    /// Per running subagent row, the detail line the tray shows, when it last changed and the
    /// newest one waiting (`useThrottledValue`): a line changes at most every 500 ms.
    detail_throttle: std::cell::RefCell<BTreeMap<String, ThrottledLine>>,
    /// The tool card a tray row revealed, ringed until its ring ends (`revealRing`).
    ring: Option<Ringed>,
    /// Counts the reveals, so a card revealed again mounts a new ring and replays the fade.
    ring_nonce: u64,
    /// The message in phone "Select text" mode (`message-select-mode.ts`): one at a time.
    selecting: Option<String>,
    /// The user-message marks on the transcript's left edge (`marks.rs`).
    marks: marks::Marks,
    /// Per tool card: whether the view last saw its call settled, and when it saw it settle.
    tool_settles: std::cell::RefCell<BTreeMap<String, (bool, Option<f64>)>>,
    /// Per session, the key of the last reply drawn in a row of its own, and the commit it got
    /// that row in ([`Reader::reply_moved`]).
    last_reply: std::cell::RefCell<BTreeMap<String, (Option<String>, Option<u64>)>>,
    /// Per session, where a fork can start ([`Reader::offer_fork`]).
    forks: fork::Offers,
}

impl Reader {
    /// The message in select-text mode, if any.
    pub fn selecting(&self) -> Option<&str> {
        self.selecting.as_deref()
    }

    /// `enterMessageSelectMode`: starts the mode on `message_id`; any other message leaves it.
    pub fn enter_select(&mut self, message_id: &str) -> bool {
        if self.selecting.as_deref() == Some(message_id) {
            return false;
        }
        self.selecting = Some(message_id.to_owned());
        log::info!("[chat] select text mode entered");
        true
    }

    /// `exitMessageSelectMode`: leaves the mode if `message_id` holds it (None: any message).
    pub fn exit_select(&mut self, message_id: Option<&str>) -> bool {
        if self.selecting.is_none() || message_id.is_some_and(|id| self.selecting.as_deref() != Some(id)) {
            return false;
        }
        self.selecting = None;
        log::info!("[chat] select text mode left");
        true
    }

    /// The session's transcript is scrolled up from its end.
    pub fn is_away(&self, session_id: &str) -> bool {
        self.away.contains(session_id)
    }

    /// Opens the panel of the dispatch `tool_call_id` in `session_id`; `siblings` is the list
    /// its row sits in (its group, the pill's list), which Previous and Next walk. A row in an
    /// open panel (after [`Reader::nest_subagent`]) stacks the panel it opened from, so Back
    /// returns to it; any other open starts a fresh stack (`SubagentSurface`'s `open`).
    pub fn open_subagent(&mut self, session_id: &str, tool_call_id: &str, siblings: &[String]) {
        match self.subagent_nesting.take() {
            Some((session, parent)) if session == session_id => {
                let under = self.subagent_siblings.get(session_id).cloned().unwrap_or_default();
                self.subagent_stacks.entry(session).or_default().push((parent, under));
            }
            _ => {
                self.subagent_stacks.remove(session_id);
            }
        }
        log::info!("[subagents] showing subagent {}", model::acp::js::head(tool_call_id, 128));
        self.subagent_steps.remove(session_id);
        self.subagent_openers.remove(session_id);
        self.subagent_panels.insert(session_id.to_owned(), tool_call_id.to_owned());
        self.subagent_siblings.insert(session_id.to_owned(), siblings.to_vec());
    }

    /// [`Reader::open_subagent`] from the chat's own row keyed `opener` (a sub-agent update).
    pub fn open_subagent_from(&mut self, session_id: &str, tool_call_id: &str, siblings: &[String], opener: &str) {
        self.open_subagent(session_id, tool_call_id, siblings);
        self.subagent_openers.insert(session_id.to_owned(), opener.to_owned());
    }

    /// Hands over the row a closed detail came from, which takes focus back.
    pub fn take_subagent_opener(&mut self, session_id: &str) -> Option<String> {
        self.subagent_openers.remove(session_id)
    }

    /// The chat row the open detail came from; None when the tray or its sheet opened it.
    pub fn subagent_opener(&self, session_id: &str) -> Option<&str> {
        self.subagent_openers.get(session_id).map(String::as_str)
    }

    /// The next [`Reader::open_subagent`] in `session_id` opens from the panel of `parent`.
    pub fn nest_subagent(&mut self, session_id: &str, parent: &str) {
        self.subagent_nesting = Some((session_id.to_owned(), parent.to_owned()));
    }

    /// Previous or Next: shows a sibling in place of the open panel, keeping its list and stack.
    pub fn step_subagent(&mut self, session_id: &str, tool_call_id: &str) {
        let siblings = self.subagent_siblings(session_id);
        let at = |id: &str| siblings.iter().position(|s| s == id);
        let shown = self.subagent_panels.get(session_id).and_then(|open| at(open));
        if let (Some(from), Some(to)) = (shown, at(tool_call_id)) {
            let dir = if to >= from { tray_motion::Dir::Next } else { tray_motion::Dir::Prev };
            let steps = self.subagent_steps.get(session_id).map_or(0, |(_, n)| *n);
            self.subagent_steps.insert(session_id.to_owned(), (dir, steps + 1));
        }
        self.subagent_panels.insert(session_id.to_owned(), tool_call_id.to_owned());
    }

    /// Back: the nearest panel this one opened from that the chat still `holds`, with its
    /// list, or the chat when none is left.
    pub fn back_subagent(&mut self, session_id: &str, holds: impl Fn(&str) -> bool) {
        while let Some((parent, siblings)) = self.subagent_stacks.get_mut(session_id).and_then(Vec::pop) {
            if holds(&parent) {
                self.subagent_panels.insert(session_id.to_owned(), parent);
                self.subagent_siblings.insert(session_id.to_owned(), siblings);
                return;
            }
            log::info!("[subagents] Back skipped a panel the chat no longer holds");
        }
        self.close_subagent(session_id);
    }

    /// The panels under the open one, oldest first.
    pub fn subagent_stack(&self, session_id: &str) -> Vec<&str> {
        self.subagent_stacks.get(session_id).map_or_else(Vec::new, |stack| stack.iter().map(|(id, _)| id.as_str()).collect())
    }

    /// The list the open panel's row sat in, which Previous and Next walk.
    pub fn subagent_siblings(&self, session_id: &str) -> &[String] {
        self.subagent_siblings.get(session_id).map_or(&[], Vec::as_slice)
    }

    pub fn close_subagent(&mut self, session_id: &str) {
        if self.subagent_panels.remove(session_id).is_some() {
            log::info!("[subagents] closed the subagent panel");
        }
        self.subagent_steps.remove(session_id);
        self.subagent_stacks.remove(session_id);
        self.subagent_siblings.remove(session_id);
    }

    /// Whether the panel's prompt turn `key` shows in full (`PromptTurn`'s Show full prompt).
    /// The panel's prompt column width, once it has laid out.
    pub fn subagent_prompt_width(&self) -> Option<f32> {
        self.subagent_prompt_width
    }

    /// Records the prompt column's width; true when it changed (by half a point or more).
    pub fn set_subagent_prompt_width(&mut self, width: f32) -> bool {
        if self.subagent_prompt_width.is_some_and(|w| (w - width).abs() < 0.5) {
            return false;
        }
        self.subagent_prompt_width = Some(width);
        true
    }

    pub fn is_subagent_prompt_open(&self, session_id: &str, key: &str) -> bool {
        self.subagent_prompts.contains(&(session_id.to_owned(), key.to_owned()))
    }

    pub fn toggle_subagent_prompt(&mut self, session_id: &str, key: &str) {
        let entry = (session_id.to_owned(), key.to_owned());
        if !self.subagent_prompts.remove(&entry) {
            self.subagent_prompts.insert(entry);
        }
    }

    /// The dispatch whose panel is open in `session_id`.
    pub fn subagent_panel(&self, session_id: &str) -> Option<&str> {
        self.subagent_panels.get(session_id).map(String::as_str)
    }

    /// A stop was sent for `subagent_id` (`setStopping(true)`), or it settled. A stop the agent
    /// never confirms frees the button again after [`subagents::STOP_CONFIRM_TIMEOUT_MS`]
    /// (`expire_stops`).
    pub fn set_stopping(&mut self, subagent_id: &str, on: bool) {
        if on {
            self.stopping.insert(subagent_id.to_owned(), subagents::now_ms());
        } else {
            self.stopping.remove(subagent_id);
        }
    }

    pub fn is_stopping(&self, subagent_id: &str) -> bool {
        self.stopping.contains_key(subagent_id)
    }

    /// Frees the Stop of every subagent whose stop waited past the timeout; true when any did.
    pub fn expire_stops(&mut self, now: f64) -> bool {
        let before = self.stopping.len();
        self.stopping.retain(|_, sent| now - *sent < subagents::STOP_CONFIRM_TIMEOUT_MS);
        self.stopping.len() != before
    }

    /// Milliseconds until the next waiting stop times out, if any waits.
    #[must_use]
    pub fn stop_due(&self, now: f64) -> Option<f64> {
        self.stopping.values().map(|sent| (sent + subagents::STOP_CONFIRM_TIMEOUT_MS - now).max(0.0)).reduce(f64::min)
    }

    /// Whether the agents tray of `session_id` is expanded.
    pub fn is_tray_open(&self, session_id: &str) -> bool {
        self.tray_open.contains(session_id)
    }

    /// Expands or collapses the agents tray of `session_id`; true when that changed it.
    pub fn set_tray_open(&mut self, session_id: &str, open: bool) -> bool {
        if open { self.tray_open.insert(session_id.to_owned()) } else { self.tray_open.remove(session_id) }
    }

    /// The chats whose agents tray is expanded.
    pub fn open_trays(&self) -> impl Iterator<Item = &String> {
        self.tray_open.iter()
    }

    /// `useThrottledValue` for a running row's detail line `latest`: the first change after a
    /// quiet spell shows at once; one that follows too soon waits for the rest of the window and
    /// then shows the newest, so a fast run of tool calls does not flicker. `now` is epoch ms.
    pub fn throttled_detail(&self, key: &str, latest: &str, now: f64) -> String {
        let mut lines = self.detail_throttle.borrow_mut();
        let line = lines.entry(key.to_owned()).or_insert_with(|| ThrottledLine { shown: latest.to_owned(), changed_at: now, latest: latest.to_owned() });
        latest.clone_into(&mut line.latest);
        if line.shown != line.latest && now - line.changed_at >= tray_motion::DETAIL_THROTTLE_MS {
            line.shown.clone_from(&line.latest);
            line.changed_at = now;
        }
        line.shown.clone()
    }

    /// Forgets the lines held back: no tray shows its rows.
    pub fn forget_details(&mut self) {
        self.detail_throttle.get_mut().clear();
    }

    /// Milliseconds until the soonest line held back may show its newest text, if any waits.
    #[must_use]
    pub fn detail_throttle_due(&self, now: f64) -> Option<f64> {
        let lines = self.detail_throttle.borrow();
        lines.values().filter(|l| l.shown != l.latest).map(|l| (l.changed_at + tray_motion::DETAIL_THROTTLE_MS - now).max(0.0)).reduce(f64::min)
    }

    /// `ToolCallCard`'s `endedAt`: the wall clock `now` when the view saw the card `key` turn
    /// settled. A card first seen settled (loaded from history) gets none, so it never shows a
    /// made-up duration; a stamp stays once taken, as React's state does.
    pub fn tool_settled_at(&self, key: &str, settled: bool, now: f64) -> Option<f64> {
        let mut seen = self.tool_settles.borrow_mut();
        let entry = seen.entry(key.to_owned()).or_insert((settled, None));
        if entry.0 != settled {
            if settled {
                entry.1 = Some(now);
            }
            entry.0 = settled;
        }
        entry.1
    }

    /// Opens the tool card or work run `key`.
    pub fn open_tool(&mut self, key: &str) {
        self.tools_open.insert(key.to_owned());
    }

    /// Opens the tool card `key` and gives it a ring that lasts [`tray_motion::reveal_ring_ms`]
    /// from `now` (epoch ms), with no fades when `still`.
    pub fn ring_tool(&mut self, key: &str, now: f64, still: bool) {
        self.tools_open.insert(key.to_owned());
        self.ring_nonce += 1;
        self.ring = Some(Ringed { key: key.to_owned(), nonce: self.ring_nonce, since: now, lasts: tray_motion::reveal_ring_ms(still) });
    }

    /// The reveal count of the ring the card `key` wears at `now`, if it is ringed; it changes
    /// with each reveal, so the view mounts the ring under a new key and the fade plays again.
    #[must_use]
    pub fn ring_of(&self, key: &str, now: f64) -> Option<u64> {
        self.ring.as_ref().filter(|r| r.key == key && now - r.since < r.lasts).map(|r| r.nonce)
    }

    /// Takes the ring away once it ran its course; true when that changed the view.
    pub fn expire_ring(&mut self, now: f64) -> bool {
        let over = self.ring.as_ref().is_some_and(|r| now - r.since >= r.lasts);
        if over {
            self.ring = None;
        }
        over
    }

    /// Milliseconds until the ring ends, if one is on screen.
    #[must_use]
    pub fn ring_due(&self, now: f64) -> Option<f64> {
        self.ring.as_ref().map(|r| (r.since + r.lasts - now).max(0.0))
    }

    pub fn is_tool_open(&self, key: &str) -> bool {
        self.tools_open.contains(key)
    }

    pub fn toggle_tool(&mut self, key: &str) {
        if !self.tools_open.remove(key) {
            self.tools_open.insert(key.to_owned());
        }
    }

    pub fn is_diff_open(&self, key: &str) -> bool {
        self.diffs_open.contains(key)
    }

    pub fn open_diff(&mut self, key: String) {
        self.diffs_open.insert(key);
    }

    /// Whether `session`'s plan shows only its bar: the reader's pick, closed again once the plan
    /// finishes; else folded on a phone or when finished.
    pub fn plan_collapsed(&self, session: &str, settled: bool, phone: bool) -> bool {
        match self.plan_folds.get(session) {
            Some(&(collapsed, was_settled)) => collapsed || (settled && !was_settled),
            None => phone || settled,
        }
    }

    pub fn toggle_plan(&mut self, session: &str, collapsed: bool, settled: bool) {
        self.plan_folds.insert(session.to_owned(), (!collapsed, settled));
    }

    pub fn is_plan_entry_open(&self, session: &str, id: &str) -> bool {
        self.plan_entries.contains(&(session.to_owned(), id.to_owned()))
    }

    pub fn toggle_plan_entry(&mut self, session: &str, id: &str) {
        let key = (session.to_owned(), id.to_owned());
        if !self.plan_entries.remove(&key) {
            self.plan_entries.insert(key);
        }
    }

    /// The form of the elicitation `request_id`.
    pub fn form(&mut self, request_id: &str) -> &mut elicitation::Form {
        self.forms.entry(request_id.to_owned()).or_default()
    }

    pub fn form_of(&self, request_id: &str) -> Option<&elicitation::Form> {
        self.forms.get(request_id)
    }

    /// `ThoughtGroup`'s open state: the reader's pick, else open while it streams.
    pub fn is_thought_open(&self, key: &str, streaming: bool) -> bool {
        self.thought_folds.get(key).copied().unwrap_or(streaming)
    }

    pub fn toggle_thought(&mut self, key: &str, streaming: bool) {
        let open = !self.is_thought_open(key, streaming);
        self.thought_folds.insert(key.to_owned(), open);
        if !open {
            self.thoughts_expanded.remove(key);
        }
    }

    pub fn is_thought_expanded(&self, key: &str) -> bool {
        self.thoughts_expanded.contains(key)
    }

    pub fn toggle_thought_expanded(&mut self, key: &str) {
        if !self.thoughts_expanded.remove(key) {
            self.thoughts_expanded.insert(key.to_owned());
        }
    }

    /// Whether the group's text clips in the collapsed box. Kept while expanded, so Less stays.
    pub fn thought_overflows(&self, key: &str) -> bool {
        self.thoughts_overflow.contains(key)
    }

    /// The group's text laid out `height` points tall; true when its overflow changed. An
    /// expanded box shows everything, so it keeps the last collapsed measure.
    pub fn measure_thought(&mut self, key: &str, height: f32) -> bool {
        if self.thoughts_expanded.contains(key) {
            return false;
        }
        if height > thought::BOX_MAX_H + 1.0 {
            self.thoughts_overflow.insert(key.to_owned())
        } else {
            self.thoughts_overflow.remove(key)
        }
    }

    pub fn is_thought_away(&self, key: &str) -> bool {
        self.thoughts_away.contains(key)
    }

    /// Records whether the thought box shows its end; true when that changed.
    pub fn set_thought_at_end(&mut self, key: &str, at_end: bool) -> bool {
        if at_end { self.thoughts_away.remove(key) } else { self.thoughts_away.insert(key.to_owned()) }
    }

    /// Records whether the transcript shows its end; true when that changed.
    pub fn set_at_end(&mut self, session_id: &str, at_end: bool) -> bool {
        if at_end { self.away.remove(session_id) } else { self.away.insert(session_id.to_owned()) }
    }

    /// Records whether the session's whole transcript fits its viewport; true when that changed.
    fn set_fits(&mut self, session_id: &str, fits: bool) -> bool {
        if fits { self.fits.insert(session_id.to_owned()) } else { self.fits.remove(session_id) }
    }
}

/// How the transcript reaches the app's state.
pub struct Lenses<S> {
    pub acp: fn(&S) -> &acp::State,
    pub reader: fn(&S) -> &Reader,
    pub reader_mut: fn(&mut S) -> &mut Reader,
    /// Applies one model action and runs its effects; the cards answer through it.
    pub step: fn(&mut S, acp::Event),
    /// Asks the host to stop a subagent (`stop_subagent`): the session and the record's id.
    pub stop_subagent: fn(&mut S, String, String),
    /// Opens a file a card of the chat (the session id) names, as `path` or `path:line`; a
    /// relative path is the chat's folder's.
    /// Opens a file a chat names: (session, the subagent checkout it resolves in when set, path).
    pub open_file: fn(&mut S, &str, Option<&str>, String),
    /// The glyph of a subagent's agent (`SubagentGlyph`): agent id, optional persisted
    /// config id and display name; the host owns stored-config resolution and the cache.
    /// An agent with no icon wears `Bot` (`AgentGlyph`), never the letter tile.
    pub agent_glyph: fn(&S, &Tokens, &str, Option<&str>, Option<&str>, f32) -> El,
    /// The glyph of the chat's own agent, for `ChatEmptyState`.
    pub session_glyph: fn(&S, &Tokens, &str, f32) -> El,
    /// A user message's Edit: its text as typed, composer tokens and all, goes into the chat's
    /// composer (`seedComposer`).
    pub edit_message: fn(&mut S, &str, String, &mut rune::Tx),
    /// Whether a reply offers Retry (`canOfferRetry`) in the session.
    pub can_retry: fn(&S, &str) -> bool,
    /// A reply's Retry: send the session's last user turn again (`handleRetry`).
    pub retry: fn(&mut S, &str),
    /// The worktree creation card of a chat launched into a new worktree, if it has one.
    pub worktree_card: fn(&S, &'static Tokens, &str) -> Option<El>,
    /// The transcript's text selection changed (`SelectionContextLayer`): the session and
    /// what it would add to the composer, None once it clears or holds nothing to add.
    pub select: fn(&mut S, &str, Option<Selected>),
    /// The message a note jump is flashing, and its note colour (`NOTE_FLASH_MS`). Without one a
    /// quote led there.
    pub note_flash: fn(&S, &str) -> Option<(String, Option<model::notes::NoteColor>)>,
    /// The colour each message's live excerpt note paints over it (`useThreadNoteHighlights`),
    /// by message id. Read once per transcript build.
    pub note_marks: fn(&S, &str) -> std::collections::HashMap<String, model::notes::NoteColor>,
    /// Phone: a long press or the row's More opens the message's actions sheet
    /// (`MessageActionsContextMenu`).
    pub message_sheet: fn(&mut S, &str, MessageSheet),
    /// Whether the chat keeps notes (`NoteSaveContext`): Save to Notes shows only then.
    pub keeps_notes: fn(&S, &str) -> bool,
    /// Whether the chat holds a text selection Save to Notes can take.
    pub has_selection: fn(&S, &str) -> bool,
    /// Select mode's Save to Notes: saves the held selection; true when it saved.
    pub save_selection: fn(&mut S, &mut rune::Tx) -> bool,
    /// Select mode's Done (and Escape, and back): leaves the mode.
    pub exit_select: fn(&mut S),
    /// The key of the element that holds a session's chat: its pane, or the quick chat's main
    /// area. A card that takes focus as it appears takes it only from inside there.
    pub chat_scope: fn(&S, &str) -> Option<String>,
}

/// The message a phone actions sheet acts on (`MessageActionsContextMenu`'s props).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageSheet {
    pub session: String,
    pub message_id: String,
    /// An agent reply ("Reply"); else the user's message ("Message").
    pub reply: bool,
    /// What Copy copies: a reply's whole turn (`turnText`), the user's typed text.
    pub text: String,
    /// What Save to Notes and Select text take: the message as its bubble shows it, no
    /// Markdown syntax (`messageExcerpt`).
    pub excerpt: crate::markdown::Rendered,
    /// The user's Edit text, when the message offers Edit.
    pub edit: Option<String>,
    /// The reply offers Retry.
    pub retry: bool,
}

impl MessageSheet {
    /// The sheet's title.
    #[must_use]
    pub fn title(&self) -> &'static str {
        if self.reply { "Reply" } else { "Message" }
    }

    /// The key of the element holding the message's text, for selecting all of it.
    #[must_use]
    pub fn text_key(&self) -> String {
        message_key(&self.message_id)
    }
}

/// The key of a message row's content, whose selectable text select mode selects.
#[must_use]
pub fn message_key(message_id: &str) -> String {
    format!("msg-{message_id}")
}

/// The message a transcript selection started in (`SelectionSource`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionSource {
    pub message_id: String,
    pub sender: String,
    pub label: String,
    pub turn_id: Option<String>,
}

/// A transcript selection that can become a selection context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub context: crate::composer::Context,
    /// A press is still making it: the "Add to context" button waits for the release.
    pub dragging: bool,
    /// The message the selection began in, when its element path names one.
    pub source: Option<SelectionSource>,
}


/// `readMessageSelection`'s source bubble: the first selected text whose element path or key
/// names a message. Virtual row keys are message ids, and assistant prose keys are `md-<id>`.
#[must_use]
pub fn selection_source(selection: &rune::TextSelection, messages: &[model::acp::types::ChatMessage]) -> Option<SelectionSource> {
    selection_source_of(selection, &message_sources(messages))
}

fn message_sources(messages: &[model::acp::types::ChatMessage]) -> Vec<SelectionSource> {
    messages
        .iter()
        .map(|message| {
            let sender = match message.role {
                model::acp::types::Role::User => "user",
                model::acp::types::Role::Agent => "agent",
                model::acp::types::Role::Thought => "thought",
            };
            let label = match message.role {
                model::acp::types::Role::User => "You",
                model::acp::types::Role::Agent => "Agent",
                model::acp::types::Role::Thought => "Thought",
            };
            let turn_id = message.rest.get("turnId").and_then(serde_json::Value::as_str).map(str::to_owned);
            SelectionSource { message_id: message.id.clone(), sender: sender.to_owned(), label: label.to_owned(), turn_id }
        })
        .collect()
}

fn selection_source_of(selection: &rune::TextSelection, sources: &[SelectionSource]) -> Option<SelectionSource> {
    for selected in selection.texts().iter().filter(|t| t.is_selected()) {
        for source in sources {
            let markdown_key = format!("md-{}", source.message_id);
            if selected.path().contains(&source.message_id) || selected.key() == Some(markdown_key.as_str()) {
                return Some(source.clone());
            }
        }
    }
    None
}

/// `readMessageSelection`'s context: the selected text, keeping the language when the whole
/// selection sits inside one code block.
#[must_use]
pub fn selection_context(selection: &rune::TextSelection) -> Option<crate::composer::Context> {
    let paths = selection.texts().iter().filter(|t| t.is_selected()).map(rune::SelectedText::path);
    let language = crate::markdown::code_language(paths);
    crate::composer::create_context(selection.text(), language.as_deref())
}

impl<S> Clone for Lenses<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S> Copy for Lenses<S> {}

/// What a transcript draws from: a session, its rows, and how to reach the state.
pub(crate) struct Ctx<S> {
    pub t: &'static Tokens,
    pub session: String,
    pub rows: Rc<Vec<Row>>,
    pub lenses: Lenses<S>,
    pub hooks: Hooks<S>,
    /// The phone shell: message actions come from a long press and a sheet.
    pub phone: bool,
    /// Each tinted row's note colour, by row key ([`Lenses::note_marks`]).
    pub marks: std::collections::HashMap<String, model::notes::NoteColor>,
    /// The subagents the transcript lists itself, found when a turn first asks ([`Ctx::past`]).
    pub past: std::cell::OnceCell<past_agents::Past>,
}

impl<S> Ctx<S> {
    fn past(&self, s: &S) -> &past_agents::Past {
        self.past.get_or_init(|| past_agents::Past::of((self.lenses.acp)(s), &self.session))
    }

    pub fn messages<'s>(&self, s: &'s S) -> &'s [acp::types::ChatMessage] {
        (self.lenses.acp)(s).messages.get(&self.session).map_or(&[], Vec::as_slice)
    }

    pub fn tools<'s>(&self, s: &'s S) -> &'s [acp::types::Object] {
        (self.lenses.acp)(s).tool_calls.get(&self.session).map_or(&[], Vec::as_slice)
    }

    pub fn switches<'s>(&self, s: &'s S) -> &'s [serde_json::Value] {
        (self.lenses.acp)(s).agent_switches.get(&self.session).map_or(&[], Vec::as_slice)
    }
}

/// Whether the session has a turn open (`activeTurn`), or OpenCode works outside one.
pub fn turn_active(state: &acp::State, session_id: &str) -> bool {
    state.sessions.get(session_id).is_some_and(|s| s.active_turn) || state.opencode_working(session_id)
}

/// The transcript of `session_id` as `state` holds it.
pub fn transcript<S: 'static>(
    t: &'static Tokens,
    state: &S,
    session_id: &str,
    lenses: Lenses<S>,
    hooks: Hooks<S>,
) -> El {
    transcript_on(t, state, session_id, lenses, hooks, false)
}

/// The keys a visible-row report names for `range`: each row's own key, plus, inside an
/// open Activity row, its narration messages' ids and thought runs' keys (the parents of the
/// Markdown drawn in it, as `md-{key}`). A folded Activity row draws only its header, so its
/// inner keys are not visible and a table Download menu opened from them closes (#2479).
pub(crate) fn visible_row_keys(
    rows: &[Row],
    range: std::ops::Range<usize>,
    messages: &[acp::types::ChatMessage],
    activity_open: &[bool],
) -> Vec<String> {
    let mut keys = Vec::new();
    for (n, row) in range.filter_map(|n| rows.get(n).map(|row| (n, row))) {
        keys.push(row.key.clone());
        let RowKind::Activity(activity) = &row.kind else { continue };
        if !activity_open.get(n).copied().unwrap_or(true) {
            continue;
        }
        for item in &activity.items {
            match item {
                Item::Message(n) => keys.extend(messages.get(*n).map(|m| m.id.clone())),
                Item::Thoughts(run) => keys.extend(run.first().and_then(|n| messages.get(*n)).map(|m| thought::key_of(&m.id))),
                Item::Tool(_) | Item::Switch(_) => {}
            }
        }
    }
    keys
}

/// `useChatTimelineEmpty`: the session's transcript has nothing to show yet and no turn runs,
/// so the chat shows its start screen (`ChatEmptyState`).
pub fn timeline_empty(acp_state: &acp::State, session_id: &str) -> bool {
    let messages = acp_state.messages.get(session_id).map_or(&[][..], Vec::as_slice);
    let tools = acp_state.tool_calls.get(session_id).map_or(&[][..], Vec::as_slice);
    let switches = acp_state.agent_switches.get(session_id).map_or(&[][..], Vec::as_slice);
    let active = turn_active(acp_state, session_id);
    if active {
        return false;
    }
    // A user prompt or an agent switch is always a row: a chat with history answers without
    // building its timeline, which the transcript builds again on the same frame.
    timeline::idle_rows_empty(messages, tools, switches)
}

/// [`transcript`], on the phone shell when `phone`.
pub fn transcript_on<S: 'static>(
    t: &'static Tokens,
    state: &S,
    session_id: &str,
    lenses: Lenses<S>,
    hooks: Hooks<S>,
    phone: bool,
) -> El {
    transcript_mode_on(t, state, session_id, lenses, hooks, phone, false)
}

/// The same transcript, with tool activity and thoughts omitted in Simple mode.
pub fn transcript_mode_on<S: 'static>(
    t: &'static Tokens, state: &S, session_id: &str, lenses: Lenses<S>,
    hooks: Hooks<S>, phone: bool, simple: bool,
) -> El {
    let acp_state = (lenses.acp)(state);
    let messages = acp_state.messages.get(session_id).map_or(&[][..], Vec::as_slice);
    let tools = acp_state.tool_calls.get(session_id).map_or(&[][..], Vec::as_slice);
    let switches = acp_state.agent_switches.get(session_id).map_or(&[][..], Vec::as_slice);
    let active = turn_active(acp_state, session_id);
    let worktree = !simple && (lenses.worktree_card)(state, t, session_id).is_some();
    let runs = hooks.folds.as_ref().map_or(&[][..], |folds| folds.runs.as_slice());
    let listed = cache::listed(
        acp_state,
        session_id,
        cache::Form { active, worktree, simple, folds: crate::markdown::probe::hash_of(&runs) },
        || {
            let mut rows = if simple { simple::rows(messages) } else { rows(messages, tools, switches, active) };
            if worktree {
                // `AgentChatPanel`: right after the first user message, else first.
                let at = rows.iter().position(|r| matches!(r.kind, RowKind::User(_))).map_or(0, |n| n + 1);
                rows.insert(at, Row { key: format!("worktree:{session_id}"), kind: RowKind::Worktree });
            }
            folds::fold(rows, messages, runs)
        },
        |rows| rows::enter_ids_of(rows, messages, tools),
    );
    if listed.rows.is_empty() {
        return empty(t, state, session_id, lenses);
    }
    let count = listed.rows.len();
    let away = (lenses.reader)(state).is_away(session_id);
    let new = (lenses.reader)(state).new_rows(session_id, count);
    let step = lenses.step;
    let marks: std::collections::HashMap<_, _> = (lenses.note_marks)(state, session_id).into_iter().map(|(id, color)| (message_key(&id), color)).collect();
    // Cached rows ask the hooks through this recorder, so a row knows what it showed.
    let hooks = crate::markdown::probe::recording(&hooks);
    // The phone has no pointer to slide along the marks, and no gutter to hold them.
    let sent: Rc<[usize]> = if phone { Rc::new([]) } else { marks::sent(&listed.rows, messages).into() };
    let strip = marks::marks(t, state, session_id, lenses, &listed.rows, &sent, !marks.is_empty());
    let ctx = Rc::new(Ctx { t, session: session_id.to_owned(), rows: listed.rows, lenses, hooks, phone, marks, past: Default::default() });
    // `useEnterTracker` over the whole timeline, so only rows that arrived live rise in.
    (lenses.reader)(state).track_enter(session_id, &listed.enter);
    let (keys, build, visible) = (ctx.clone(), ctx.clone(), ctx.clone());
    let sources = std::rc::Rc::new(message_sources(messages));
    let selecting = session_id.to_owned();
    let list = col()
        .key(rows_key(session_id))
        // The messages' text is one selection, as a web page's paragraphs are.
        .selection_group(true)
        .on_selection_change(move |s: &mut S, change: &rune::SelectionChange, tx: &mut rune::Tx| {
            // While a handler's change waits for its commit, Rune reports only where the selection
            // starts and ends, and the event's `Tx` has the text. Without it this is no clear.
            let selection = change.selection().or_else(|| change.virtual_document_selection().and(tx.text_selection()));
            let selected = selection.and_then(|selection| {
                selection_context(selection).map(|context| Selected {
                    context,
                    dragging: change.dragging(),
                    source: selection_source_of(selection, &sources),
                })
            });
            (lenses.select)(s, &selecting, selected);
        })
        .w_full()
        .max_w(COLUMN_MAX_W)
        .self_center()
        .growth(GrowthSpec::default())
        // The keys change only with the row list, so layout reads them only then.
        .virtual_rows_version(listed.version)
        .virtual_rows(
            count,
            120.0,
            move |_s: &S, n| Cow::Owned(keys.rows.get(n).map_or_else(String::new, |r| r.key.clone())),
            move |s: &S, n| match build.rows.get(n) {
                Some(row) => watched::row(&build, s, row, rows::build(&build, s, row, n)),
                None => el(),
            },
        )
        .on_visible_rows(move |s: &mut S, range| {
            // The first row shows: page older messages in for a reader who scrolled up to it,
            // and for a reader still at the end of a cut history. The newest messages of one
            // long turn fold into a row or two, too short to scroll up from, so waiting for the
            // scroll would leave everything before them out of reach. The model loads one page
            // at a time and stops at the head.
            let reader = (lenses.reader)(s);
            let wanted = reader.is_away(&visible.session) || (reader.fits.contains(&visible.session) && fills_itself((lenses.acp)(s), &visible.session));
            if range.start == 0 && !range.is_empty() && wanted {
                (lenses.step)(s, acp::Event::LoadOlderMessages(visible.session.clone(), OLDER_PAGE));
            }
            let open: Vec<bool> = visible
                .rows
                .iter()
                .map(|row| match &row.kind {
                    RowKind::Activity(activity) => (lenses.reader)(s).is_open(&row.key, activity),
                    _ => true,
                })
                .collect();
            let keys = visible_row_keys(&visible.rows, range.clone(), visible.messages(s), &open);
            let changed = visible.hooks.visible_rows.clone().is_some_and(|report| report(s, &visible.session, keys));
            let changed = (lenses.reader_mut)(s).marks.set_visible(&visible.session, &visible.rows, &sent, &range) || changed;
            let Some(scan) = visible.hooks.link_scan.clone() else {
                return changed;
            };
            let messages = visible.messages(s);
            for n in range {
                let index = match visible.rows.get(n).map(|row| &row.kind) {
                    Some(RowKind::User(index)) => Some(*index),
                    Some(RowKind::Reply { index, .. }) => Some(*index),
                    _ => None,
                };
                if let Some(message) = index.and_then(|index| messages.get(index)) {
                    scan(&visible.session, message, true);
                }
            }
            changed
        });
    let session = session_id.to_owned();
    let measured = session.clone();
    let watch = ctx.hooks.watched.clone();
    let laid_out = session.clone();
    // The painted fades need a solid ground; on glass the rows themselves fade out.
    let glass = crate::glass::on();
    let viewport = if glass { col().scroll_edge_fade(LIST_PADDING_Y) } else { col() };
    let viewport = viewport
        .key(scroll_key(session_id))
        .role("log")
        .label("Messages")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(sizes::SIDE)
        .scroll(ScrollSpec { stick_bottom: true })
        .on_at_bottom_if(move |s: &mut S, at_end| {
            let changed = (lenses.reader_mut)(s).set_at_end(&session, at_end);
            // Back at the live edge: the next flush trims the window to its bound again.
            if changed && at_end {
                (lenses.step)(s, acp::Event::ClearSessionBackfill(session.clone()));
            }
            changed
        })
        .on_scroll_offset_state(move |s: &mut S, at: ScrollPos, tx: &mut rune::Tx| {
            let fits = at.max[1] < 1.0;
            let changed = (lenses.reader_mut)(s).set_fits(&measured, fits);
            if changed && fits && fills_itself((lenses.acp)(s), &measured) {
                (lenses.step)(s, acp::Event::LoadOlderMessages(measured.clone(), OLDER_PAGE));
            } else {
                tx.live_only();
            }
        })
        .child(col().w_full().pt(LIST_PADDING_Y).pb(LIST_PADDING_Y).child(list))
        .thin_bar(t);
    // On the viewport and not on the frame, which has a layout handler of its own.
    let viewport = match watch {
        Some(watch) => (watch.list)(viewport),
        None => viewport,
    };
    // The turn's end moves its reply out of the steps into a row of its own while the steps fold.
    // Animated, the reply the reader just watched arrive leaves the screen and slides up again
    // from under the composer, so that commit lands at once.
    let reply_moved = (lenses.reader)(state).reply_moved(session_id, &ctx.rows);
    let frame = el();
    let frame = if reply_moved { frame.instant_changes() } else { frame };
    let frame = frame
        .key(format!("chat-transcript-{session_id}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_layout_tx(move |s: &mut S, [_, _, w, h], tx: &mut rune::Tx| {
            if phone || !(lenses.reader_mut)(s).marks.set_size(&laid_out, [w, h]) {
                tx.live_only();
            }
        })
        .child(viewport)
        .children((!glass).then(|| edges(t)).into_iter().flatten())
        .children(strip);
    let frame = if away { frame.child(latest::scroll_to_latest::<S>(t, session_id, new)) } else { frame };
    match older_status::older_banner_kind(acp_state, session_id) {
        Some(kind) => frame.child(older_status::banner(t, kind, session_id, step)),
        None => frame,
    }
}

/// What a transcript in Code has over its upper and its lower edge, so that rows fade there.
pub fn edges(t: &Tokens) -> [El; 2] {
    let ground = t.colors.terminal_bg;
    [true, false].map(|top| {
        let e = el()
            .key(if top { "chat-fade-top" } else { "chat-fade-bottom" })
            .w_full()
            .h(LIST_PADDING_Y)
            .linear_gradient(if top { std::f32::consts::PI } else { 0.0 }, [(0.0, ground), (1.0, ground.alpha(0.0))])
            .a11y_hidden();
        if top { e.pin(Some(0.0), Some(0.0), Some(0.0), None) } else { e.pin(Some(0.0), None, Some(0.0), Some(0.0)) }
    })
}

/// Whether a chat too short to scroll pages older messages in by itself: its history is cut, and
/// no page failed, which waits for Try again.
fn fills_itself(acp_state: &acp::State, session_id: &str) -> bool {
    acp_state.history_cut(session_id) && !acp_state.older_failed(session_id)
}

/// `ChatEmptyState`, reduced: a chat with no messages yet.
fn empty<S>(t: &'static Tokens, state: &S, session_id: &str, lenses: Lenses<S>) -> El {
    col()
        .key(format!("chat-empty-{session_id}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(10.0)
        .child((lenses.session_glyph)(state, t, session_id, 24.0))
        .child(text("No messages yet").font(TEXT_SM).color(t.colors.muted_foreground))
}
