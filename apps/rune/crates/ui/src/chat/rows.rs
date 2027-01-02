//! One transcript row: the user's message, a turn's activity disclosure, or a visible reply.

use model::acp::types::ChatMessage;
use rune::{El, col, el, row, text};
use theme::icons as i;

use std::rc::Rc;

use super::attachments::Stands;
use super::crew_post::{self, hired, host_post, is_hired_marker};
use super::timeline::{Activity, Item, Row, RowKind, message_text, tool_id, turn_text};
use super::{Ctx, MessageSheet, message_key, sizes, tool_call, turn};
use crate::markdown::{self, Waits, classify};
use crate::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};
use crate::{BubbleAlign, BubbleVariant, IconActionButton, IconActionSize};

fn scan_message<S>(ctx: &Ctx<S>, message: &model::acp::types::ChatMessage) {
    if let Some(scan) = &ctx.hooks.link_scan {
        scan(&ctx.session, message, false);
    }
}

pub(super) fn build<S: 'static>(ctx: &Ctx<S>, s: &S, r: &Row, n: usize) -> El {
    let messages = ctx.messages(s);
    let last = n + 1 == ctx.rows.len();
    let mut left = noted(ctx, s, n);
    let body = match &r.kind {
        RowKind::User(i) => messages.get(*i).map(|m| {
            // A host wake is a timeline event, not the user's bubble (`ChatMessage`).
            if let Some(update) = model::acp::subagent_update::parse(&m.blocks) {
                return super::subagent_update::event(ctx, s, &m.id, &update, &message_text(m));
            }
            if let Some(words) = ctx.hooks.hired.as_ref().filter(|_| is_hired_marker(m)) {
                // A Retry puts the marker on record again, but they were hired once.
                let first = !messages[..*i].iter().any(is_hired_marker);
                return if first { hired(ctx.t, &m.id, words(m.timestamp), ctx.phone) } else { el() };
            }
            if ctx.hooks.folds.as_ref().is_some_and(|folds| folds.quiet.contains(&m.id)) {
                return el();
            }
            if let Some(post) = host_post(ctx, m, last) {
                return post;
            }
            scan_message(ctx, m);
            let steered = is_steered(m);
            let via = model::crew_via::of(m);
            let watched = super::watched::is_watched(ctx, s, &m.id);
            let quote = super::via::replied(ctx, s, m);
            let fork = super::fork::offered(ctx, s, *i, m);
            let inputs = ("user", stamp(ctx, s, *i), last, steered, via, (watched, fork), quote.as_ref().map(|quote| quote.1.clone()), Shown::of(ctx, s, &m.id));
            cached_row(ctx, &r.key, inputs, || user(ctx, s, m, last, steered, via, quote.map(|quote| quote.0), fork))
        }),
        RowKind::Reply { index, tail, turn } => messages.get(*index).map(|m| {
            scan_message(ctx, m);
            let streaming = m.streaming && last;
            let retry = (ctx.lenses.can_retry)(s, &ctx.session);
            let ends = *tail && !m.streaming;
            let tail = ends && !(last && ctx.hooks.end_open);
            // The tail's Copy takes the whole turn's text, so its version holds the turn's stamps.
            let turn_stamps: Vec<u64> = if tail { turn.iter().filter(|&&i| i < messages.len()).map(|&i| stamp(ctx, s, i)).collect() } else { Vec::new() };
            let beside = ctx.hooks.beside.as_ref().filter(|_| tail).map_or([None, None], |draw| draw(s, ctx.t, &m.id, last, ctx.phone));
            let inputs = ("reply", stamp(ctx, s, *index), streaming, tail, last, retry, turn_stamps, (beside.each_ref().map(Option::is_some), ctx.hooks.worker.clone(), Shown::of(ctx, s, &m.id)));
            let draw = |left: Option<El>| {
                if let Some(line) = crew_post::passed(ctx, m) { return line }
                let words = crew_post::words(ctx, m);
                let copy = turn_text(messages, turn).map_or_else(|| words.clone(), |text| crew_post::readable(ctx, text, false));
                let usage = model::acp::opencode_errors::TurnUsage::of_turn(turn.iter().filter_map(|&i| messages.get(i)));
                reply(ctx, s, m, &words, &copy, left, beside, streaming, tail, last, retry, usage)
            };
            // What the answer left behind stands close under its words, over its actions. It has
            // presses and states of its own, which the kept row knows nothing of.
            match left.take_if(|_| ends) {
                Some(left) => draw(Some(left)),
                None => cached_row(ctx, &r.key, inputs, || draw(None)),
            }
        }),
        RowKind::Activity(a) => Some(activity(ctx, s, &r.key, a)),
        RowKind::Fold { index, active } => messages
            .get(*index)
            .zip(ctx.hooks.folds.as_ref())
            .map(|(m, folds)| (folds.line)(s, ctx.t, &m.id, *active, ctx.phone)),
        RowKind::Switch(i) => ctx.switches(s).get(*i).map(|record| super::switch::separator(ctx, s, &r.key, record)),
        RowKind::Worktree => (ctx.lenses.worktree_card)(s, ctx.t, &ctx.session),
        RowKind::Trace(i) if super::timeline::is_followup_row(&r.key) => Some(super::timeline::followup_divider(ctx.t, ctx.phone, &r.key)),
        RowKind::Trace(i) => ctx.tools(s).get(*i).and_then(model::acp::tool_extras::parse).map(|trace| super::trace::row_of(ctx, s, &r.key, &trace)),
    };
    // Rows pad inside rather than gap: virtual rows measure each row's own box.
    let speaker = ctx.hooks.speaker.as_ref().filter(|_| answers_first(&ctx.rows, n, || (ctx.lenses.acp)(s).history_complete(&ctx.session)));
    let speaker = speaker.map(|speaker| speaker(s, ctx.t, answered(ctx, s, n), began_at(ctx, s, &r.kind), ctx.phone));
    let mut out = col()
        .w_full()
        .children(speaker.map(|speaker| row().key(format!("speaker-{}", r.key)).w_full().pt(sizes::ROW).child(speaker)))
        .child(body.unwrap_or_else(el))
        .children(left.map(|left| left.pt(4.0).pb(16.0)));
    // A row holding the source of a live excerpt note wears a quiet tint of its hue
    // (`useThreadNoteHighlights`): the saved excerpt reads as noted while it is on screen.
    if let Some(&color) = ctx.marks.get(&r.key) {
        let ink = super::user_chips::note_hue(ctx.t, color);
        out = out.radius(6.0).fill(ink.alpha(0.06));
    }
    let Some((flashed, color)) = (ctx.lenses.note_flash)(s, &ctx.session) else { return out };
    if flashed != r.key {
        return out;
    }
    // A message that a quote leads to is nobody's note: it has no colour and no line at its side.
    let Some(color) = color else { return out.child(el().pin(Some(-8.0), Some(0.0), Some(-8.0), Some(0.0)).radius(8.0).fill(ctx.t.colors.foreground.alpha(FLASH))) };
    let ink = super::user_chips::note_hue(ctx.t, color);
    out.radius(6.0).fill(ink.alpha(0.10)).border_sides([0.0, 0.0, 0.0, 2.0], ink)
}

