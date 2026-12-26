//! The user's picks in a chat that its agent hasn't answered yet (#3637). A heal would start from
//! the values before them and undo them, so none runs meanwhile; one asked for runs after them.

use std::collections::BTreeMap;

use super::{Effect, State};

/// Numbers the user's picks in the order they are sent, in which the host also answers them.
pub type PickSeq = u64;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PicksOnTheWay {
    seq: PickSeq,
    /// By chat; with the model, for a model pick.
    chats: BTreeMap<String, BTreeMap<PickSeq, Option<String>>>,
}

impl PicksOnTheWay {
    pub(crate) fn send(&mut self, session_id: &str, model: Option<&str>) -> PickSeq {
        self.seq += 1;
        self.chats.entry(session_id.to_owned()).or_default().insert(self.seq, model.map(str::to_owned));
        self.seq
    }

    pub(crate) fn any(&self, session_id: &str) -> bool {
        self.chats.get(session_id).is_some_and(|picks| !picks.is_empty())
    }

    pub(crate) fn forget(&mut self, session_id: &str) {
        self.chats.remove(session_id);
    }
}

impl State {
    /// The model the user's next pick is for: one the agent hasn't confirmed yet counts, as the
    /// agent gets the picks in order.
    pub(super) fn model_to_be(&self, session_id: &str) -> Option<String> {
        let picks = self.book.picks_on_the_way.chats.get(session_id);
        let on_the_way = picks.and_then(|picks| picks.values().rev().find_map(Clone::clone));
        on_the_way.or_else(|| self.current_model(session_id))
    }

    /// A set command got its final answer. After the chat's last pick, the heal it held up runs.
    pub(crate) fn pick_answered(&mut self, command: &Effect, fx: &mut Vec<Effect>) {
        let (Effect::SetMode { agent_id, session_id, pick: Some(seq), .. }
        | Effect::SetModel { agent_id, session_id, pick: Some(seq), .. }
        | Effect::SetConfigOption { agent_id, session_id, pick: Some(seq), .. }) = command
        else {
            return;
        };
        if let Some(picks) = self.book.picks_on_the_way.chats.get_mut(session_id) {
            picks.remove(seq);
        }
        if !self.book.picks_on_the_way.any(session_id)
            && !self.healing(session_id)
            && self.book.heal_rerun.remove(session_id)
            && let Some(config_id) = self.config_id_for_agent(agent_id)
        {
            self.heal_composer_options(session_id, config_id, fx);
        }
    }
}
