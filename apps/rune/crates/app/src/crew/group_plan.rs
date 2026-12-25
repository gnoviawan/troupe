//! What a member handed to others: Simple's plan card, whose rows open, and Detailed's work rows
//! with the member's own tool calls before them.

use model::crew_room_words as words;
use model::crew_rooms::{Step, Turn, TurnState};
use rune::{El, col, el, icon, row, text};
use serde_json::json;
use theme::icons as i;
use ui::ButtonVariant;
use ui::base::diff_stat_counts::tabular;

use super::group_transcript::Page;
use super::rooms::Act;
use super::routine_parts::FADE;
use crate::State;

/// A row per hand-off, or None for a turn that asked nobody.
pub(super) fn card(p: &Page, turn: &Turn) -> Option<El> {
    plan(p, &format!("crew-group-plan-{}", turn.id), &turn.member_name, p.reading.plan(&turn.id))
}

/// The card with what `who` handed to others.
pub(super) fn plan<'a>(p: &Page, key: &str, who: &str, rows: impl Iterator<Item = &'a Turn>) -> Option<El> {
    let c = &p.t.colors;
    let mut rows = rows.peekable();
    rows.peek()?;
    let mut out = col()
        .key(key.to_owned())
        .role("list")
        .label(format!("What {who} asked for"))
        .w_full()
        .radius(10.0)
        .fill(c.card)
        .border(1.0, c.border);
    for (n, asked) in rows.enumerate() {
        let line = plan_row(p, asked);
        out = out.child(if n == 0 { line } else { line.border_sides([1.0, 0.0, 0.0, 0.0], c.border) });
    }
    Some(out)
}

fn plan_row(p: &Page, asked: &Turn) -> El {
    let c = &p.t.colors;
    let open = p.room.open_rows.contains(&asked.id);
    let title = words::title(asked);
    let (state, _) = progress(p, asked);
    let line = opens(p, asked, open)
        .label(format!("{}: {title}, {state}", asked.member_name))
        .w_full()
        .min_h(if p.phone { 44.0 } else { 40.0 })
        .px(12.0)
        .py(5.0)
        .gap(10.0)
        .items_center()
        .radius(9.0)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .child(p.face(&asked.member_id, &asked.member_name, 20.0).key("face"))
        .child(text(title).font(p.body(400.0)).color(c.foreground).single_line().truncate_fade_width(FADE).shrink().min_w(0.0))
        .child(row().pl(12.0).child(word(p, asked)));
    col().key(format!("crew-group-asked-{}", asked.id)).role("listitem").w_full().child(line).children(open.then(|| opened(p, asked)))
}

/// A row that opens what was asked and what became of it.
fn opens(p: &Page, asked: &Turn, open: bool) -> El {
    let (group, id) = (p.group.id.clone(), asked.id.clone());
    row()
        .key(format!("crew-group-row-{}", asked.id))
        .role("button")
        .expanded(open)
        .focusable(true)
        .hover(p.t.colors.row_hover)
        .on_press(move |s: &mut State| s.crew_ui.rooms.group_mut(&group).toggle_row(&id))
}

/// What the mark before a row's word says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Needs,
    Busy,
    Done,
    None,
}

/// How a hand-off goes. One whose own turn is done still goes on while somebody it asked works.
fn progress(p: &Page, asked: &Turn) -> (String, Mark) {
    if p.s.turn_needs(asked) {
        return (words::state_word(asked, true).to_owned(), Mark::Needs);
    }
    if asked.state == TurnState::Done {
        let below = p.room.room.open_below(&asked.id);
        if let Some(turn) = below.iter().find(|turn| p.s.turn_needs(turn)) {
            return (words::below_words(asked, turn, true), Mark::Needs);
        }
        if let Some(turn) = below.first() {
            let mark = if turn.state == TurnState::Running { Mark::Busy } else { Mark::None };
            return (words::below_words(asked, turn, false), mark);
        }
    }
    let mark = match asked.state {
        TurnState::Done => Mark::Done,
        TurnState::Running => Mark::Busy,
        _ => Mark::None,
    };
    (words::state_word(asked, false).to_owned(), mark)
}

/// The word that ends a plan row: a dot when done, amber when it needs the person, a spinner
/// while it runs.
fn word(p: &Page, asked: &Turn) -> El {
    let c = &p.t.colors;
    let (state, mark) = progress(p, asked);
    let label = |ink: rune::Color, weight: f32| text(state.clone()).font(p.small(weight)).color(ink).single_line();
    if mark == Mark::Needs {
        return row()
            .key("word")
            .h(if p.phone { 24.0 } else { 18.0 })
            .px(if p.phone { 8.0 } else { 6.0 })
            .gap(4.0)
            .items_center()
            .radius(6.0)
            .fill(c.warning.alpha(0.10))
            .child(el().size(6.0, 6.0).radius(3.0).fill(c.warning))
            .child(label(c.warning, 500.0));
    }
    let mark = match mark {
        Mark::Done => Some(el().size(6.0, 6.0).radius(3.0).fill(c.success)),
        Mark::Busy => Some(spinner(p)),
        Mark::Needs | Mark::None => None,
    };
    let ink = if asked.state == TurnState::Failed { c.destructive } else { c.muted_foreground };
    row().key("word").gap(6.0).items_center().children(mark).child(label(ink, 400.0))
}

fn spinner(p: &Page) -> El {
    ui::Spinner::new().size(12.0).decorative().build(p.t.colors.muted_foreground, false)
}

