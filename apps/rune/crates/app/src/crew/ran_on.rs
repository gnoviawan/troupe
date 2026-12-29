//! What gave an answer, for Detailed. The host keeps it with every turn of a group. A teammate's own
//! chat has no such record, so there only the newest answer names what the chat runs on, and none
//! does once that is something else than what the answer came from.

use std::collections::BTreeMap;

use model::crew::CrewMemberView;
use model::crew_rooms::RanOn;
use model::selector::known_catalog;
use serde_json::Value;

use super::about::member_chat_id;
use crate::State;
use crate::ids::now_ms;

/// The model an AI calls so says nothing about which one it is.
const UNNAMED: &str = "default";

/// The AI and its model as a person knows them. Empty for an AI this app does not know: it has only
/// an id, which is no name.
pub(super) fn names(s: &State, on: &RanOn) -> Vec<String> {
    let Some(agent) = s.session.composer.agents.iter().find(|agent| agent.id == on.agent_id) else { return Vec::new() };
    let model = on.model.as_deref().filter(|model| !model.is_empty() && *model != UNNAMED).map(|model| {
        let known = known_catalog(&s.session.chat.acp, &s.session.composer.selector.catalogs, "", &agent.id);
        let named = known.into_iter().flat_map(|catalog| catalog.options).find(|known| known.value == model);
        named.map(|known| known.name).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| model.to_owned())
    });
    std::iter::once(agent.name.clone()).chain(model).collect()
}

/// What a teammate thinks with, and since when this window knows it.
#[derive(Debug, PartialEq)]
struct Thinks {
    agent: Value,
    model: Value,
    /// The AI of the teammate's own chat, once that is known.
    chat: Option<String>,
    /// When it became something else while this window was open (ms).
    changed: Option<f64>,
}

/// The teammates of this window by their ids.
#[derive(Default)]
pub(super) struct Brains(BTreeMap<String, Thinks>);

fn field<'a>(member: &'a CrewMemberView, name: &str) -> &'a Value {
    member.rest.get("brain").and_then(|brain| brain.get(name)).unwrap_or(&Value::Null)
}

impl State {
    /// Notes when a teammate gets another AI or model. True when one did.
    pub(super) fn crew_brains_tick(&mut self) -> bool {
        let mut changed = false;
        let mut known = std::mem::take(&mut self.crew_ui.talk.brains.0);
        known.retain(|id, _| self.crew.members.iter().any(|member| member.id == *id));
        for member in &self.crew.members {
            let (agent, model) = (field(member, "agentId"), field(member, "model"));
            let chat = member_chat_id(self, member).and_then(|chat| self.chat_config_id(&chat));
            let Some(was) = known.get_mut(&member.id) else {
                let first = Thinks { agent: agent.clone(), model: model.clone(), chat, changed: None };
                known.insert(member.id.clone(), first);
                continue;
            };
            let moved = chat.is_some() && was.chat.is_some() && was.chat != chat;
            if moved || was.agent != *agent || was.model != *model {
                (was.agent, was.model, was.changed) = (agent.clone(), model.clone(), Some(now_ms()));
                changed = true;
            }
            was.chat = chat.or_else(|| was.chat.take());
        }
        self.crew_ui.talk.brains.0 = known;
        changed
    }

    /// Whether `member` thought with something else at `at` (ms), as far as this window saw it.
    pub(super) fn thought_otherwise(&self, member: &str, at: f64) -> bool {
        self.crew_ui.talk.brains.0.get(member).and_then(|thinks| thinks.changed).is_some_and(|changed| at < changed)
    }
}
