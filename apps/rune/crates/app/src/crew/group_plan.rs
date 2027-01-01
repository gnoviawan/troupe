//! What a member handed to others: Simple's plan card, whose rows open, and Detailed's work rows
//! with the member's own tool calls before them.

use model::crew_room_words as words;
use model::crew_rooms::{Step, Turn, TurnState};
use rune::{El, col, el, icon, row, text};
use serde_json::json;
use theme::icons as i;
use ui::ButtonVariant;

use super::group_transcript::Page;
use super::rooms::Act;
use super::talk::{self, Went};
use super::works_card::MARK;
use crate::State;

/// A row per hand-off, or None for a turn that asked nobody and for one whose job's card has them.
pub(super) fn card(p: &Page, turn: &Turn, foot: &mut Option<El>) -> Option<El> {
    if super::works_group::on_card(p, turn) {
        return None;
    }
    plan(p, &format!("crew-group-plan-{}", turn.id), &turn.member_name, p.reading.plan(&turn.id), foot)
}

/// The card with what `who` handed to others. A card takes the `foot`.
pub(super) fn plan<'a>(p: &Page, key: &str, who: &str, rows: impl Iterator<Item = &'a Turn>, foot: &mut Option<El>) -> Option<El> {
    let c = &p.t.colors;
    let rows: Vec<&Turn> = rows.collect();
    if rows.is_empty() {
        return None;
    }
    let out = col()
        .key(key.to_owned())
        .role("list")
        .label(format!("What {who} asked for"))
        .w_full()
        .radius(10.0)
        .fill(c.card)
        .border(1.0, c.border)
        .children(lined(p, plan_rows(p, &rows, false)));
    Some(out.children(foot.take().map(|foot| foot.px(12.0).py(6.0).border_sides([1.0, 0.0, 0.0, 0.0], c.border))))
}

/// A row per hand-off. `named` is for the card of a job: it says who does it where the title does
/// not, and stands in line with the parts above it.
pub(super) fn plan_rows(p: &Page, rows: &[&Turn], named: bool) -> Vec<El> {
    // The words stand under each other, in a column no wider than the widest of them.
    let column = rows.iter().map(|asked| word_width(p, asked)).fold(0.0, f32::max);
    rows.iter().map(|asked| plan_row(p, asked, column, named)).collect()
}

/// Rows of one card, with a line between them.
pub(super) fn lined(p: &Page, rows: Vec<El>) -> Vec<El> {
    let line = |(n, row): (usize, El)| if n == 0 { row } else { row.border_sides([1.0, 0.0, 0.0, 0.0], p.t.colors.border) };
    rows.into_iter().enumerate().map(line).collect()
}

/// Whether `name` stands in `title` as words of its own: "Mia" is not in "Miami".
fn is_named(title: &str, name: &str) -> bool {
    let goes_on = |next: Option<char>| next.is_some_and(char::is_alphanumeric);
    let alone = |at: usize| !goes_on(title[..at].chars().next_back()) && !goes_on(title[at + name.len()..].chars().next());
    name.is_empty() || title.match_indices(name).any(|(at, _)| alone(at))
}

