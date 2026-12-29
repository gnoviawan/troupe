//! "Followed a skill · Monthly invoices" among the steps of a turn. The host counts when a teammate
//! opens a skill, so it says which one: not every AI names its calls. The call itself is no second
//! row then.

use std::borrow::Cow;

use model::acp::types::{ChatMessage, Object, Role};
use model::crew_posts::turn_id;
use model::crew_rooms::{Step, Turn};
use rune::El;
use serde_json::{Value, json};
use theme::icons as i;
use troupe_protocol::ws::CrewSkillUse;
use ui::chat::timeline::tool_id;
use ui::chat::tool_names::troupe_tool_name;

use super::group_transcript::Page;
use super::remembered::{entry, steered};
use super::talk::{self, Look, Went};
use super::transcript::tool_at;
use crate::State;

/// The field of a step that has the name of a skill.
const FOLLOWED: &str = "crewSkill";

fn opens_skill(tool: &Object) -> bool {
    troupe_tool_name(tool).as_deref() == Some("crew_skill_read")
}

/// The skill whose use a step of [`in_chat`] is.
pub(super) fn followed(tool: &Object) -> Option<&str> {
    tool.get(FOLLOWED).and_then(Value::as_str)
}

fn step(id: &str, at: f64, used: &CrewSkillUse) -> Object {
    let step = json!({"toolCallId": id, "timestamp": at, "status": "completed", FOLLOWED: used.name});
    step.as_object().cloned().unwrap_or_default()
}

/// The steps of a chat, with the skills that were followed in the place of the calls that opened them.
pub(super) fn in_chat<'a>(s: &State, session: &str, messages: &[ChatMessage], tools: &'a [Object]) -> Vec<Cow<'a, Object>> {
    let mut out: Vec<Cow<'a, Object>> = tools.iter().map(Cow::Borrowed).collect();
    if !s.crew_ui.skills.list.followed_in(session) {
        return out;
    }
    let begin = messages.iter().filter(|message| message.role == Role::User && !steered(message));
    let turns: Vec<(String, f64)> = begin.filter_map(|message| Some((turn_id(&message.id)?, message.timestamp))).collect();
    for (n, (turn, begins)) in turns.iter().enumerate() {
        let uses = s.crew_ui.skills.list.uses_of(session, turn, |id| turns.iter().any(|(turn, _)| turn == id));
        if uses.is_empty() {
            continue;
        }
        let ends = turns.get(n + 1).map_or(f64::INFINITY, |(_, at)| *at);
        let mut uses = uses.into_iter();
        out.retain_mut(|tool| {
            let at = tool_at(tool);
            let done = tool.get("status").and_then(Value::as_str) == Some("completed");
            if at <= *begins || at > ends || !done || !opens_skill(tool) {
                return true;
            }
            // A skill that is opened twice for one answer was followed once.
            let Some(used) = uses.next() else { return false };
            let step = step(tool_id(tool), at, used);
            *tool = Cow::Owned(step);
            true
        });
        for used in uses {
            let at = used.from.at as f64;
            let place = out.partition_point(|tool| tool_at(tool) <= at);
            out.insert(place, Cow::Owned(step(&format!("skill-{turn}-{}", used.skill_id), at, used)));
        }
    }
    out
}

/// The steps of a turn in a group, each drawn by `plain` when it is no skill that was followed.
pub(super) fn in_group(p: &Page, turn: &Turn, plain: impl Fn(&Step) -> El) -> Vec<El> {
    let steps = p.room.steps(&turn.id);
    let chat = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref());
    let placed = |id: &str| entry(id).is_some_and(|id| p.room.room.turn(id).is_some());
    let uses = chat.map(|(chat, own)| p.s.crew_ui.skills.list.uses_of(chat, own, placed)).unwrap_or_default();
    if uses.is_empty() {
        return steps.iter().map(plain).collect();
    }
    let mut uses = uses.into_iter();
    let mut out = Vec::new();
    for step in steps {
        let tool = json!({"kind": step.kind, "title": step.title});
        let done = !step.open() && step.status != "failed";
        if !done || !tool.as_object().is_some_and(opens_skill) {
            out.push(plain(step));
        } else if let Some(used) = uses.next() {
            out.push(row(p.look(), format!("work-{}", step.id), &used.name, step.took_ms()));
        }
    }
    out.extend(uses.map(|used| row(p.look(), format!("work-skill-{}", used.skill_id), &used.name, None)));
    out
}

pub(super) fn title(name: &str) -> String {
    format!("Followed a skill \u{b7} {name}")
}

fn row(look: Look, key: String, name: &str, took: Option<i64>) -> El {
    talk::step_row(look, talk::Step { key, glyph: &i::SPARKLES, title: title(name), went: Went::Done(took) })
}
