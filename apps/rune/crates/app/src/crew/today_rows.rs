//! The chats and the jobs of the crew on Today, by who they belong to: who needs the user, and who
//! works on what. A chat's own title is never shown, because a teammate's chat has none worth
//! reading.

use model::crew::{CrewMemberView, TodayRow};
use model::crew_routines::RunStatus;
use model::crew_works::count;
use model::crew_works_told::{Stand, wants};
use rune::{El, Span, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::crew_face::Motion;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::routine_parts::time;
use super::routines::RunsOf;
use super::works_today::{self, Job};
use super::{local_time, member_view, today, today_routines};
use crate::State;

/// What a press on a row opens.
#[derive(Clone)]
enum Go {
    Chat(String),
    /// A job, at its card.
    Job(String),
}

impl Go {
    fn run(&self, s: &mut State) {
        match self {
            Go::Chat(id) => {
                s.open_chat_in_place(id);
            }
            Go::Job(id) => s.open_job(id),
        }
    }

    /// What the keys of the row end with.
    fn slug(&self) -> String {
        match self {
            Go::Chat(id) => id.clone(),
            Go::Job(id) => format!("job-{id}"),
        }
    }
}

/// A row of "Needs you" or "Working now".
struct Entry<'a> {
    member: &'a CrewMemberView,
    group: Option<&'a str>,
    /// What stands after the teammate's name.
    words: String,
    /// The question itself, when this device has it, or why a job stands still.
    under: Option<String>,
    /// What stands at the end, as it shows and as it is read out: since when, or how far.
    end: Option<(String, String)>,
    go: Go,
}

impl<'a> Entry<'a> {
    fn of_chat(s: &'a State, chat: &TodayRow<'a>, words: String) -> Self {
        let group = chat.chat.group.and_then(|id| s.group_named(id)).map(|group| group.name.as_str());
        Self { member: chat.chat.member, group, words, under: None, end: None, go: Go::Chat(chat.session_id.to_owned()) }
    }

    /// What a chat waits for.
    fn waits(s: &'a State, chat: &TodayRow<'a>) -> Self {
        let mut questions = s.session.chat.acp.pending_questions.values();
        let question = questions.find(|q| q.session_id == chat.session_id);
        let words = if question.is_some() { "has a question" } else { "needs your answer" };
        let under = question.and_then(|q| q.question.as_str()).map(|q| q.trim().to_owned()).filter(|q| !q.is_empty());
        Self { under, ..Self::of_chat(s, chat, words.to_owned()) }
    }

    /// What a teammate works on, as far as the host says it: a routine by its name.
    fn works(s: &'a State, chat: &TodayRow<'a>) -> Self {
        let runs = s.crew_ui.routines.runs(&RunsOf::Today).map_or(&[][..], |runs| runs.rows.as_slice());
        let run = runs
            .iter()
            .filter(|_| !s.crew.only_to_read(chat.session_id))
            .find(|run| run.status == RunStatus::Running && run.whose.member() == Some(chat.chat.member.id.as_str()));
        match run.filter(|run| !run.routine_name.trim().is_empty()) {
            Some(run) => {
                let since = local_time::clock(run.started_at);
                let said = format!("since {since}");
                Self { end: Some((since, said)), ..Self::of_chat(s, chat, format!("is working on “{}”", run.routine_name.trim())) }
            }
            None => Self::of_chat(s, chat, super::apart::works_words(s, chat.session_id).to_owned()),
        }
    }

    /// A job that stands still, or one at work. How far it is stands at the end, so that a long
    /// title cannot cut it off.
    fn job(s: &State, job: &Job<'a>) -> Self {
        let needs = job.stand == Stand::NeedsYou;
        let lead = if needs { wants(job.work) } else { "is working on" };
        Self {
            member: job.member,
            group: job.group.map(|group| group.name.as_str()),
            words: format!("{lead} “{}”", job.work.goal.trim()),
            under: needs.then(|| job.line(s)),
            end: count(job.work).filter(|_| !needs).map(|count| (count.clone(), count)),
            go: Go::Job(job.work.id.clone()),
        }
    }

    fn said(&self) -> String {
        let place = self.group.map(|group| format!(" in {group}")).unwrap_or_default();
        format!("{} {}{place}", self.member.name, self.words)
    }