fn plan_row(p: &Page, asked: &Turn, column: f32, named: bool) -> El {
    let c = &p.t.colors;
    let open = p.room.open_rows.contains(&asked.id);
    let title = words::title(asked);
    let shown = if named && !is_named(&title, &asked.member_name) { format!("{}: {title}", asked.member_name) } else { title.clone() };
    let state = progress(p, asked).words;
    let size = if p.phone { 24.0 } else { 20.0 };
    let face = p.face(&asked.member_id, &asked.member_name, size).key("face");
    let column = row().shrink_by(0.0).w(column).child(word(p, asked));
    let (face, column) = if named { (face.mx((MARK - size) / 2.0), column.justify_end()) } else { (face, column) };
    let took = took(p, asked).map(words::duration);
    let spoken = took.as_deref().map(|took| format!(", {took}")).unwrap_or_default();
    // Before the word and not in its column, so that no word moves when a time comes.
    let took = took.map(|took| time(p, took).key("took").shrink_by(0.0));
    let line = opens(p, asked, open)
        .label(format!("{}: {title}, {state}{spoken}", asked.member_name))
        .w_full()
        .min_h(if p.phone { 44.0 } else { 40.0 })
        .px(12.0)
        .py(5.0)
        .gap(10.0)
        .items_center()
        .radius(9.0)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .child(face)
        .child(text(shown).font(p.body(400.0)).color(c.foreground).wrap_anywhere().max_lines(2).grow(1.0).min_w(0.0))
        .children(took)
        .child(column);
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

/// How a hand-off goes.
struct Progress {
    /// All there is to say: "Raka is working".
    words: String,
    /// The one word for the column.
    word: &'static str,
    mark: Mark,
}

/// How a hand-off goes. One whose own turn is done still goes on while somebody it asked works.
fn progress(p: &Page, asked: &Turn) -> Progress {
    const NEEDS: &str = "Needs you";
    if p.s.turn_needs(asked) {
        return Progress { words: words::state_word(asked, true).to_owned(), word: NEEDS, mark: Mark::Needs };
    }
    if asked.state == TurnState::Done {
        let below = p.room.room.open_below(&asked.id);
        if let Some(turn) = below.iter().find(|turn| p.s.turn_needs(turn)) {
            return Progress { words: words::below_words(asked, turn, true), word: NEEDS, mark: Mark::Needs };
        }
        if let Some(turn) = below.first() {
            let mark = if turn.state == TurnState::Running { Mark::Busy } else { Mark::None };
            return Progress { words: words::below_words(asked, turn, false), word: words::state_word(turn, false), mark };
        }
    }
    let mark = match asked.state {
        TurnState::Done => Mark::Done,
        TurnState::Running => Mark::Busy,
        _ => Mark::None,
    };
    let word = words::state_word(asked, false);
    Progress { words: word.to_owned(), word, mark }
}

/// Whether nothing of a hand-off goes on any more, and all of it is done.
pub(super) fn is_done(p: &Page, asked: &Turn) -> bool {
    progress(p, asked).mark == Mark::Done
}

/// The side of the dot before a word, and the space at both sides of the amber word.
const DOT: f32 = 6.0;

/// How wide [`word`] is.
fn word_width(p: &Page, asked: &Turn) -> f32 {
    let Progress { word, mark, .. } = progress(p, asked);
    let (weight, beside) = match mark {
        Mark::Needs => (500.0, 3.0 * DOT + 4.0),
        Mark::Done => (400.0, DOT + 6.0),
        Mark::Busy => (400.0, talk::SPINNER + 6.0),
        Mark::None => (400.0, 0.0),
    };
    rune::text::advance(word, p.small(weight)).ceil() + beside
}

/// The word at the right of a row: a dot when done, amber when it needs the person, a spinner
/// while it runs.
fn word(p: &Page, asked: &Turn) -> El {
    let c = &p.t.colors;
    let Progress { word, mark, .. } = progress(p, asked);
    let label = |ink: rune::Color, weight: f32| text(word).font(p.small(weight)).color(ink).single_line();
    if mark == Mark::Needs {
        return row()
            .key("word")
            .h(if p.phone { 24.0 } else { 18.0 })
            .px(DOT)
            .gap(4.0)
            .items_center()
            .radius(6.0)
            .fill(c.warning.alpha(0.10))
            .child(el().size(DOT, DOT).radius(3.0).fill(c.warning))
            .child(label(c.warning, 500.0));
    }
    let mark = match mark {
        Mark::Done => Some(el().size(DOT, DOT).radius(3.0).fill(c.success)),
        Mark::Busy => Some(talk::spinner(p.look())),
        Mark::Needs | Mark::None => None,
    };
    let ink = if asked.state == TurnState::Failed { c.destructive } else { c.muted_foreground };
    row().key("word").gap(6.0).items_center().children(mark).child(label(ink, 400.0))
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
            .wrap_anywhere()
            .w_full()
            .px(12.0)
            .py(10.0)
            .radius(8.0)
            .fill(c.muted)
    });
    let steps = super::skill_steps::in_group(p, asked, |step| step_row(p, asked, step));
    let steps = (!steps.is_empty()).then(|| {
        col()
            .key("steps")
            .w_full()
            .child(text("Steps").font(p.small(400.0)).color(c.muted_foreground).pb(4.0))
            .children(steps)
    });
    let state = progress(p, asked);
    let why = match asked.state {
        TurnState::Failed => Some(p.s.failure_words(asked)),
        TurnState::Running if state.mark != Mark::Needs => Some(format!("{} is {}…", asked.member_name, super::group_turn::now(p, asked).what)),
        // Done, and somebody they asked is not.
        TurnState::Done if state.mark != Mark::Done => Some(format!("{}.", state.words)),
        _ => None,
    };
    let why = why.map(|why| text(why).key("why").font(p.body(400.0)).color(c.muted_foreground).wrap_anywhere());
    let why = why.or_else(|| (asked.state == TurnState::Queued).then(|| row().key("why").w_full().child(super::waiting_row::line(p, asked))));
    let stop = (asked.open() && !p.locked)
        .then(|| super::group_turn::act(p, asked, Act::Stop, "Stop".to_owned(), ButtonVariant::Secondary));
    let first = stop.or_else(|| super::group_turn::again(p, asked));
    let open = p.open_chat(asked).map(|open| if first.is_none() { talk::flush(open, p.phone) } else { open });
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
                .children(first)
                .children(open),
        )
}

