//! `SubagentUpdateEvent`: a host-recorded batch of orchestrated sub-agent updates (a wake
//! prompt with `_meta["troupe.dev/subagentUpdate"]`) drawn as a timeline event, not a user
//! bubble. A chip between two rules counts the updates by kind and folds a list of rows: each
//! sub-agent's avatar, title and status, its branch and diff stat, its excerpt, error, message
//! or question, and answer buttons while the question is open. "Show prompt" reveals the
//! durable prompt text. The event carries no message actions. It opens by itself while one of
//! its questions waits, until the reader folds or opens it by hand.

use model::acp;
use model::acp::subagent_update::{SettledState, SubagentUpdate, UpdateItem, UpdateKind};
use rune::{Color, El, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::agents_tray_parts::{ROW_PRESS, ring};
use super::subagents::held;
use super::tool_results::subagent_dispatch_id;
use super::{Ctx, Reader};
use crate::type_::{MONO_XS_RELAXED, TEXT_SM_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use crate::{Button, ButtonSize, ButtonVariant};

/// `updateCounts`: completed, failed, stopped, asking, messaging.
pub fn counts(items: &[UpdateItem]) -> [usize; 5] {
    let mut out = [0; 5];
    for item in items {
        let slot = match &item.kind {
            UpdateKind::Settled { state: SettledState::Completed, .. } => 0,
            UpdateKind::Settled { state: SettledState::Failed, .. } => 1,
            UpdateKind::Settled { state: SettledState::Cancelled, .. } => 2,
            UpdateKind::Question { .. } => 3,
            UpdateKind::Message { .. } => 4,
        };
        out[slot] += 1;
    }
    out
}

/// The pill's label: "1 sub-agent update", "3 sub-agent updates".
pub fn label(n: usize) -> String {
    if n == 1 { "1 sub-agent update".to_owned() } else { format!("{n} sub-agent updates") }
}

/// The row's word for what one update says.
fn word(kind: &UpdateKind) -> &'static str {
    match kind {
        UpdateKind::Message { .. } => "Says",
        UpdateKind::Question { .. } => "Asks",
        UpdateKind::Settled { state: SettledState::Completed, .. } => "Done",
        UpdateKind::Settled { state: SettledState::Failed, .. } => "Failed",
        UpdateKind::Settled { state: SettledState::Cancelled, .. } => "Stopped",
    }
}

/// `statusFor`: the row's glyph and tone.
fn status(t: &Tokens, kind: &UpdateKind) -> (&'static rune::Icon, Color) {
    let c = &t.colors;
    match kind {
        UpdateKind::Message { .. } => (&i::MESSAGE_SQUARE, c.muted_foreground),
        UpdateKind::Question { .. } => (&i::HELP_CIRCLE, c.warning),
        UpdateKind::Settled { state: SettledState::Completed, .. } => (&i::CHECK, c.success),
        UpdateKind::Settled { state: SettledState::Failed, .. } => (&i::X, c.destructive),
        UpdateKind::Settled { state: SettledState::Cancelled, .. } => (&i::SQUARE, c.muted_foreground),
    }
}

/// The updates as plain text: each one's title, its state and what it says.
pub fn plain(items: &[UpdateItem]) -> String {
    let one = |item: &UpdateItem| {
        let head = format!("{} · {}", item.title, word(&item.kind));
        body(&item.kind).filter(|body| !body.trim().is_empty()).map_or(head.clone(), |body| format!("{head}\n{}", body.trim()))
    };
    items.iter().map(one).collect::<Vec<_>>().join("\n\n")
}

/// `itemBody`: the message, the question, or a settled run's error or excerpt.
pub fn body(kind: &UpdateKind) -> Option<&str> {
    match kind {
        UpdateKind::Message { text } => Some(text),
        UpdateKind::Question { question, .. } => Some(question),
        UpdateKind::Settled { error, excerpt, .. } => error.as_deref().or(excerpt.as_deref()),
    }
}

impl Reader {
    /// Whether the event of `message_id` is open: the reader's own pick, else open once one of
    /// its questions has waited (`open` starts at `hasPendingQuestion` and the effect only ever
    /// opens it until the reader toggles).
    pub fn is_update_open(&self, message_id: &str, pending: bool) -> bool {
        if let Some(open) = self.update_folds.get(message_id) {
            return *open;
        }
        let mut seen = self.updates_auto_open.borrow_mut();
        if pending {
            seen.insert(message_id.to_owned());
        }
        seen.contains(message_id)
    }

    /// The reader folded or opened the event by hand (`userToggled`).
    pub fn toggle_update(&mut self, message_id: &str, pending: bool) {
        let open = self.is_update_open(message_id, pending);
        self.update_folds.insert(message_id.to_owned(), !open);
    }

    pub fn is_update_prompt_shown(&self, message_id: &str) -> bool {
        self.update_prompts.contains(message_id)
    }

    /// Show prompt / Hide prompt.
    pub fn toggle_update_prompt(&mut self, message_id: &str) {
        if !self.update_prompts.remove(message_id) {
            self.update_prompts.insert(message_id.to_owned());
        }
    }
}

/// A count with its glyph in its tone; nothing for zero. The word is for screen readers.
fn badge(glyph: &'static rune::Icon, count: usize, word: &str, ink: Color) -> Option<El> {
    (count > 0).then(|| {
        row()
            .gap(2.0)
            .items_center()
            .role("text")
            .label(format!("{count} {word}"))
            .child(icon(glyph, 11.0).color(ink).a11y_hidden())
            .child(text(count.to_string()).font(TEXT_XS).color(ink).a11y_hidden())
    })
}

/// One update. It opens its subagent's detail while the chat holds that run (`runs`, the event's
/// runs the detail steps through); else it is plain text. The answers sit under the button.
fn row_view<S: 'static>(ctx: &Ctx<S>, state: &S, key: &str, item: &UpdateItem, runs: &[String]) -> El {
    let (t, lenses) = (ctx.t, ctx.lenses);
    let c = &t.colors;
    let (word, (glyph, tone)) = (word(&item.kind), status(t, &item.kind));
    let agent = item.agent_id.as_deref().unwrap_or("");
    let avatar = el()
        .size(28.0, 28.0)
        .center()
        .radius(14.0)
        .box_shadow(ring(1.0, c.border))
        .fill(c.muted)
        .a11y_hidden()
        .child((lenses.agent_glyph)(state, t, agent, item.config_id.as_deref(), Some(item.agent_name.as_str()), 16.0));
    let head = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(text(item.title.clone()).font(TEXT_SM_MEDIUM).color(c.foreground).single_line().truncate().min_w(0.0).grow(1.0))
        .child(row().gap(4.0).items_center().child(icon(glyph, 12.0).color(tone).a11y_hidden()).child(text(word).font(TEXT_XS).color(tone)));
    let mut lines = col().grow(1.0).min_w(0.0).gap(4.0).child(head);
    if let UpdateKind::Settled { branch, diff_stat, .. } = &item.kind
        && (branch.is_some() || diff_stat.is_some())
    {
        let mut meta = row().w_full().min_w(0.0).gap(6.0).items_center();
        if let Some(branch) = branch {
            meta = meta.child(
                row()
                    .shrink()
                    .min_w(0.0)
                    .gap(4.0)
                    .items_center()
                    .child(icon(&i::GIT_BRANCH, 11.0).color(c.muted_foreground).a11y_hidden())
                    .child(text(branch.clone()).font(TEXT_XS).color(c.muted_foreground).single_line().truncate().min_w(0.0)),
            );
        }
        if let Some(stat) = diff_stat {
            meta = meta.child(text(stat.clone()).font(TEXT_XS).color(c.muted_foreground).single_line());
        }
        lines = lines.child(meta);
    }
    if let Some(words) = body(&item.kind) {
        let p = text(words.to_owned()).font(TEXT_XS).wrap();
        lines = lines.child(match &item.kind {
            // `line-clamp-2`, red for an error.
            UpdateKind::Settled { error, .. } => p.max_lines(2).color(if error.is_some() { c.destructive } else { c.muted_foreground }),
            _ => p.color(c.foreground),
        });
    }
    let mut answers = None;
    if let UpdateKind::Question { question_id, options, .. } = &item.kind {
        let pending = (lenses.acp)(state).pending_questions.contains_key(question_id);
        if pending {
            let mut buttons = row().gap(6.0).flex_wrap();
            for option in options {
                let (id, value) = (question_id.clone(), option.clone());
                buttons = buttons.child(
                    Button::new(option.clone())
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .key(format!("{key}-answer-{option}"))
                        .on_press(move |s: &mut S| {
                            log::info!("[chat] answer sub-agent question {id}");
                            (lenses.step)(s, acp::Event::AnswerQuestion(id.clone(), vec![value.clone()]));
                        }),
                );
            }
            answers = Some(buttons.pl(50.0).pr(10.0).pb(8.0));
        } else {
            lines = lines.child(text("Answered").font(TEXT_XS).color(c.muted_foreground));
        }
    }
    let bottom = if answers.is_some() { 4.0 } else { 8.0 };
    let mut update = row().w_full().gap(12.0).items_start().px(10.0).pt(8.0).pb(bottom).radius(8.0).child(avatar).child(lines);
    let outer = col().key(key.to_owned()).role("listitem").w_full().radius(8.0);
    let dispatch = subagent_dispatch_id(&item.run_id);
    if !runs.contains(&dispatch) {
        return outer.child(update).children(answers);
    }
    let opener = format!("{key}-open");
    update = update
        .key(opener.clone())
        .role("button")
        .label(format!("{}, {word}", item.title))
        .focusable(true)
        .press_on_return()
        .press(c.foreground.alpha(ROW_PRESS));
    if let Some(words) = body(&item.kind) {
        update = update.append_control_description(words);
    }
    let update = opens(ctx, update, dispatch, runs, opener);
    outer.hover(c.row_hover).child(update).children(answers)
}