    /// The name in bold, then what they do and in which group.
    fn text(&self, t: &Tokens, phone: bool) -> El {
        let c = &t.colors;
        let line = text(self.said())
            .spans(vec![Span::new(0, self.member.name.len()).weight(500.0)])
            .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
            .color(c.foreground)
            .wrap()
            // The group stands after the title, and two lines of a phone end before it.
            .max_lines(if phone { 3 } else { 2 });
        let under = self.under.clone().map(|under| {
            text(under)
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
                .color(c.muted_foreground)
                .wrap()
                .max_lines(2)
        });
        col().key("words").grow(1.0).min_w(0.0).child(line).children(under)
    }

    fn row(&self, s: &State, t: &Tokens, motion: Motion, phone: bool) -> El {
        row()
            .key(format!("crew-today-row-{}", self.go.slug()))
            .min_h(if phone { 52.0 } else { 36.0 })
            .py(4.0)
            .gap(if phone { 12.0 } else { 10.0 })
            .items_center()
            .child(member_view::avatar(s, self.member, if phone { 32.0 } else { 24.0 }, motion))
            .child(self.text(t, phone))
    }

    /// `out` pressed as a whole. Its hover fill stands 8 px outside the text, so the text is in line
    /// with everything else on the page.
    fn pressable(&self, t: &Tokens, out: El, label: String) -> El {
        let c = &t.colors;
        let go = self.go.clone();
        out.role("button")
            .label(label)
            .mx(-8.0)
            .px(8.0)
            .radius(8.0)
            .hover(c.row_hover)
            .press(c.row_hover)
            .focusable(true)
            .focus_ring(2.0, 0.0, c.focus_ring)
            .on_press(move |s: &mut State| go.run(s))
    }

    fn needs_you(&self, s: &State, t: &'static Tokens, phone: bool) -> El {
        let out = self.row(s, t, Motion::Still, phone);
        if phone {
            let chevron = icon(&i::CHEVRON_RIGHT, 16.0).color(t.colors.muted_foreground).a11y_hidden();
            return self.pressable(t, out.child(chevron), self.said());
        }
        // A job is answered on its card, not here.
        let (word, label) = match &self.go {
            Go::Chat(_) => ("Answer", format!("Answer {}", self.member.name)),
            Go::Job(_) => ("Look", format!("Look: {}", self.said())),
        };
        let go = self.go.clone();
        let button = Button::new(word)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .label(label)
            .key(format!("crew-today-answer-{}", self.go.slug()));
        // A finger on a desktop window needs the same room as on a phone.
        let button = if ui::pointer::coarse() { button.min_h(44.0) } else { button };
        out.role("group").label(self.said()).child(button.on_press(move |s: &mut State| go.run(s)))
    }

    fn works_now(&self, s: &State, t: &'static Tokens, phone: bool) -> El {
        let said = self.said();
        let label = self.end.as_ref().map_or_else(|| said.clone(), |(_, end)| format!("{said}, {end}"));
        let end = self.end.clone().map(|(end, _)| time(t, end, phone).shrink_by(0.0));
        let out = self.row(s, t, Motion::Ambient, phone).children(end);
        self.pressable(t, out, label)
    }
}

/// Everyone whose chat waits for something that is no request to approve, and the jobs that stand
/// still until the user answers.
pub(super) fn needs_you(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let chats = today::board(s).needs_you;
    let chats = chats.iter().map(|chat| Entry::waits(s, chat));
    let jobs = s.jobs().filter(|job| job.stand == Stand::NeedsYou);
    chats.chain(jobs.map(|job| Entry::job(s, &job))).map(|entry| entry.needs_you(s, t, phone)).collect()
}

/// "Working now", or None while nobody works.
pub(super) fn working(s: &State, t: &'static Tokens, phone: bool) -> Option<El> {
    let working = works_today::working(s);
    if working.len() == 0 {
        return None;
    }
    let block = today_routines::section(t, "crew-today-working-now", "Working now", working.len(), phone);
    let jobs = working.jobs.iter().map(|job| Entry::job(s, job));
    let entries = jobs.chain(working.chats.iter().map(|chat| Entry::works(s, chat)));
    Some(block.children(entries.map(|entry| entry.works_now(s, t, phone))))
}
