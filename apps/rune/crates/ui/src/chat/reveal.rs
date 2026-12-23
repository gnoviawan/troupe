//! What a tray command row reveals (`useToolCallReveal`, `RevealRing`): the card of the call,
//! opened inside its turn and its work run (both fold in the transcript), scrolled to and
//! ringed. The transcript draws the card only while the turn, the run and the card are open, so a
//! reveal opens all three first.

use super::Reader;
use super::rows::{Slot, is_dispatch, units};
use super::timeline::{Item, RowKind, rows, tool_id};

impl Reader {
    /// Opens the turn and the work run that hold the call `call_id` of `session_id` (and widens
    /// the turn's step window until it shows them), then opens the call's card `card_key` and
    /// rings it from `now` (epoch ms). A call the transcript holds nowhere changes only the card.
    pub fn reveal_tool(&mut self, state: &model::acp::State, session_id: &str, call_id: &str, card_key: &str, now: f64, still: bool) {
        self.open_path(state, session_id, call_id);
        self.ring_tool(card_key, now, still);
    }

    fn open_path(&mut self, state: &model::acp::State, session_id: &str, call_id: &str) {
        let messages = state.messages.get(session_id).map_or(&[][..], Vec::as_slice);
        let tools = state.tool_calls.get(session_id).map_or(&[][..], Vec::as_slice);
        let switches = state.agent_switches.get(session_id).map_or(&[][..], Vec::as_slice);
        let turns = rows(messages, tools, switches, super::turn_active(state, session_id));
        let past = super::past_agents::Past::of(state, session_id);
        for row in &turns {
            let RowKind::Activity(turn) = &row.kind else { continue };
            let slots = units(&turn.items, |n| is_dispatch(tools, n), |calls| past.lists(calls));
            let holds = |slot: &Slot| matches!(slot, Slot::Run(items) if items.iter().any(|i| matches!(i, Item::Tool(n) if tools.get(*n).is_some_and(|t| tool_id(t) == call_id))));
            let Some(at) = slots.iter().position(holds) else { continue };
            if !self.is_open(&row.key, turn) {
                self.toggle(&row.key, turn);
            }
            let needed = slots.len() - at;
            while self.step_limit(&row.key) < needed {
                self.show_earlier(&row.key);
            }
            if let Slot::Run(items) = &slots[at] {
                let first = items.iter().find_map(|i| if let Item::Tool(n) = i { tools.get(*n) } else { None });
                if let Some(first) = first {
                    self.open_tool(&format!("run-{}", tool_id(first)));
                }
            }
            return;
        }
    }
}