/// Whether row `n` begins what the agent says after the user. The first row does only when
/// nothing older is still to load (`complete`).
fn answers_first(rows: &[Row], n: usize, complete: impl FnOnce() -> bool) -> bool {
    let talk = |r: &&Row| matches!(r.kind, RowKind::User(_) | RowKind::Activity(_) | RowKind::Reply { .. });
    rows.get(n).is_some_and(|r| talk(&r) && !matches!(r.kind, RowKind::User(_)))
        && rows[..n].iter().rev().find(talk).map_or_else(complete, |r| matches!(r.kind, RowKind::User(_)))
}

/// What the answer that ends with row `n` left behind. Input the agent took into its turn does not
/// end the answer.
fn noted<S>(ctx: &Ctx<S>, s: &S, n: usize) -> Option<El> {
    let draw = ctx.hooks.noted.as_ref()?;
    let messages = ctx.messages(s);
    let asks = |r: &Row| match r.kind {
        RowKind::User(index) => messages.get(index).filter(|m| !is_steered(m)),
        _ => None,
    };
    let answers = |r: &Row| matches!(r.kind, RowKind::Activity(_) | RowKind::Reply { .. });
    let more = ctx.rows[n + 1..].iter().find(|r| answers(r) || asks(r).is_some());
    if !answers(&ctx.rows[n]) || more.is_some_and(answers) {
        return None;
    }
    let asked = ctx.rows[..n].iter().rev().find_map(asks)?;
    draw(s, ctx.t, &asked.id, ctx.phone).map(|line| col().key(format!("noted-{}", ctx.rows[n].key)).w_full().child(line))
}

/// The id of the message on the user's side that row `n` answers.
fn answered<'a, S>(ctx: &Ctx<S>, s: &'a S, n: usize) -> Option<&'a str> {
    let mut before = ctx.rows.get(..n)?.iter().rev();
    let index = before.find_map(|r| if let RowKind::User(index) = r.kind { Some(index) } else { None })?;
    ctx.messages(s).get(index).map(|m| m.id.as_str())
}

/// The host time of a row's first message or tool call.
fn began_at<S>(ctx: &Ctx<S>, s: &S, kind: &RowKind) -> Option<f64> {
    let message = |index: usize| ctx.messages(s).get(index).map(|m| m.timestamp);
    match kind {
        RowKind::Reply { index, .. } => message(*index),
        RowKind::Activity(activity) => match activity.items.first()? {
            Item::Message(index) => message(*index),
            Item::Thoughts(run) => message(*run.first()?),
            Item::Tool(index) => ctx.tools(s).get(*index)?.get("timestamp")?.as_f64(),
            Item::Switch(_) => None,
        },
        _ => None,
    }
}

/// The stamp of message `index` of the chat ([`super::cache::message_stamp`]).
fn stamp<S>(ctx: &Ctx<S>, s: &S, index: usize) -> u64 {
    let state = (ctx.lenses.acp)(s);
    ctx.messages(s).get(index).map_or(0, |m| super::cache::message_stamp(state, &ctx.session, index, m))
}

/// What a message row reads besides its message and hooks: the theme, the phone shell, and
/// select-text mode with what its Save to Notes reads.
#[derive(Hash)]
struct Shown {
    tokens: usize,
    phone: bool,
    still: bool,
    selecting: bool,
    /// Select mode's Save to Notes, and whether it has a selection to save.
    save: Option<bool>,
}

impl Shown {
    fn of<S>(ctx: &Ctx<S>, s: &S, id: &str) -> Shown {
        let selecting = (ctx.lenses.reader)(s).selecting() == Some(id);
        let save = (ctx.phone && selecting && (ctx.lenses.keeps_notes)(s, &ctx.session)).then(|| (ctx.lenses.has_selection)(s, &ctx.session));
        Shown {
            tokens: markdown::probe::tokens_id(ctx.t),
            phone: ctx.phone,
            still: crate::base::shimmer_text::reduced_motion(),
            selecting,
            save,
        }
    }
}

