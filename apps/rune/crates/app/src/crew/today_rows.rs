//! The chats of the crew on Today, by who they belong to: who needs the user, and who works on
//! what. A chat's own title is never shown, because a teammate's chat has none worth reading.

use model::crew::{CrewMemberView, TodayRow, WorkspaceMode};
use model::crew_routines::RunStatus;
use rune::{El, Span, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::crew_face::Motion;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::routine_parts::time;
use super::routines::RunsOf;
use super::{local_time, member_view, today, today_routines};
use crate::State;

/// What stands after the teammate's name, and since when.
struct Doing {
    words: String,
    /// The question itself, when this device has it.
    asked: Option<String>,
    since: Option<i64>,
}

/// What a chat waits for.
fn waits(s: &State, chat: &TodayRow<'_>) -> Doing {
    let mut questions = s.session.chat.acp.pending_questions.values();
    let question = questions.find(|q| q.session_id == chat.session_id);
    let words = if question.is_some() { "has a question" } else { "needs your answer" };
    let asked = question.and_then(|q| q.question.as_str()).map(|q| q.trim().to_owned()).filter(|q| !q.is_empty());
    Doing { words: words.to_owned(), asked, since: None }
}

/// What a teammate works on, as far as the host says it: a routine by its name.
fn works(s: &State, chat: &TodayRow<'_>) -> Doing {
    let runs = s.crew_ui.routines.runs(&RunsOf::Today).map_or(&[][..], |runs| runs.rows.as_slice());
    let run = runs
        .iter()
        .filter(|_| chat.chat.group.is_none())
        .find(|run| run.status == RunStatus::Running && run.member_id == chat.chat.member.id);
    match run.filter(|run| !run.routine_name.trim().is_empty()) {
        Some(run) => Doing {
            words: format!("is working on {}", run.routine_name.trim()),
            asked: None,
            since: Some(run.started_at),
        },
        None => Doing { words: "is working".to_owned(), asked: None, since: None },
    }
}

/// Opens the chat where it is read: a group's own page, else the teammate's.
fn open(s: &mut State, member: &str, group: Option<&str>) {
    match group {
        Some(id) if s.crew.mode == WorkspaceMode::Code => s.open_group_from_code(id),
        Some(id) => s.open_crew_page(model::crew::CrewPage::Group { id: id.to_owned() }),
        None => s.open_member_here(member),
    }
}

/// The name in bold, then what they do and in which group.
fn words(s: &State, t: &Tokens, chat: &TodayRow<'_>, doing: &Doing, phone: bool) -> (String, El) {
    let c = &t.colors;
    let name = &chat.chat.member.name;
    let place = chat.chat.group.and_then(|id| s.group_named(id)).map(|group| format!(" in {}", group.name));
    let said = format!("{name} {}{}", doing.words, place.unwrap_or_default());
    let size = if phone { 15.0 } else { 14.0 };
    let line = text(said.clone())
        .spans(vec![Span::new(0, name.len()).weight(500.0)])
        .font(sans(size, 400.0, 20.0))
        .color(c.foreground)
        .wrap()
        .max_lines(2);
    let asked = doing.asked.clone().map(|asked| {
        text(asked)
            .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
            .color(c.muted_foreground)
            .wrap()
            .max_lines(2)
    });
    (said, col().key("words").grow(1.0).min_w(0.0).child(line).children(asked))
}

fn face(s: &State, m: &CrewMemberView, motion: Motion, phone: bool) -> El {
    member_view::avatar(s, m, if phone { 32.0 } else { 24.0 }, motion)
}

fn frame(phone: bool) -> El {
    row().min_h(if phone { 52.0 } else { 36.0 }).py(4.0).gap(if phone { 12.0 } else { 10.0 }).items_center()
}

/// A row pressed as a whole. Its hover fill stands 8 px outside the text, so the text is in line
/// with everything else on the page.
fn pressable(t: &Tokens, out: El, label: String, chat: &TodayRow<'_>) -> El {
    let c = &t.colors;
    let member = chat.chat.member.id.clone();
    let group = chat.chat.group.map(str::to_owned);
    out.role("button")
        .label(label)
        .mx(-8.0)
        .px(8.0)
        .radius(8.0)
        .hover(c.row_hover)
        .press(c.row_hover)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .on_press(move |s: &mut State| open(s, &member, group.as_deref()))
}

/// Everyone whose chat waits for something that is no request to approve.
pub(super) fn needs_you(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let rows = today::board(s).needs_you;
    rows.iter()
        .map(|chat| {
            let (said, words) = words(s, t, chat, &waits(s, chat), phone);
            let out = frame(phone)
                .key(format!("crew-today-row-{}", chat.session_id))
                .child(face(s, chat.chat.member, Motion::Still, phone))
                .child(words);
            if phone {
                let chevron = icon(&i::CHEVRON_RIGHT, 16.0).color(t.colors.muted_foreground).a11y_hidden();
                return pressable(t, out.child(chevron), said, chat);
            }
            let member = chat.chat.member.id.clone();
            let group = chat.chat.group.map(str::to_owned);
            let answer = Button::new("Answer")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .label(format!("Answer {}", chat.chat.member.name))
                .key(format!("crew-today-answer-{}", chat.session_id));
            // A finger on a desktop window needs the same room as on a phone.
            let answer = if ui::pointer::coarse() { answer.min_h(44.0) } else { answer };
            out.role("group").label(said).child(answer.on_press(move |s: &mut State| open(s, &member, group.as_deref())))
        })
        .collect()
}

/// "Working now", or None while nobody works.
pub(super) fn working(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let rows = today::board(s).working;
    if rows.is_empty() {
        return None;
    }
    let block = today_routines::section(t, "crew-today-working-now", "Working now", rows.len(), phone);
    Some(block.children(rows.iter().map(|chat| {
        let doing = works(s, chat);
        let since = doing.since.map(local_time::clock);
        let (said, words) = words(s, t, chat, &doing, phone);
        let label = since.as_ref().map_or_else(|| said.clone(), |at| format!("{said}, since {at}"));
        let out = frame(phone)
            .key(format!("crew-today-row-{}", chat.session_id))
            .child(face(s, chat.chat.member, Motion::Ambient, phone))
            .child(words)
            .children(since.map(|at| time(t, at, phone)));
        pressable(t, out, label, chat)
    })))
}
