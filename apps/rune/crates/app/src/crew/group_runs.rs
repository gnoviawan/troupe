//! What was said in a group, in a teammate's own chat. The group has it, and in Simple nothing
//! stands in two places: each run of group turns is one line that opens the group. A group that is
//! gone folds nothing, because the chat is then the only copy.

use std::collections::BTreeMap;

use model::acp::types::{ChatMessage, Role};
use model::crew_groups::CrewGroupView;
use model::crew_posts;
use rune::{El, col};
use serde_json::Value;
use theme::icons as i;

use super::transcript_hand_offs::HandedOff;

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
pub(super) fn runs<'a>(handed: &HandedOff<'a>, shown: &[&ChatMessage]) -> BTreeMap<usize, Run<'a>> {
    let mut out: BTreeMap<usize, Run<'a>> = BTreeMap::new();
    let mut open: Option<usize> = None;
    let mut answered = false;
    for (n, message) in shown.iter().enumerate() {
        if message.role == Role::User {
            let words = words(message);
            if open.is_none() || crew_posts::notice(&message.id, &words).is_none() {
                let group = crew_posts::read(&message.id, &words).and_then(|post| handed.in_group(&post, &message.id));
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

/// "Shop team · 4 answers · 21 December".
pub(super) fn line(handed: &HandedOff<'_>, id: &str, run: &Run<'_>) -> El {
    let answers = match run.answers {
        0 => None,
        1 => Some("1 answer".to_owned()),
        n => Some(format!("{n} answers")),
    };
    let when = super::local_time::said_on(run.at as i64, crate::ids::now_ms() as i64);
    let words: Vec<String> = std::iter::once(run.group.name.clone()).chain(answers).chain([when]).collect();
    col()
        .key(format!("crew-group-run-{id}"))
        .w_full()
        .child(handed.line(id, &i::USERS, words.join(" · "), Some(run.group)))
}

fn says_something(message: &ChatMessage) -> bool {
    let empty = |block: &Value| block.get("text").and_then(Value::as_str).is_some_and(|text| text.trim().is_empty());
    message.blocks.iter().any(|block| !empty(block))
}

/// The text of a message, without its pictures and files.
pub(super) fn words(message: &ChatMessage) -> String {
    let texts = message.blocks.iter().filter_map(|b| b.get("text").and_then(Value::as_str));
    texts.collect::<Vec<_>>().join("\n")
}
