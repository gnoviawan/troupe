//! The user's picks in a chat that its agent hasn't answered yet (#3637). A heal would start from
//! the values before them and undo them, so none runs meanwhile; one asked for runs after them.

use std::collections::BTreeMap;

use serde_json::Value;

use super::restore::RunId;
use super::{Effect, State};

/// Numbers the user's picks in the order they are sent, in which the host also answers them.
pub type PickSeq = u64;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PicksOnTheWay {
    seq: PickSeq,
    /// By chat.
    chats: BTreeMap<String, BTreeMap<PickSeq, Sent>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sent {
    /// For a model pick.
    pub(crate) model: Option<String>,
    /// The id of the option it sets.
    pub(crate) option: Option<String>,
    /// The app sent it by itself, as a restore or a heal does with a model. It holds up nothing,
    /// but the chat will be on its model.
    pub(crate) own: bool,
}

impl PicksOnTheWay {
    pub(crate) fn send(&mut self, session_id: &str, sent: Sent) -> PickSeq {
        self.seq += 1;
        self.chats.entry(session_id.to_owned()).or_default().insert(self.seq, sent);
        self.seq
    }

    /// The chat doesn't show yet what the user set `option` to.
    pub(crate) fn sets(&self, session_id: &str, option: &str) -> bool {
        self.chats.get(session_id).is_some_and(|picks| picks.values().any(|sent| !sent.own && sent.option.as_deref() == Some(option)))
    }

    pub(crate) fn any(&self, session_id: &str) -> bool {
        self.chats.get(session_id).is_some_and(|picks| picks.values().any(|sent| !sent.own))
    }

    /// The agent answered a model that the app sent by itself.
    fn own_answered(&mut self, session_id: &str, model: &str) {
        let Some(picks) = self.chats.get_mut(session_id) else { return };
        let sent = picks.iter().find(|(_, sent)| sent.own && sent.model.as_deref() == Some(model));
        if let Some(seq) = sent.map(|(seq, _)| *seq) {
            picks.remove(&seq);
        }
    }

    pub(crate) fn forget(&mut self, session_id: &str) {
        self.chats.remove(session_id);
    }
}

impl State {
    /// The model the chat will be on: one the agent hasn't confirmed yet counts, as the
    /// agent gets the picks in order.
    pub(super) fn model_to_be(&self, session_id: &str) -> Option<String> {
        let picks = self.book.picks_on_the_way.chats.get(session_id);
        let on_the_way = picks.and_then(|picks| picks.values().rev().find_map(|sent| sent.model.clone()));
        on_the_way.or_else(|| self.current_model(session_id))
    }

    /// The models the user's next pick may be set on: the last one sent, or one before it when
    /// the agent refuses that.
    pub(super) fn models_to_be(&self, session_id: &str) -> Vec<String> {
        let picks = self.book.picks_on_the_way.chats.get(session_id);
        let on_the_way = picks.into_iter().flat_map(BTreeMap::values).filter_map(|sent| sent.model.clone());
        self.current_model(session_id).into_iter().chain(on_the_way).collect()
    }

    /// A set command got its final answer. After the chat's last pick, the heal it held up runs.
    pub(crate) fn pick_answered(&mut self, command: &Effect, fx: &mut Vec<Effect>) {
        if let Effect::SetModel { session_id, model_id: model, pick: None, .. } = command {
            self.book.picks_on_the_way.own_answered(session_id, model);
        }
        if let Effect::SetConfigOption { session_id, value: Value::String(model), is_model: true, pick: None, .. } = command {
            self.book.picks_on_the_way.own_answered(session_id, model);
        }
        let (Effect::SetMode { agent_id, session_id, pick: Some(seq), .. }
        | Effect::SetModel { agent_id, session_id, pick: Some(seq), .. }
        | Effect::SetConfigOption { agent_id, session_id, pick: Some(seq), .. }) = command
        else {
            return;
        };
        if let Some(picks) = self.book.picks_on_the_way.chats.get_mut(session_id) {
            picks.remove(seq);
        }
        if let Some(config_id) = self.config_id_for_agent(agent_id) {
            self.run_held_heal(session_id, config_id, fx);
        }
    }

    /// Run the heal that was asked for while something else set the chat's options, once nothing
    /// does any more. Until then it stays asked for.
    pub(super) fn run_held_heal(&mut self, session_id: &str, config_id: String, fx: &mut Vec<Effect>) {
        let busy = self.healing(session_id)
            || self.book.picks_on_the_way.any(session_id)
            || self.book.latest_model_pick.contains_key(session_id);
        if !busy && self.book.heal_rerun.remove(session_id) {
            self.heal_composer_options(session_id, config_id, fx);
        }
    }

    /// The user picked something while the heal ran: it ends, and runs again after the answer.
    pub(super) fn heal_gives_way(&mut self, run: RunId, session_id: &str, fx: &mut Vec<Effect>) -> bool {
        let picking = self.book.picks_on_the_way.any(session_id);
        if picking {
            self.book.heal_rerun.insert(session_id.to_owned());
            self.finish_run(run, fx);
        }
        picking
    }
}