/// A message row's body, built again only when `inputs` or a hook answer it showed changes.
/// Handlers inside capture the session, the message id and text the inputs cover, never the
/// row's place.
fn cached_row<S>(ctx: &Ctx<S>, key: &str, inputs: impl std::hash::Hash, build: impl FnOnce() -> El) -> El {
    let id = format!("chat-row-{}-{key}", ctx.session);
    markdown::probe::cached(id.clone(), id, inputs, &ctx.hooks, build)
}

/// `formatTurnDuration`.
pub fn duration(ms: f64) -> String {
    let total = ((ms / 1000.0).round() as u64).max(1);
    let (h, m, s) = (total / 3600, total % 3600 / 60, total % 60);
    if h > 0 {
        format!("{h}h {m}m {s}s")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

/// How much of the ink of words a message has under it for a moment, that somebody went to.
pub const FLASH: f32 = 0.07;

/// What a message row's second action does.
pub(super) enum Second {
    /// The user's message: Edit loads this text into the composer, and the press beside it forks the chat.
    Edit(String, Option<El>),
    /// A reply's tail: Retry sends the last user turn again.
    Retry,
    None,
}

/// `MessageActions`: Copy and what stands `beside` it, then Edit (the user's) or Retry (a reply) when the chat offers it,
/// and on the phone `⋯`, which opens the actions sheet. Hover reveals the row unless it is
/// pinned (the last message); the phone, which has no hover, always shows it with 44 px
/// targets (`touchSlots`).
#[allow(clippy::too_many_arguments)]
pub(super) fn actions<S: 'static>(ctx: &Ctx<S>, id: &str, text: String, beside: Option<El>, second: Second, pinned: bool, more: Option<MessageSheet>, after: Option<El>) -> El {
    let t = ctx.t;
    let size = if ctx.phone { IconActionSize::Default } else { IconActionSize::Sm };
    let user = matches!(second, Second::Edit(..));
    let mut buttons = vec![markdown::copy_button(t, size, &format!("copy:message:{}:{id}", ctx.session), text, &ctx.hooks, false)];
    buttons.extend(beside);
    let (lenses, session) = (ctx.lenses, ctx.session.clone());
    match second {
        Second::Edit(typed, fork) => {
            let edit = move |s: &mut S, tx: &mut rune::Tx| (lenses.edit_message)(s, &session, typed.clone(), tx);
            buttons.push(IconActionButton::new(&i::EDIT, "Edit").size(size).build(t).on_press(edit));
            buttons.extend(fork);
        }
        Second::Retry => buttons.push(
            IconActionButton::new(&i::ROTATE_CCW, "Retry")
                .size(size)
                .build(t)
                .on_press(move |s: &mut S| (lenses.retry)(s, &session)),
        ),
        Second::None => {}
    }
    if let Some(sheet) = more {
        let open = ctx.lenses.message_sheet;
        let session = ctx.session.clone();
        buttons.push(
            IconActionButton::new(&i::MORE_HORIZONTAL, "More actions")
                .size(size)
                .build(t)
                .key(format!("message-more-{}", sheet.message_id))
                .on_press(move |s: &mut S| open(s, &session, sheet.clone())),
        );
    }
    buttons.extend(after);
    // A 44 px slot centres its 14 px glyph 15 px in, so the phone row pulls in by that.
    let (gap, inset) = if ctx.phone { (0.0, -15.0) } else { (10.0, -4.0) };
    let mut bar = row().gap(gap).items_center().children(buttons);
    if user {
        bar = bar.justify_end().mr(inset);
    } else {
        bar = bar.ml(inset);
    }
    if pinned || ctx.phone { bar } else { bar.group_opacity(0.0, 1.0) }
}

/// The phone sheet of a message with actions, unless it is in select mode (the sheet is off
/// while selecting, as React disables its menu trigger).
fn phone_sheet<S>(ctx: &Ctx<S>, s: &S, sheet: MessageSheet) -> Option<MessageSheet> {
    (ctx.phone && (ctx.lenses.reader)(s).selecting() != Some(sheet.message_id.as_str())).then_some(sheet)
}

/// `message` with the phone's long press (a secondary press on touch) opening its sheet.
fn long_press<S: 'static>(ctx: &Ctx<S>, message: El, sheet: Option<MessageSheet>) -> El {
    let Some(sheet) = sheet else { return message };
    let open = ctx.lenses.message_sheet;
    let session = ctx.session.clone();
    message.on_secondary_press(move |s: &mut S, _at: rune::PointerPress, _tx: &mut rune::Tx| open(s, &session, sheet.clone()))
}

/// `MessageSelectHint` under the message in select mode, while it still has actions
/// (`selecting = mobileActions && selectingRaw`: a reply that is no longer the settled turn
/// tail drops it).
fn select_hint<S: 'static>(ctx: &Ctx<S>, s: &S, id: &str, has_actions: bool) -> Option<El> {
    if !ctx.phone || !has_actions || (ctx.lenses.reader)(s).selecting() != Some(id) {
        return None;
    }
    let lenses = ctx.lenses;
    let save = (lenses.keeps_notes)(s, &ctx.session).then(|| {
        let enabled = (lenses.has_selection)(s, &ctx.session);
        (enabled, move |s: &mut S, tx: &mut rune::Tx| {
            if (lenses.save_selection)(s, tx) {
                (lenses.exit_select)(s);
            }
        })
    });
    Some(super::selection::select_hint(ctx.t, id, save, move |s: &mut S| (lenses.exit_select)(s)))
}

