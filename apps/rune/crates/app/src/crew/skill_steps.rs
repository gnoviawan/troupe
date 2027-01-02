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
use super::transcript::{came_after, tool_at};
use crate::State;

/// The field of a step that has the name of a skill.
const FOLLOWED: &str = "crewSkill";

/// Far less than what is between two numbers of a chat, so that more than one step has room there.
const BETWEEN: f64 = 0.001;

/// The number a step got as it arrived. The messages are numbered with them.
fn number(tool: &Object) -> Option<f64> {
    tool.get("seq").and_then(Value::as_f64)
}

fn opens_skill(tool: &Object) -> bool {
    troupe_tool_name(tool).as_deref() == Some("crew_skill_read")
}

/// The skill whose use a step of [`in_chat`] is.
pub(super) fn followed(tool: &Object) -> Option<&str> {
    tool.get(FOLLOWED).and_then(Value::as_str)
}

fn step(id: &str, at: f64, seq: Option<f64>, used: &CrewSkillUse) -> Object {
    let step = json!({"toolCallId": id, "timestamp": at, "seq": seq, "status": "completed", FOLLOWED: used.name});
    step.as_object().cloned().unwrap_or_default()
}

/// The steps of a chat, with the skills that were followed in the place of the calls that opened them.
pub(super) fn in_chat<'a>(s: &State, session: &str, messages: &[ChatMessage], tools: &'a [Object]) -> Vec<Cow<'a, Object>> {
    // A notice of the AI itself comes as a call, and nobody did anything.
    let did = tools.iter().filter(|tool| !model::acp::tool_extras::is_trace(tool));
    let mut out: Vec<Cow<'a, Object>> = did.map(Cow::Borrowed).collect();
    if !s.crew_ui.skills.list.followed_in(session) {
        return out;
    }
    let begin = messages.iter().filter(|message| message.role == Role::User && !steered(message));
    let turns: Vec<(String, &ChatMessage)> = begin.filter_map(|message| Some((turn_id(&message.id)?, message))).collect();
    for (n, (turn, asked)) in turns.iter().enumerate() {
        let uses = s.crew_ui.skills.list.uses_of(session, turn, |id| turns.iter().any(|(turn, _)| turn == id));
        if uses.is_empty() {
            continue;
        }
        let next = turns.get(n + 1).map(|(_, next)| *next);
        let of_turn = |tool: &Object| came_after(tool, asked) && next.is_none_or(|next| !came_after(tool, next));
        let mut uses = uses.into_iter();
        out.retain_mut(|tool| {
            let done = tool.get("status").and_then(Value::as_str) == Some("completed");
            if !of_turn(tool) || !done || !opens_skill(tool) {
                return true;
            }
            // A skill that is opened twice for one answer was followed once.
            let Some(used) = uses.next() else { return false };
            let step = step(tool_id(tool), tool_at(tool), number(tool), used);
            *tool = Cow::Owned(step);
            true
        });
        for used in uses {
            // The host's clock can differ from this one, and the skill was opened in this turn.
            let at = next.map_or(used.from.at as f64, |next| next.timestamp.min(used.from.at as f64));
            let begins = out.partition_point(|tool| !came_after(tool, asked));
            let there = out[begins..].iter().take_while(|tool| of_turn(tool) && tool_at(tool) <= at).count();
            let place = begins + there;
            let after = if there == 0 { asked.seq } else { number(&out[place - 1]) };
            let step = step(&format!("skill-{turn}-{}", used.skill_id), at, after.map(|seq| seq + BETWEEN), used);
            out.insert(place, Cow::Owned(step));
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