/// `row`, keyed `opener` in the chat, pressed to open the detail of `dispatch` among `runs`; the
/// closed detail gives focus back to it.
pub(super) fn opens<S: 'static>(ctx: &Ctx<S>, row: El, dispatch: String, runs: &[String], opener: String) -> El {
    let (lenses, session, runs, phone) = (ctx.lenses, ctx.session.clone(), runs.to_vec(), ctx.phone);
    row.on_press(move |s: &mut S, tx: &mut Tx| {
        (lenses.reader_mut)(s).open_subagent_from(&session, &dispatch, &runs, &opener);
        // The desktop detail replaces the chat, so focus goes in with it; a sheet takes its own.
        if !phone {
            tx.focus_when_shown(format!("subagent-back-{session}"), tx.focus_visible());
        }
    })
}

/// The event for the wake prompt `message_id` with its parsed `update` and prompt text.
pub(super) fn event<S: 'static>(ctx: &Ctx<S>, state: &S, message_id: &str, update: &SubagentUpdate, prompt: &str) -> El {
    let (t, lenses) = (ctx.t, ctx.lenses);
    let c = &t.colors;
    let acp_state = (lenses.acp)(state);
    let pending = update
        .items
        .iter()
        .any(|item| matches!(&item.kind, UpdateKind::Question { question_id, .. } if acp_state.pending_questions.contains_key(question_id)));
    let reader = (lenses.reader)(state);
    let open = reader.is_update_open(message_id, pending);
    let [completed, failed, stopped, asking, messaging] = counts(&update.items);
    let title = label(update.items.len());
    let mut badges = row().gap(6.0).items_center();
    for b in [
        badge(&i::CHECK, completed, "completed", c.success),
        badge(&i::X, failed, "failed", c.destructive),
        badge(&i::SQUARE, stopped, "stopped", c.muted_foreground),
        badge(&i::HELP_CIRCLE, asking, "asking", c.warning),
        badge(&i::MESSAGE_SQUARE, messaging, "messaging", c.muted_foreground),
    ]
    .into_iter()
    .flatten()
    {
        badges = badges.child(b);
    }
    let pill = row()
        .key(format!("subagent-update-chip-{message_id}"))
        .gap(6.0)
        .items_center()
        .h(22.0)
        .px(10.0)
        .radius(6.0)
        .box_shadow(ring(1.0, c.border))
        .fill(c.card)
        .child(icon(&i::BOT, 12.0).color(c.muted_foreground).a11y_hidden())
        .child(text(title.clone()).font(TEXT_XS_MEDIUM).color(c.muted_foreground))
        .child(badges)
        // A swapped glyph, not a turned one: the CPU canvas stops at a rotated layer (pin).
        .child(icon(if open { &i::CHEVRON_UP } else { &i::CHEVRON_DOWN }, 12.0).color(c.muted_foreground).a11y_hidden());
    let rule = || el().h(1.0).grow(1.0).fill(c.border).a11y_hidden();
    let toggled = message_id.to_owned();
    let trigger = row()
        .key(format!("subagent-update-toggle-{message_id}"))
        .role("button")
        .label(title)
        .expanded(open)
        .focusable(true)
        .w_full()
        .min_h(32.0)
        .gap(12.0)
        .items_center()
        .child(rule())
        .child(pill)
        .child(rule())
        .on_press(move |s: &mut S| (lenses.reader_mut)(s).toggle_update(&toggled, pending));
    let mut frame = col().key(format!("subagent-update-{message_id}")).w_full().py(8.0).child(trigger);
    if open {
        let mut list = col().role("list").w_full().gap(4.0).py(8.0);
        let mut runs: Vec<String> = Vec::new();
        for id in update.items.iter().map(|item| subagent_dispatch_id(&item.run_id)) {
            if !runs.contains(&id) && held(ctx.tools(state), &id).is_some() {
                runs.push(id);
            }
        }
        for (n, item) in update.items.iter().enumerate() {
            list = list.child(row_view(ctx, state, &format!("subagent-update-{message_id}-{n}"), item, &runs));
        }
        let shown = reader.is_update_prompt_shown(message_id);
        let toggled = message_id.to_owned();
        let mut body = col().key(format!("subagent-update-body-{message_id}")).w_full().child(list).child(
            row().px(10.0).pt(4.0).pb(4.0).child(
                Button::new(if shown { "Hide prompt" } else { "Show prompt" })
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .build(t)
                    .key(format!("subagent-update-prompt-toggle-{message_id}"))
                    .on_press(move |s: &mut S| (lenses.reader_mut)(s).toggle_update_prompt(&toggled)),
            ),
        );
        if shown {
            body = body.child(
                col()
                    .key(format!("subagent-update-prompt-{message_id}"))
                    .mx(10.0)
                    .mt(4.0)
                    .max_h(224.0)
                    .px(12.0)
                    .py(10.0)
                    .radius(8.0)
                    .border(1.0, c.border.alpha(0.6))
                    .fill(c.muted.alpha(0.4))
                    .scroll(rune::ScrollSpec { stick_bottom: false })
                    .child(text(prompt.to_owned()).font(MONO_XS_RELAXED).color(c.muted_foreground).wrap().selectable(true))
                    .thin_bar(t),
            );
        }
        frame = frame.child(body);
    }
    frame
}