/// A message's attachments (`MediaBlocks`) keyed under its id, or None without any.
fn media<S: 'static>(ctx: &Ctx<S>, id: &str, blocks: &[serde_json::Value], stands: Stands) -> Option<El> {
    let items = model::chat_media::attachments(blocks);
    let from = super::picture::Pictures::of(&ctx.hooks, ctx.phone);
    super::attachments::media_blocks(ctx.t, &format!("media-{id}"), &items, from, stands)
}

/// The label over a steered user bubble (`ChatMessage`'s "Steered").
pub(crate) const STEERED_LABEL: &str = "Steered";

/// Whether a user message is input the agent took into its running turn.
pub(crate) fn is_steered(m: &model::acp::types::ChatMessage) -> bool {
    m.rest.get("steered").and_then(serde_json::Value::as_bool) == Some(true)
}

/// The user's turn: its attachments, then a tinted bubble at the end of the row,
/// `max-w-[85%]`, with its actions. `quote` is what it answers, over the words that were typed.
#[allow(clippy::too_many_arguments)]
fn user<S: 'static>(ctx: &Ctx<S>, s: &S, m: &ChatMessage, last: bool, steered: bool, via: Option<&'static str>, quote: Option<El>, fork: Option<bool>) -> El {
    let id = m.id.as_str();
    let whole = &message_text(m);
    // Edit keeps the raw token text, so the composer re-seeds with its chips inline.
    let words = if quote.is_some() { model::crew_via::split(whole).1 } else { whole.as_str() };
    let fork = fork.filter(|_| !words.is_empty()).and_then(|busy| super::fork::button(ctx, s, id, busy));
    let edit = if whole.is_empty() { Second::None } else { Second::Edit(whole.to_owned(), fork) };
    let copy = crate::composer::wire::copy_text(words);
    let drawn = super::user_chips::inline(ctx.t, words, &ctx.hooks);
    // A chip can say less than its words. What came from a phone is there to be read whole.
    let is_elsewhere = model::crew_via::is_elsewhere(m);
    let cuts = is_elsewhere && drawn.text != words;
    let super::user_chips::Inline { text: shown, spans, links, chips } = if cuts { super::user_chips::plain(words) } else { drawn };
    // The bubble's own text, its chips as their labels (`messageExcerpt` reads `innerText`).
    let excerpt = markdown::Rendered { text: shown.trim().to_owned(), is_code: false };
    let sheet = phone_sheet(ctx, s, MessageSheet {
        session: ctx.session.clone(),
        message_id: id.to_owned(),
        reply: false,
        text: copy.clone(),
        excerpt,
        edit: (!whole.is_empty()).then(|| whole.to_owned()),
        retry: false,
    });
    let bubble = crate::Bubble::new(shown).spans(spans).links(links).chips(chips).selectable(true);
    let bubble = if quote.is_some() { bubble.variant(BubbleVariant::Ghost) } else { bubble.variant(BubbleVariant::Muted).align(BubbleAlign::End) };
    let on_link = ctx.hooks.on_link.clone();
    let bubble = bubble.build_with_links(ctx.t, move |s: &mut S, url: &str, tx: &mut rune::Tx| {
        if tx.button() != rune::PointerButton::Middle {
            on_link(s, classify(url), tx);
        }
    });
    let mut content = col().key(message_key(id)).w_frac(sizes::WIDEST).items_end().gap(sizes::OVER_ACTIONS);
    if steered {
        // Sent into the running turn (`user_steer`), not as a new turn.
        content = content.child(
            text(STEERED_LABEL).key(format!("steered-{id}")).font(TEXT_XS).color(ctx.t.colors.muted_foreground).px(4.0),
        );
    }
    content = content.children(media(ctx, id, &m.blocks, Stands::Own));
    if !whole.is_empty() {
        let said = match quote {
            Some(quote) => super::via::answers(ctx.t, quote, (!words.is_empty()).then_some(bubble)),
            None => is_elsewhere.then(|| super::via::quote(ctx.t, words)).flatten().unwrap_or(bubble),
        };
        content = content.child(super::watched::words(ctx, s, id, said));
    }
    let bar = actions(ctx, id, copy, None, edit, last, sheet.clone(), None);
    let content = content.child(match via {
        Some(via) => super::via::beside(ctx.t, ctx.phone, bar, via),
        None => bar,
    });
    let mut out = col().w_full().py(sizes::ROW).items_end().hover_group().child(long_press(ctx, content, sheet));
    if let Some(hint) = select_hint(ctx, s, id, true) {
        out = out.child(hint);
    }
    out
}

