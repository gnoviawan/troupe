//! `PlanPanel`: the agent's plan docked over the transcript. A bar ("Plan", done of total, the
//! chevron) that folds the list of entries, each with its status mark, priority badge and text;
//! an entry with a detail opens to it. A finished plan starts folded, as does the phone's; a new
//! plan opens again.
//!
//! Motion follows `PlanPanel.tsx`: the card enters and leaves 4 px up on `CHAT_SPRING_SOFT`, the
//! body opens and shuts on the 250 ms accordion timing, entries rise 6 px in with an 80 ms stagger
//! (capped at three steps), a status mark pops in from .96 when it changes, and the chevron turns
//! over in 250 ms. A press that opens or shuts the body or an entry's detail moves the card's
//! height on the same 250 ms `cubic-bezier(0.22, 1, 0.36, 1)` tween (`Tx::motion_curve`), and so
//! does a host update that folds a finished plan or opens a new one (the app's `host_motion`).
//! Reduced motion lands all of it at once. The web build keeps an up/down chevron
//! and a still loader: its CPU canvas refuses a frame with a turned layer at the pinned Rune.

use model::acp::types::PlanEntry;
use model::acp::{is_new_plan_list, plan_entry_keys};
use rune::{Anim, Beat, El, Easing, Sequence, Spring, SpringPair, Transition, Tx, col, el, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::{Lenses, Reader};
use crate::type_::{TEXT_XS, TEXT_XS_MEDIUM, TEXT_XS_SEMIBOLD};

/// `CHAT_SPRING_SOFT`: stiffness 420, damping 38, mass 0.9.
///
/// A physical spring, not a `--duration-*` tween: React's plan card runs framer's
/// `CHAT_SPRING_SOFT` (`chat/chat-motion.ts`), which has no duration token, and a spring keeps
/// its velocity when an entry arrives mid-flight instead of restarting a fixed-length curve.
pub fn spring_soft() -> Spring {
    Spring::from_stiffness_damping(420.0, 38.0, 0.9)
}

/// The accordion's open and close springs (`--acc-expand`, `--acc-collapse`), critically damped.
fn disclosure(t: &Tokens) -> SpringPair {
    let secs = |ms: f32| (ms / 1000.0).max(0.001);
    SpringPair::new(Spring::new(secs(t.numbers.acc_expand), 0.0), Spring::new(secs(t.numbers.acc_collapse), 0.0))
}

/// The card's presence: opacity and 4 px up on the soft spring both ways; none when `still`.
pub fn card_transition(still: bool) -> Transition {
    if still {
        return Transition::none();
    }
    Transition::offset(0.0, -4.0).combined(Transition::opacity()).hold_layout().springs(SpringPair::new(spring_soft(), spring_soft()))
}

/// The body under the bar: no fade (`motion="chat"` animates only its track), its slot closing
/// as it leaves while the card's height glides on the accordion spring.
pub fn body_transition(t: &Tokens, still: bool) -> Transition {
    if still { Transition::none() } else { Transition::identity().hold_layout().springs(disclosure(t)) }
}

/// An entry's entrance: 6 px up and in on the soft spring, held `min(n, 3) × 80 ms`; it leaves at
/// once (no presence around the rows). `(transition, delay)`.
pub fn entry_enter(n: usize, still: bool) -> (Transition, f32) {
    if still {
        return (Transition::none(), 0.0);
    }
    let enter = Transition::offset(0.0, 6.0).combined(Transition::opacity()).springs(SpringPair::new(spring_soft(), spring_soft()));
    (Transition::asymmetric(enter, Transition::none()), n.min(3) as f32 * 0.08)
}

/// `iconPop` (`ICON_ENTER`): a new status mark fades in from 0 and grows from .96 together, over
/// 250 ms `easeOut` (an entrance starts fast and settles); it then holds. The old mark goes at
/// once (React's span has no presence).
pub static ICON_POP: [Beat; 2] = [Beat::new(0.0).opacity(0.0).scale(0.96), Beat::new(0.25).easing(Easing::EASE_OUT)];

/// The status mark's pop: [`ICON_POP`], or none when `still` (`REDUCED_TRANSITION`).
pub fn status_pop(still: bool) -> Option<Sequence> {
    (!still).then(|| Sequence::new(&ICON_POP))
}

/// `CollapseExpandMotion motion="chat"` (`CHAT_COLLAPSE`): 250 ms on `--acc-ease`, the
/// open or the close duration. The press that toggles a disclosure moves its layout on it.
pub fn disclosure_curve(t: &Tokens, opening: bool) -> Anim {
    let ms = if opening { t.numbers.acc_expand } else { t.numbers.acc_collapse };
    Anim::new(crate::motion::tween(ms, t.easings.acc_ease))
}

/// A press that opens (`opening`) or shuts a disclosure: its layout glides on
/// [`disclosure_curve`]; under reduced motion the change lands as the panel's does.
fn glide(tx: &mut Tx, t: &Tokens, opening: bool, still: bool) {
    if !still {
        tx.motion_curve(disclosure_curve(t, opening));
    }
}

/// `ChevronDown` turned over when `open`, over `--acc-chevron` without overshoot. Only the glyph
/// turns (`icon_rotation`): an `El::rotate` opens a turned layer, which the web client's CPU
/// canvas cannot draw, and it stops repainting.
pub fn chevron(t: &Tokens, open: bool, size: f32, ink: rune::Color) -> El {
    let turn = Spring::new((t.numbers.acc_chevron / 1000.0).max(0.001), 0.0);
    icon(&i::CHEVRON_DOWN, size).color(ink).icon_rotation(if open { std::f32::consts::PI } else { 0.0 }).motion(turn).a11y_hidden()
}

/// `Spinner`, held still under reduced motion. Its loop turns the glyph, so every canvas draws it.
fn loader(size: f32, ink: rune::Color, still: bool) -> El {
    crate::Spinner::new().size(size).decorative().build(ink, still)
}

/// `planEntryIdentity`.
pub(crate) fn identity(entry: &PlanEntry) -> String {
    match entry.text("id").map(model::js_trim).filter(|id| !id.is_empty()) {
        Some(id) => format!("id:{id}"),
        None => format!("content:{}", model::js_trim(entry.content())),
    }
}

/// What names each entry while the list changes around it: its identity, and for a twin its
/// count among them, in front: an identity starts with `id:` or `content:`, so no text can be
/// taken for a count.
pub(crate) fn entry_ids(entries: &[PlanEntry]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut name = |entry: &PlanEntry| {
        let id = identity(entry);
        let twin = seen.iter().filter(|k| **k == id).count();
        seen.push(id.clone());
        if twin == 0 { id } else { format!("{twin}:{id}") }
    };
    entries.iter().map(&mut name).collect()
}

impl Reader {
    /// `PlanPanel`'s effect on a list change: the session now shows `entries`. A list that
    /// shares no entry with the last one shown is a new plan: it opens unless already finished,
    /// and its entries' details start shut. An empty list keeps the last one to compare with.
    /// Returns whether it was a new plan.
    pub fn note_plan(&mut self, session: &str, entries: Option<&[PlanEntry]>) -> bool {
        let Some(entries) = entries.filter(|e| !e.is_empty()) else { return false };
        let keys: Vec<String> = entries.iter().flat_map(plan_entry_keys).collect();
        let fresh = self.plan_keys.get(session).is_some_and(|previous| is_new_plan_list(previous, &keys));
        if !fresh && let Some(previous) = self.plan_keys.get(session).filter(|previous| **previous != keys) {
            // A step known by its text that gets an id stays open.
            let names = entry_ids(entries);
            for (entry, name) in entries.iter().zip(names.clone()) {
                let (id, text) = (identity(entry), format!("content:{}", model::js_trim(entry.content())));
                let same_text = entries.iter().filter(|e| model::js_trim(e.content()) == model::js_trim(entry.content())).count();
                let was_one = previous.iter().filter(|key| **key == text).count() == 1;
                if !was_one && !names.contains(&text) {
                    // It was one of several, so nobody knows which of them stayed.
                    self.plan_entries.remove(&(session.to_owned(), text));
                } else if id != text && same_text == 1 && !previous.contains(&id) && self.plan_entries.remove(&(session.to_owned(), text)) {
                    self.plan_entries.insert((session.to_owned(), name));
                }
            }
        }
        if self.plan_keys.get(session) != Some(&keys) {
            self.plan_keys.insert(session.to_owned(), keys);
        }
        if fresh {
            let settled = is_settled(entries);
            self.plan_folds.insert(session.to_owned(), (settled, settled));
            self.plan_entries.retain(|(s, _)| s != session);
            log::debug!("[chat] a new plan arrived: {} entries, open {}", entries.len(), !settled);
        }
        fresh
    }
}

/// `isSettledStatus`.
fn settled(status: Option<&str>) -> bool {
    matches!(status, Some("completed" | "cancelled"))
}

/// `isSettledPlan`.
pub fn is_settled(entries: &[PlanEntry]) -> bool {
    !entries.is_empty() && entries.iter().all(|e| settled(e.text("status")))
}

/// `getPlanDetail`: `detail`, else `_meta.detail`, when not blank.
fn detail(entry: &PlanEntry) -> Option<&str> {
    let blank = |s: &&str| !s.trim().is_empty();
    entry.text("detail").filter(blank).or_else(|| entry.get("_meta").and_then(|m| m.get("detail")).and_then(Value::as_str).filter(blank))
}

/// `StatusIcon`, keyed by `key` and the status so a change pops the new mark in.
fn status_icon(t: &Tokens, status: Option<&str>, key: &str, still: bool) -> El {
    let c = &t.colors;
    let mark = match status {
        Some("completed") => icon(&i::CHECK_CIRCLE2, 13.0).color(c.success).a11y_hidden(),
        Some("in_progress") => loader(13.0, c.muted_foreground, still),
        _ => icon(&i::CIRCLE, 13.0).color(c.muted_foreground).a11y_hidden(),
    };
    let wrap = row()
        .key(format!("{key}-status-{}", status.unwrap_or("pending")))
        .size(13.0, 13.0)
        .center()
        .a11y_hidden()
        // The sequence carries the entrance, the glyph's included (its default fade would
        // stack on it); the old mark leaves at once.
        .transition(Transition::none())
        .child(mark.transition(Transition::none()));
    match status_pop(still) {
        Some(pop) => wrap.sequence(pop),
        None => wrap,
    }
}

fn priority_badge(t: &Tokens, priority: Option<&str>) -> El {
    let c = &t.colors;
    // Only High is tinted: agents mark most entries Medium, and a column of identical yellow
    // chips says nothing, so Medium and Low share the neutral chip and differ by word.
    let (label, fill, ink) = match priority {
        Some("high") => ("High", c.destructive.alpha(0.15), c.destructive),
        Some("medium") => ("Medium", c.secondary, c.muted_foreground),
        _ => ("Low", c.secondary, c.muted_foreground),
    };
    row().px(4.0).py(1.0).radius(4.0).fill(fill).child(text(label).font(TEXT_XS_MEDIUM).color(ink))
}

fn entry_label(t: &Tokens, e: &PlanEntry, key: &str, still: bool) -> Vec<El> {
    let c = &t.colors;
    let status = e.text("status");
    let done = status == Some("completed");
    let mut words = text(e.content().to_owned()).font(TEXT_XS).color(if done { c.muted_foreground } else { c.foreground }).wrap().min_w(0.0).grow(1.0);
    if done {
        words = words.strike(0, e.content().len(), Some(c.muted_foreground));
    }
    vec![status_icon(t, status, key, still), priority_badge(t, e.text("priority")), words]
}

/// The panel for `session`'s `entries`, folded when `collapsed`; `opened` says which entries
/// show their detail.
pub fn panel<S: 'static>(t: &'static Tokens, session: &str, entries: &[PlanEntry], collapsed: bool, opened: &dyn Fn(&str) -> bool, phone: bool, lenses: Lenses<S>) -> El {
    let c = &t.colors;
    let still = crate::base::shimmer_text::reduced_motion();
    let total = entries.len();
    let done = entries.iter().filter(|e| e.text("status") == Some("completed")).count();
    let running = entries.iter().filter(|e| e.text("status") == Some("in_progress")).count();
    let mut label = format!("Plan, {done} of {total} {}", if total == 1 { "task" } else { "tasks" });
    if running > 0 {
        label.push_str(&if running == 1 { ", task in progress".to_owned() } else { format!(", {running} tasks in progress") });
    }
    let ink = c.muted_foreground;
    let bold = TEXT_XS_SEMIBOLD;
    let mut bar = row()
        .key(format!("plan-toggle-{session}"))
        .role("button")
        .label(label)
        .expanded(!collapsed)
        .w_full()
        .min_h(if phone { 44.0 } else { 40.0 })
        .gap(6.0)
        .px(12.0)
        .py(8.0)
        .items_center()
        .hover(c.muted.alpha(0.3))
        // `transition-colors`: the hover keeps the quick colour timing under the card's spring.
        .motion(Spring::new((t.numbers.duration_quick / 1000.0).max(0.001), 0.0))
        .focusable(true)
        .child(icon(&i::LIST_CHECKS, 12.0).color(ink))
        .child(text("Plan").font(bold).color(ink));
    if running > 0 {
        bar = bar.child(loader(12.0, ink, still).key(format!("plan-spinner-{session}")).ml(4.0));
    }
    let (toggled, finished) = (session.to_owned(), is_settled(entries));
    bar = bar
        .child(el().grow(1.0))
        .child(
            row()
                .child(text(done.to_string()).font(bold).color(ink))
                .child(text("/").font(bold).color(ink.alpha(0.4)))
                .child(text(total.to_string()).font(bold).color(ink)),
        )
        .child(chevron(t, !collapsed, 14.0, ink).key(format!("plan-chevron-{session}")))
        .on_press(move |s: &mut S, tx: &mut Tx| {
            glide(tx, t, collapsed, still);
            (lenses.reader_mut)(s).toggle_plan(&toggled, collapsed, finished);
        });
    let mut card = col()
        .key(format!("plan-{session}"))
        .role("region")
        .label("Execution plan")
        .w_full()
        .max_w(super::COLUMN_MAX_W)
        .radius(8.0)
        .clip_rounded(8.0)
        .border(1.0, c.border.alpha(0.5))
        .fill(c.card.alpha(0.3))
        // The card's height follows the body on the accordion's spring (`CollapseExpandMotion`).
        .motion(disclosure(t).enter)
        // The dock carries the entrance (`motion.div`); the card has none of its own.
        .transition(Transition::none())
        .child(bar);
    if !collapsed {
        let rows = entries.iter().zip(entry_ids(entries)).enumerate().map(|(n, (e, id))| {
            let key = format!("plan-item-{session}-{id}");
            let mut r = row().w_full().min_h(28.0).gap(6.0).px(6.0).py(2.0).items_center().radius(6.0).children(entry_label(t, e, &key, still));
            let (enter, delay) = entry_enter(n, still);
            let item = col().key(key.clone()).w_full().transition(enter).enter_delay(delay);
            let Some(more) = detail(e) else { return item.child(r) };
            let open = opened(&id);
            let session = session.to_owned();
            r = r
                .key(format!("plan-entry-{n}"))
                .role("button")
                .expanded(open)
                .focusable(true)
                .child(chevron(t, open, 14.0, c.muted_foreground).key(format!("{key}-chevron")))
                .on_press(move |s: &mut S, tx: &mut Tx| {
                    glide(tx, t, !open, still);
                    (lenses.reader_mut)(s).toggle_plan_entry(&session, &id);
                });
            let mut item = item.child(r);
            if open {
                item = item.child(
                    text(more.to_owned())
                        .font(TEXT_XS)
                        .color(c.muted_foreground)
                        .wrap()
                        .pl(32.0)
                        .pr(8.0)
                        .pb(4.0)
                        .key(format!("{key}-detail"))
                        .transition(body_transition(t, still)),
                );
            }
            item
        });
        card = card.child(
            col()
                .key(format!("plan-body-{session}"))
                .w_full()
                .max_h(240.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], c.border.alpha(0.4))
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .transition(body_transition(t, still))
                .child(col().w_full().px(8.0).pb(6.0).pt(2.0).children(rows.collect::<Vec<_>>()))
                .thin_bar(t),
        );
    }
    let dock = row()
        .key(format!("plan-dock-{session}"))
        .w_full()
        .justify_center()
        .px(if phone { 12.0 } else { 20.0 })
        .py(8.0)
        .transition(card_transition(still))
        .child(card);
    // Reduced motion: everything in the panel lands at once (`duration: 0`), wrappers included,
    // which would otherwise play the toolkit's default fade as they mount.
    if still { dock.instant_changes() } else { dock }
}

#[cfg(test)]
#[path = "plan_chevron_tests.rs"]
mod chevron_tests;
