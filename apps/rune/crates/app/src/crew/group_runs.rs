//! What was said in a group, in a teammate's own chat. The group has it, and in Simple nothing
//! stands in two places: each run of group turns is one line that opens the group. A group that is
//! gone folds nothing, because the chat is then the only copy. Code draws the chat with its own
//! transcript, which has no Detailed, so there the runs are always folded ([`folds`]).

use std::collections::BTreeMap;
use std::rc::Rc;

use model::acp::types::{ChatMessage, Role};
use model::crew_groups::CrewGroupView;
use model::crew_posts;
use rune::{El, col, el};
use serde_json::Value;
use theme::Tokens;
use theme::icons as i;
use ui::chat::folds::Folds;

use super::doing::{self, Doing};
use super::talk::Look;
use super::transcript_hand_offs::{Posts, open_line};
use crate::State;

/// Group turns one after the other, all in the same group.
pub(super) struct Run<'a> {
    pub group: &'a CrewGroupView,
    /// How many of the turns have an answer.
    pub answers: usize,
    /// When the last of it was said.
    pub at: f64,
    /// Its last message, by its place in the chat.
    pub last: usize,
}

/// The runs in a chat, by the place of their first message. A turn is the host's post and all that
/// comes until the next message on the person's side. A notice after a limit goes on with the turn
/// it interrupted. News from sub-agents ends the run: nobody says whose they are.
pub(super) fn runs<'a>(posts: Posts<'a>, shown: &[&ChatMessage]) -> BTreeMap<usize, Run<'a>> {
    let mut out: BTreeMap<usize, Run<'a>> = BTreeMap::new();
    let mut open: Option<usize> = None;
    let mut answered = false;
    for (n, message) in shown.iter().enumerate() {
        if message.role == Role::User {
            let words = words(message);
            if open.is_none() || crew_posts::notice(&message.id, &words).is_none() {
                let group = crew_posts::read(&message.id, &words).and_then(|post| posts.in_group(&post, &message.id));
                let goes_on = open.filter(|first| group.is_some_and(|group| out[first].group.id == group.id));
                open = goes_on.or_else(|| {
                    out.insert(n, Run { group: group?, answers: 0, at: 0.0, last: n });
                    Some(n)
                });
                answered = false;
            }
        }
        let Some(run) = open.and_then(|first| out.get_mut(&first)) else { continue };
        run.last = n;
        run.at = message.timestamp;
        if message.role != Role::User && !answered && says_something(message) {
            run.answers += 1;
            answered = true;
        }
    }
    out
}

/// "Shop team · 4 answers · 21 December", without the date when `day_is_said`.
fn summary(run: &Run<'_>, day_is_said: bool) -> String {
    let answers = match run.answers {
        0 => None,
        1 => Some("1 answer".to_owned()),
        n => Some(format!("{n} answers")),
    };
    let when = (!day_is_said).then(|| super::local_time::said_on(run.at as i64, crate::ids::now_ms() as i64));
    let words: Vec<String> = std::iter::once(run.group.name.clone()).chain(answers).chain(when).collect();
    words.join(" · ")
}

/// The one line of a run, which begins with the message `id`. `day_is_said` is whether the line of
/// the day over it says already when that was.
pub(super) fn line(look: Look, id: &str, run: &Run<'_>, day_is_said: bool) -> El {
    drawn(look, id, summary(run, day_is_said), (run.group.id.as_str(), run.group.name.as_str()))
}

fn drawn(look: Look, id: &str, words: String, group: (&str, &str)) -> El {
    col().key(format!("crew-group-run-{id}")).w_full().child(open_line(look, id, &i::USERS, words, Some(group)))
}

/// The runs of a teammate's own chat, for the transcript Code draws. None where nothing can open the
/// group, such as in a window of the chat alone: the chat shows all of it there.
pub(super) fn folds(s: &State, session: &str) -> Option<Folds<State>> {
    let member = s.crew_home_member(session)?;
    if s.route != crate::Route::Workspace || !(s.in_crew() || s.crew.code_rail_visible()) {
        return None;
    }
    let messages = s.session.chat.acp.messages.get(session)?;
    let shown: Vec<&ChatMessage> = messages.iter().filter(|m| model::crew::simple_message(&m.role)).collect();
    let runs = runs(Posts::of(s, member), &shown);
    if runs.is_empty() {
        return None;
    }
    let ids: Vec<Vec<String>> = runs.iter().map(|(first, run)| asked(&shown[*first..=run.last])).collect();
    let lines: BTreeMap<String, (String, String, String)> =
        runs.iter().map(|(first, run)| (shown[*first].id.clone(), (summary(run, false), run.group.id.clone(), run.group.name.clone()))).collect();
    let (chat, name) = (session.to_owned(), member.name.clone());
    let line = move |s: &State, t: &'static Tokens, id: &str, active: bool, phone: bool| {
        let Some((words, group, group_name)) = lines.get(id) else { return el() };
        let look = Look::new(t, phone);
        // The work itself is in the group: here only that it goes on, as in Crew.
        let works = active.then(|| {
            let since = doing::in_chat(s, &chat, None).and_then(|now| now.since);
            doing::line(look, format!("crew-working-{chat}"), &name, &Doing { what: format!("working in {group_name}"), since })
        });
        let line = drawn(look, id, words.clone(), (group.as_str(), group_name.as_str()));
        // A phone's line has its space in its height.
        col().w_full().py(if phone { 0.0 } else { 8.0 }).gap(8.0).child(line).children(works)
    };
    Some(Folds { runs: Rc::new(ids), quiet: Rc::default(), line: Rc::new(line) })
}

/// The ids of a run's messages on the person's side.
pub(super) fn asked(run: &[&ChatMessage]) -> Vec<String> {
    run.iter().filter(|m| m.role == Role::User).map(|m| m.id.clone()).collect()
}

fn says_something(message: &ChatMessage) -> bool {
    let empty = |block: &Value| block.get("text").and_then(Value::as_str).is_some_and(|text| text.trim().is_empty());
    message.blocks.iter().any(|block| !empty(block)) && !model::crew_hearing::said(&words(message), false).passed.is_some()
}

/// Whether message `n` is in one of `runs`.
pub(super) fn hides(runs: &BTreeMap<usize, Run<'_>>, n: usize) -> bool {
    runs.range(..=n).next_back().is_some_and(|(_, run)| n <= run.last)
}

/// The text of a message, without its pictures and files.
pub(super) fn words(message: &ChatMessage) -> String {
    let texts = message.blocks.iter().filter_map(|b| b.get("text").and_then(Value::as_str));
    texts.collect::<Vec<_>>().join("\n")
}