/// A visible reply: its prose in a ghost bubble, then the turn's actions on its tail, shown
/// at rest only on the last row. `left` is what the answer left behind, `beside` the press beside Copy and the one at the end.
#[allow(clippy::too_many_arguments)]
fn reply<S: 'static>(ctx: &Ctx<S>, s: &S, m: &model::acp::types::ChatMessage, words: &str, copy: &str, left: Option<El>, beside: [Option<El>; 2], streaming: bool, tail: bool, pinned: bool, retry: bool, usage: Option<model::acp::opencode_errors::TurnUsage>) -> El {
    let id = m.id.as_str();
    let prose = markdown::reply_prose(ctx.t, &format!("md-{id}"), words, streaming, &ctx.hooks.for_message(id));
    let mut content = col().key(message_key(id)).w_full().min_w(0.0).gap(sizes::OVER_ACTIONS).child(prose);
    if let Some(media) = media(ctx, id, &m.blocks, Stands::Reply) {
        content = content.child(media);
    }
    content = content.children(left.map(|left| left.pt(4.0)));
    // Only a settled turn tail has actions, on the phone too (`hasActions`).
    let sheet = tail
        .then(|| MessageSheet {
            session: ctx.session.clone(),
            message_id: id.to_owned(),
            reply: true,
            text: copy.to_owned(),
            excerpt: markdown::rendered_text(&markdown::display_source(words, false, &ctx.hooks)),
            edit: None,
            retry,
        })
        .and_then(|sheet| phone_sheet(ctx, s, sheet));
    if tail {
        let second = if retry { Second::Retry } else { Second::None };
        let [beside, end] = beside;
        let usage = usage.map(|usage| super::opencode_notice::usage(ctx.t, id, usage, ctx.phone));
        content = content.child(actions(ctx, id, copy.to_owned(), beside, second, pinned, sheet.clone(), usage).children(end));
    }
    let mut out = col().w_full().py(sizes::ROW).hover_group().child(long_press(ctx, content, sheet));
    if let Some(hint) = select_hint(ctx, s, id, tail) {
        out = out.child(hint);
    }
    out
}

/// A line of a turn that a press unfolds: its height, its font and its leading font.
pub(super) fn line_size(phone: bool) -> (f32, rune::TextStyle, rune::TextStyle) {
    if phone { (crate::pointer::TOUCH_TARGET, TEXT_TOUCH, TEXT_TOUCH_MEDIUM) } else { (28.0, TEXT_XS, TEXT_XS_MEDIUM) }
}

/// The work row of a turn that a crew member finished: "What Leo did · 2 steps · 12s".
fn did(name: &str, steps: usize, took: Option<String>) -> String {
    let steps = (steps > 0).then(|| format!("{steps} step{}", if steps == 1 { "" } else { "s" }));
    std::iter::once(format!("What {name} did")).chain(steps).chain(took).collect::<Vec<_>>().join(" · ")
}

/// `TurnActivity`: the chevron and "Worked for 12s" (or "Working…", or the live compaction or
/// retry line), and when open, the turn's steps: thought groups and tool call cards, narration
/// as prose. The reader can fold it while it runs; a press glides it open or shut.
fn activity<S: 'static>(ctx: &Ctx<S>, s: &S, key: &str, a: &Activity) -> El {
    let t = ctx.t;
    let c = &t.colors;
    let reader = (ctx.lenses.reader)(s);
    let open = reader.is_open(key, a);
    let still = crate::base::shimmer_text::reduced_motion();
    let status_line = a
        .active
        .then(|| (ctx.lenses.acp)(s).sessions.get(&ctx.session).and_then(|session| session.opencode_notice.as_ref()))
        .flatten()
        .and_then(|notice| notice.status_line(super::subagents::now_ms()));
    let tools = ctx.tools(s);
    let calls: Vec<&model::acp::types::Object> = a.items.iter().filter_map(|i| if let Item::Tool(n) = i { tools.get(*n) } else { None }).collect();
    let label = match (status_line, ctx.hooks.worker.as_deref()) {
        (Some(line), _) => line,
        (None, Some(name)) if a.active && ctx.hooks.worker_waits != Waits::Beside => format!("{name} {}", if ctx.hooks.worker_waits == Waits::InRow { "needs you" } else { "is working" }),
        (None, Some(name)) => did(name, calls.len(), a.duration_ms.map(duration)),
        (None, None) if a.active => "Working…".to_owned(),
        (None, None) => a.duration_ms.map_or_else(|| "Worked".to_owned(), |ms| format!("Worked for {}", duration(ms))),
    };
    let ink = if a.attention && !a.active { c.destructive } else { c.muted_foreground };
    let (height, font, strong) = line_size(ctx.phone);
    let mut header = row()
        .key(format!("activity-toggle-{key}"))
        .role("button")
        .label(label.clone())
        .w_full()
        .min_h(height)
        .gap(6.0)
        .items_center()
        .child(turn::chevron(open, 13.0, ink).key(format!("activity-chevron-{key}")))
        .child(super::thought::thinking_status(t, &label, a.active && ctx.hooks.worker_waits == Waits::No, strong, ink));
    if let Some((_, added, removed)) = tool_call::summarize(&calls, 0, tool_call::is_running).filter(|(_, a, r)| a + r > 0) {
        header = header.child(super::diff::stat(t, added, removed, false, font));
    }
    if a.attention && !a.active {
        header = header.child(text("· needs attention").font(font).color(ink));
    }
    let (reader_mut, row_key, toggled) = (ctx.lenses.reader_mut, key.to_owned(), a.clone());
    let header = header.on_press(move |s: &mut S, tx: &mut rune::Tx| {
        reader_mut(s).toggle(&row_key, &toggled);
        turn::glide(tx, crate::base::shimmer_text::reduced_motion());
    });
    // The phone's taller header reaches into the space around it, so a folded turn stays as long
    // as on the desktop; open, its last line needs that space.
    let (above, below) = match (ctx.phone, open) {
        (false, _) => (4.0, 4.0),
        (true, false) => (-4.0, -4.0),
        (true, true) => (-4.0, 0.0),
    };
    let mut frame = col().w_full().mt(above).mb(below).min_w(0.0).child(header);
    if open {
        let units = units(&a.items, |n| is_dispatch(tools, n), |calls| ctx.past(s).lists(calls));
        let body = col()
            .key(format!("activity-body-{key}"))
            .w_full()
            .min_w(0.0)
            .pl(if words_at_edge(ctx) { 0.0 } else { STEP_INSET })
            .pb(4.0)
            .gap(if ctx.phone { 0.0 } else { 4.0 })
            .transition(turn::fold_body(still))
            .children(steps(ctx, s, key, a, units, still));
        frame = frame.child(body);
    }
    frame
}