/// Who asked and when, the words, the steps, and what can be done about it.
fn opened(p: &Page, asked: &Turn) -> El {
    let c = &p.t.colors;
    let age = model::crew_requests::age(asked.created_at.max(0) as u64, crate::ids::now_ms() as u64);
    let who = asked.from_member_name.as_deref().unwrap_or("Someone");
    let ask = asked.ask.as_deref().map(str::trim).filter(|ask| !ask.is_empty()).map(|ask| {
        text(ask.to_owned())
            .key("ask")
            .font(p.body(400.0))
            .color(c.foreground)
            .wrap()
            .w_full()
            .px(12.0)
            .py(10.0)
            .radius(8.0)
            .fill(c.muted)
    });
    let steps = p.room.steps(&asked.id);
    let steps = (!steps.is_empty()).then(|| {
        col()
            .key("steps")
            .w_full()
            .child(text("Steps").font(p.small(400.0)).color(c.muted_foreground).pb(4.0))
            .children(steps.iter().map(|step| step_row(p, step)).collect::<Vec<_>>())
    });
    let why = match asked.state {
        TurnState::Failed => Some(words::failure_words(asked)),
        TurnState::Queued => Some(words::waiting_words(asked)),
        _ => None,
    };
    let why = why.map(|why| text(why).key("why").font(p.body(400.0)).color(c.muted_foreground).wrap());
    let stop = (asked.open() && !p.locked)
        .then(|| super::group_turn::act(p, asked, Act::Stop, "Stop".to_owned(), ButtonVariant::Secondary));
    col()
        .key(format!("crew-group-opened-{}", asked.id))
        .w_full()
        .pl(42.0)
        .pr(12.0)
        .pb(12.0)
        .gap(10.0)
        .child(text(format!("Asked by {who} · {age}")).font(p.small(400.0)).color(c.muted_foreground))
        .children(ask)
        .children(steps)
        .children(why)
        .child(
            row()
                .key("acts")
                .w_full()
                .gap(8.0)
                .items_center()
                .flex_wrap()
                .children(stop)
                .children(super::group_turn::again(p, asked))
                .children(p.open_chat(asked)),
        )
}

/// Detailed's rows over a turn's words: its tool calls, then everything it asked of others.
pub(super) fn work(p: &Page, turn: &Turn) -> Option<El> {
    let mut rows: Vec<El> = p.room.steps(&turn.id).iter().map(|step| step_row(p, step)).collect();
    rows.extend(asked_rows(p, p.reading.asked(&turn.id)));
    (!rows.is_empty()).then(|| col().key("work").w_full().children(rows))
}

/// A work row per hand-off, with what the host turned down.
pub(super) fn asked_rows<'a>(p: &Page, asked: impl Iterator<Item = &'a Turn>) -> Vec<El> {
    let mut rows = Vec::new();
    for asked in asked {
        if asked.state == TurnState::Refused {
            let mark = icon(&i::BAN, 14.0).color(p.t.colors.muted_foreground);
            rows.push(work_row(p, &asked.id, mark, words::refused_words(asked), None));
            continue;
        }
        let open = p.room.open_rows.contains(&asked.id);
        let face = p.face(&asked.member_id, &asked.member_name, 16.0);
        let title = words::title(asked);
        let said = if p.own {
            format!("Asked {} · {title}", asked.member_name)
        } else {
            format!("Handed to {} · \"{title}\"", asked.member_name)
        };
        rows.push(opens(p, asked, open).label(said.clone()).w_full().radius(6.0).child(work_row(p, "line", face, said, Some(meta(p, asked)))));
        rows.extend(open.then(|| opened(p, asked)));
    }
    rows
}

/// "hand-off 1 of 3 · 41s", or how it goes while it has no end yet. In the asker's own chat the
/// answer counts, not the time it took.
fn meta(p: &Page, asked: &Turn) -> El {
    let (_, mark) = progress(p, asked);
    if matches!(mark, Mark::Needs | Mark::Busy) || !p.room.room.open_below(&asked.id).is_empty() {
        return word(p, asked);
    }
    let ended = match asked.state {
        TurnState::Done if p.own => Some("answered".to_owned()),
        TurnState::Done => asked.took_ms().map(words::duration),
        _ => Some(words::state_word(asked, false).to_lowercase()),
    };
    quiet(p, words::hop_words(asked).into_iter().chain(ended).collect::<Vec<_>>().join(" · "))
}

fn quiet(p: &Page, words: String) -> El {
    text(words).font(tabular(p.small(400.0))).color(p.t.colors.muted_foreground).single_line()
}

fn step_row(p: &Page, step: &Step) -> El {
    let tool = json!({"kind": step.kind, "title": step.title});
    let glyph = tool.as_object().map_or(&i::WRENCH, ui::chat::tool_call::glyph);
    let mark = icon(glyph, 14.0).color(p.t.colors.muted_foreground);
    let title = if step.title.trim().is_empty() { "Tool call".to_owned() } else { step.title.clone() };
    let end = if step.open() {
        Some(row().gap(6.0).items_center().child(spinner(p)).child(quiet(p, "running".to_owned())))
    } else if step.status == "failed" {
        Some(quiet(p, "failed".to_owned()))
    } else {
        step.took_ms().map(|ms| quiet(p, words::duration(ms)))
    };
    work_row(p, &step.id, mark, title, end)
}

fn work_row(p: &Page, key: &str, mark: El, words: String, end: Option<El>) -> El {
    row()
        .key(format!("work-{key}"))
        .w_full()
        .min_h(if p.phone { 32.0 } else { 28.0 })
        .gap(8.0)
        .items_center()
        .child(row().w(16.0).justify_center().child(mark).a11y_hidden())
        .child(
            text(words)
                .font(p.small(400.0))
                .color(p.t.colors.secondary_foreground)
                .single_line()
                .truncate_fade_width(FADE)
                .grow(1.0)
                .min_w(0.0),
        )
        .children(end)
}