/// Detailed's rows over a turn's words: its tool calls, then everything it asked of others that no
/// card has.
pub(super) fn work(p: &Page, turn: &Turn) -> Option<El> {
    let mut rows = super::skill_steps::in_group(p, turn, |step| step_row(p, turn, step));
    let on_card = super::works_group::on_card(p, turn);
    let asked = p.reading.asked(&turn.id).filter(|asked| !on_card || asked.state == TurnState::Refused);
    rows.extend(asked_rows(p, asked));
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
        let to = if p.own { format!("Asked {}", asked.member_name) } else { format!("Handed to {}", asked.member_name) };
        let label = format!("{to}: {title}, {}", progress(p, asked).words);
        // The job has a line of its own: beside the name a phone cut it at its first letter.
        let job = text(format!("“{title}”"))
            .font(p.small(400.0))
            .color(p.t.colors.muted_foreground)
            .wrap_anywhere()
            .max_lines(2)
            .pl(24.0)
            .pb(4.0);
        let line = col().w_full().child(work_row(p, "line", face, to, Some(outcome(p, asked)))).child(job);
        rows.push(opens(p, asked, open).label(label).w_full().radius(6.0).focus_ring(2.0, 0.0, p.t.colors.focus_ring).child(line));
        rows.extend(open.then(|| opened(p, asked)));
    }
    rows
}

/// How long a job took, once all of it is done. In the asker's own chat the answer counts, not the
/// time it took.
fn took(p: &Page, asked: &Turn) -> Option<i64> {
    asked.took_ms().filter(|_| !p.own && is_done(p, asked))
}

fn time(p: &Page, took: String) -> El {
    text(took).font(p.look().time()).color(p.t.colors.muted_foreground).single_line()
}

/// How long a job took once it is done, or how it goes.
fn outcome(p: &Page, asked: &Turn) -> El {
    if p.own && asked.took_ms().is_some() && is_done(p, asked) {
        return quiet(p, "Answered".to_owned());
    }
    took(p, asked).map_or_else(|| word(p, asked), |ms| time(p, words::duration(ms)))
}

fn quiet(p: &Page, words: String) -> El {
    text(words).font(p.small(400.0)).color(p.t.colors.muted_foreground).single_line()
}

/// What a step that runs does, in plain words.
pub(super) fn step_words(step: &Step) -> String {
    let tool = json!({"kind": step.kind, "title": step.title, "status": "in_progress"});
    tool.as_object().map(super::doing::call_words).unwrap_or_default()
}

fn step_row(p: &Page, turn: &Turn, step: &Step) -> El {
    let tool = json!({"kind": step.kind, "title": step.title});
    let known = tool.as_object();
    let went = if step.open() {
        Went::Working
    } else if step.status == "failed" {
        Went::Failed
    } else {
        Went::Done(step.took_ms())
    };
    let row = talk::Step {
        key: format!("work-{}", step.id),
        glyph: known.map_or(&i::WRENCH, ui::chat::tool_call::glyph),
        title: known.map(super::doing::step_title).unwrap_or_default(),
        went,
    };
    let member = p.member(&turn.member_id);
    let app = member.zip(known).and_then(|(member, tool)| super::app_notice::step_tile(p.s, p.look(), member, tool));
    talk::step_in_app(p.look(), row, app)
}

fn work_row(p: &Page, key: &str, mark: El, words: String, end: Option<El>) -> El {
    row()
        .key(format!("work-{key}"))
        .w_full()
        .min_h(if p.phone { 32.0 } else { 28.0 })
        .gap(8.0)
        .items_center()
        .child(row().w(16.0).justify_center().child(mark).a11y_hidden())
        .child(text(words).font(p.small(400.0)).color(p.t.colors.foreground).wrap_anywhere().max_lines(2).grow(1.0).min_w(0.0))
        .children(end)
}