/// One place in a turn's steps (`layoutTurnSteps`).
#[derive(Debug, PartialEq)]
pub(super) enum Slot<'a> {
    /// A run of tool calls and thoughts, as one `WorkRunGroup`.
    Run(Vec<&'a Item>),
    /// Subagent dispatches launched between two narration messages, as one `SubagentGroup`.
    Group(Vec<usize>),
    /// Narration.
    Step(&'a Item),
}

pub(super) fn is_dispatch(tools: &[model::acp::types::Object], n: usize) -> bool {
    tools.get(n).is_some_and(|t| t.get("subagent").is_some_and(|v| !v.is_null()))
}

/// `layoutTurnSteps`: each contiguous run of thoughts and tool calls is one slot, so narration
/// between two runs keeps its seat. Subagents launched between two narration messages sit
/// outside the runs as one group at the first one's place; a tool call between them does not
/// split the group. `dispatch(n)` says whether tool `n` carries a subagent record.
pub(super) fn layout(items: &[Item], dispatch: impl Fn(usize) -> bool) -> Vec<Slot<'_>> {
    let mut out: Vec<Slot> = Vec::new();
    let (mut run, mut group): (Option<usize>, Option<usize>) = (None, None);
    for item in items {
        match item {
            Item::Tool(n) if dispatch(*n) => match group {
                Some(g) => {
                    if let Slot::Group(calls) = &mut out[g] {
                        calls.push(*n);
                    }
                }
                None => {
                    run = None;
                    group = Some(out.len());
                    out.push(Slot::Group(vec![*n]));
                }
            },
            Item::Tool(_) | Item::Thoughts(_) => match run {
                Some(r) => {
                    if let Slot::Run(members) = &mut out[r] {
                        members.push(item);
                    }
                }
                None => {
                    run = Some(out.len());
                    out.push(Slot::Run(vec![item]));
                }
            },
            Item::Message(_) | Item::Switch(_) => {
                (run, group) = (None, None);
                if matches!(item, Item::Message(_)) {
                    out.push(Slot::Step(item));
                }
            }
        }
    }
    out
}

/// The turn's steps as `TurnSteps` counts them: `layout`'s slots, with a run of thoughts alone
/// (which draws bare) split into its thoughts. A group of subagents is one step while the
/// transcript lists any of them (`listed`, [`super::past_agents`]); one whose rows are all in the
/// agents tray draws nothing, so "Show N earlier steps" does not count it.
pub(super) fn units(items: &[Item], dispatch: impl Fn(usize) -> bool, listed: impl Fn(&[usize]) -> bool) -> Vec<Slot<'_>> {
    let mut out = Vec::new();
    for slot in layout(items, dispatch) {
        match slot {
            Slot::Run(members) if !members.iter().any(|m| matches!(m, Item::Tool(_))) => {
                out.extend(members.into_iter().map(|m| Slot::Run(vec![m])));
            }
            Slot::Group(calls) if !listed(&calls) => {}
            slot => out.push(slot),
        }
    }
    out
}

/// How many of `count` steps the window hides, showing the newest `limit`.
pub(super) fn hidden_steps(count: usize, limit: usize) -> usize {
    count.saturating_sub(limit)
}

/// How far what a turn did stands in from its line.
const STEP_INSET: f32 = 16.0;

/// A crew member's chat has one edge for all its words, so an answer stays where it is when the turn
/// ends and it leaves the turn's body. Elsewhere all that a running turn says is a step of it.
fn words_at_edge<S>(ctx: &Ctx<S>) -> bool {
    ctx.hooks.worker.is_some()
}

/// The turn's steps (`TurnSteps`), in `layout`'s order: the newest `step_limit` of them under
/// "Show N earlier steps". Thoughts and subagent groups that arrived live rise in
/// (`RowReveal`); the rest mount in place.
fn steps<S: 'static>(ctx: &Ctx<S>, s: &S, key: &str, a: &Activity, units: Vec<Slot<'_>>, still: bool) -> Vec<El> {
    let last = a.items.last();
    let hidden = hidden_steps(units.len(), (ctx.lenses.reader)(s).step_limit(key));
    let mut out = Vec::with_capacity(units.len() - hidden + 1);
    let at_edge = words_at_edge(ctx);
    let inset = |body: El| if at_edge { col().w_full().min_w(0.0).pl(STEP_INSET).child(body) } else { body };
    if hidden > 0 {
        out.push(inset(show_earlier(ctx, key, hidden)));
    }
    let reader = (ctx.lenses.reader)(s);
    for slot in units.into_iter().skip(hidden) {
        let reveal = |id: &str, body: El| turn::row_reveal(format!("step-{key}-{id}"), reader.arrival(&ctx.session, id), still, body);
        out.push(match slot {
            Slot::Run(items) => {
                let live = a.active && items.last().copied() == last;
                inset(match items.as_slice() {
                    [Item::Thoughts(run)] => {
                        let id = ctx.messages(s).get(run[0]).map_or_else(String::new, |m| m.id.clone());
                        reveal(&id, work_run(ctx, s, &items, live))
                    }
                    _ => work_run(ctx, s, &items, live),
                })
            }
            Slot::Group(calls) => {
                let id = ctx.tools(s).get(calls[0]).map_or("", |t| tool_id(t));
                inset(reveal(id, super::past_agents::group(ctx, s, id, &calls, a.parent_turn)))
            }
            // The phone's lines stand apart by their own height; narration has none to spare.
            Slot::Step(item) if ctx.phone => step(ctx, s, item, a.active, false).py(2.0),
            Slot::Step(item) => step(ctx, s, item, a.active, false),
        });
    }
    out
}

/// `TurnSteps`' "Show N earlier steps" button: 50 more show.
fn show_earlier<S: 'static>(ctx: &Ctx<S>, key: &str, hidden: usize) -> El {
    let c = &ctx.t.colors;
    let label = turn::show_earlier_label(hidden);
    let (reader, turn_key) = (ctx.lenses.reader_mut, key.to_owned());
    let (height, font, _) = line_size(ctx.phone);
    row()
        .key(format!("activity-earlier-{key}"))
        .role("button")
        .label(label.clone())
        .w_full()
        .min_h(height)
        .items_center()
        .focusable(true)
        .hover_group()
        .child(text(label).font(font).color(c.muted_foreground).group_color(c.foreground).single_line())
        .on_press(move |s: &mut S| reader(s).show_earlier(&turn_key))
}

/// `WorkRunGroup`: the run's rollup ("Read 1 file, ran 2 commands" and `+N −M`), red when a
/// call failed, folded until pressed. A run of thoughts alone draws them bare.
fn work_run<S: 'static>(ctx: &Ctx<S>, s: &S, items: &[&Item], live: bool) -> El {
    let t = ctx.t;
    let c = &t.colors;
    let tools = ctx.tools(s);
    let calls: Vec<&model::acp::types::Object> = items.iter().filter_map(|i| if let Item::Tool(n) = i { tools.get(*n) } else { None }).collect();
    let thoughts = items.len() - calls.len();
    let commands = (ctx.lenses.acp)(s).sessions.get(&ctx.session).map(super::background::commands).unwrap_or_default();
    // A command left in the background runs on after its call completes.
    let running = |tool: &model::acp::types::Object| tool_call::is_running(tool) || commands.iter().any(|c| c.running && c.tool_call_id == tool_id(tool));
    let Some((label, added, removed)) = tool_call::summarize(&calls, thoughts, running).filter(|_| !calls.is_empty()) else {
        return col().w_full().children(steps_of(ctx, s, items, live));
    };
    let failed = calls.iter().any(|t| t.get("status").and_then(serde_json::Value::as_str) == Some("failed"));
    let key = &format!("run-{}", calls.first().map_or("", |t| tool_id(t)));
    let open = (ctx.lenses.reader)(s).is_tool_open(key);
    let ink = if failed { c.destructive } else { c.muted_foreground };
    let line = Fold { key, label, ink, open, live, stat: (added, removed) };
    fold(ctx, line, || {
        let still = crate::base::shimmer_text::reduced_motion();
        // `RowReveal` around each member: one that arrived live rises in.
        let reader = (ctx.lenses.reader)(s);
        let members = steps_of(ctx, s, items, live).into_iter().zip(items).enumerate();
        members
            .map(|(n, (body, item))| {
                let id = enter_id(ctx, s, item).unwrap_or_else(|| n.to_string());
                turn::row_reveal(format!("{key}-step-{id}"), reader.arrival(&ctx.session, &id), still, body)
            })
            .collect()
    })
}

/// A rollup line of a turn and what it folds.
pub(super) struct Fold<'a> {
    pub key: &'a str,
    pub label: String,
    pub ink: rune::Color,
    pub open: bool,
    /// The turn's running tail: the label shimmers.
    pub live: bool,
    /// The summed `+N −M`, shown when either counts.
    pub stat: (usize, usize),
}

/// The rollup: its chevron, label and diff stat in one button, with `members` under it while open.
pub(super) fn fold<S: 'static>(ctx: &Ctx<S>, line: Fold<'_>, members: impl FnOnce() -> Vec<El>) -> El {
    let t = ctx.t;
    let Fold { key, label, ink, open, live, stat: (added, removed) } = line;
    let (height, font, _) = line_size(ctx.phone);
    let mut trigger = row()
        .key(format!("{key}-toggle"))
        .role("button")
        .label(label.clone())
        .expanded(open)
        .w_full()
        .min_h(height)
        .gap(6.0)
        .items_center()
        .focusable(true)
        .press_on_return()
        .child(turn::chevron(open, 13.0, ink).key(format!("{key}-chevron")))
        .child(if live { crate::shimmer_text(t, label, font, false).min_w(0.0) } else { text(label).font(font).color(ink).single_line().truncate().min_w(0.0) });
    if added > 0 || removed > 0 {
        trigger = trigger.child(super::diff::stat(t, added, removed, false, font));
    }
    let (reader, toggled) = (ctx.lenses.reader_mut, key.to_owned());
    let trigger = trigger.on_press(move |s: &mut S, tx: &mut rune::Tx| {
        reader(s).toggle_tool(&toggled);
        turn::glide(tx, crate::base::shimmer_text::reduced_motion());
    });
    let mut frame = col().key(key.to_owned()).w_full().min_w(0.0).child(trigger);
    if open {
        let still = crate::base::shimmer_text::reduced_motion();
        frame = frame.child(col().key(format!("{key}-body")).w_full().min_w(0.0).pl(16.0).transition(turn::fold_body(still)).children(members()));
    }
    frame
}

/// The id `useEnterTracker` knows a turn item by: a message's or tool call's id, a thought
/// run's first message's id. None for an agent switch, or an index no longer in the session.
pub(super) fn enter_id<S: 'static>(ctx: &Ctx<S>, s: &S, item: &Item) -> Option<String> {
    item_id(ctx.messages(s), ctx.tools(s), item)
}

fn item_id(messages: &[model::acp::types::ChatMessage], tools: &[model::acp::types::Object], item: &Item) -> Option<String> {
    match item {
        Item::Message(i) => messages.get(*i).map(|m| m.id.clone()),
        Item::Thoughts(run) => run.first().and_then(|i| messages.get(*i)).map(|m| m.id.clone()),
        Item::Tool(i) => tools.get(*i).map(|t| tool_id(t).to_owned()),
        Item::Switch(_) => None,
    }
}

/// The timeline ids of `rows` in order, for `Reader::track_enter`: each row's message, or
/// each item of its turn.
pub(super) fn enter_ids_of(rows: &[Row], messages: &[model::acp::types::ChatMessage], tools: &[model::acp::types::Object]) -> Vec<String> {
    let mut out = Vec::new();
    for row in rows {
        match &row.kind {
            RowKind::User(i) | RowKind::Reply { index: i, .. } | RowKind::Fold { index: i, .. } => out.extend(messages.get(*i).map(|m| m.id.clone())),
            RowKind::Activity(a) => out.extend(a.items.iter().filter_map(|item| item_id(messages, tools, item))),
            RowKind::Switch(_) | RowKind::Worktree | RowKind::Trace(_) => {}
        }
    }
    out
}

/// A run's steps; only its last can be the turn's live tail.
fn steps_of<S: 'static>(ctx: &Ctx<S>, s: &S, items: &[&Item], live: bool) -> Vec<El> {
    let last = items.len().saturating_sub(1);
    items.iter().enumerate().map(|(n, i)| step(ctx, s, i, live, live && n == last)).collect()
}

/// One step of a turn; `live_tail` when it is the active turn's last.
fn step<S: 'static>(ctx: &Ctx<S>, s: &S, item: &Item, active: bool, live_tail: bool) -> El {
    let t = ctx.t;
    let (messages, tools) = (ctx.messages(s), ctx.tools(s));
    match item {
        Item::Thoughts(run) => super::thought::group(ctx, s, run, live_tail),
        Item::Tool(i) => {
            let Some(tool) = tools.get(*i) else { return el() };
            tool_card(ctx, s, tool)
        }
        Item::Message(i) => {
            let Some(m) = messages.get(*i) else { return el() };
            scan_message(ctx, m);
            markdown::prose(t, &format!("md-{}", m.id), &crew_post::words(ctx, m), active && m.streaming, &ctx.hooks.for_message(&m.id))
        }
        Item::Switch(_) => el(),
    }
}

/// `ToolCallCard` for `tool`, with the reader's open result and full diffs.
pub(super) fn tool_card<S: 'static>(ctx: &Ctx<S>, s: &S, tool: &model::acp::types::Object) -> El {
    let key = format!("tool-{}", tool_id(tool));
    let lenses = ctx.lenses;
    let reader = (lenses.reader)(s);
    let expanded = |n: usize| reader.is_diff_open(&format!("{key}-diff-{n}"));
    let (toggled, expand) = (key.clone(), key.clone());
    let session = ctx.session.clone();
    // A subagent panel's tool cards open files in the subagent's own checkout.
    let workspace = ctx.hooks.chat_media.as_ref().and_then(|m| m.workspace.clone());
    let actions = tool_call::Actions {
        toggle: Box::new(move |s: &mut S| (lenses.reader_mut)(s).toggle_tool(&toggled)),
        expand_diff: Rc::new(move |s: &mut S, n| (lenses.reader_mut)(s).open_diff(format!("{expand}-diff-{n}"))),
        open_file: Some(Rc::new(move |s: &mut S, path: String, line: Option<usize>| {
            (lenses.open_file)(s, &session, workspace.as_deref(), line.map_or_else(|| path.clone(), |l| format!("{path}:{l}")))
        })),
    };
    let now = super::subagents::now_ms();
    let status = tool.get("status").and_then(serde_json::Value::as_str);
    let settled_at = reader.tool_settled_at(&format!("{}/{key}", ctx.session), matches!(status, Some("completed" | "failed")), now);
    let started_at = tool.get("timestamp").and_then(serde_json::Value::as_f64);
    let duration_ms = settled_at.zip(started_at).map(|(end, start)| end - start);
    let id = tool_id(tool);
    let commands = (lenses.acp)(s).sessions.get(&ctx.session).map(super::background::commands).unwrap_or_default();
    let background = commands.iter().find(|c| c.tool_call_id == id);
    let mcp_server = super::tool_names::external_mcp_server(tool);
    let mcp_image = mcp_server.as_deref().and_then(|name| (ctx.hooks.mcp_icon)(name));
    let shown = tool_call::Shown {
        open: reader.is_tool_open(&key),
        expanded: &expanded,
        duration_ms,
        background,
        now,
        pictures: super::picture::Pictures::of(&ctx.hooks, ctx.phone),
        mcp_server,
        mcp_image,
        ring: reader.ring_of(&key, now),
    };
    tool_call::card_in(ctx.t, &key, tool, shown, actions, Some(&ctx.hooks))
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
