//! A chat that is opened again keeps its saved mode where that mode is stricter than the one
//! the agent runs in. The host restores it and says in the reopen's answer which mode that is
//! and how strict each mode is (`mode_restore.rs` of the host). Once this client put the chat's
//! model back, which can change the mode, it checks again. A looser mode is never set.

use serde_json::{Map, Value};

use super::controls::{category, config_options, flatten};
use super::picks::MODE_CATEGORY;
use super::types::Session;
use super::{Effect, State};

const SOURCE: &str = "acp.reopenSelection";
/// Where the host says it, in `_meta` of the answer's `modes`.
const KEEP_KEY: &str = "troupe/keepMode";

/// The saved mode of a chat and `[least, most]` of how far each mode lets the agent act.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeptMode {
    mode: String,
    reach: Map<String, Value>,
    /// The mode option's value in the answer.
    opened: Option<String>,
    /// The user picked a mode since.
    picked: bool,
}

impl KeptMode {
    fn of(reply: &Value) -> Option<Self> {
        let keep = reply.get("modes")?.get("_meta")?.get(KEEP_KEY)?;
        let options = reply.get("configOptions").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        Some(Self {
            mode: keep.get("mode")?.as_str()?.to_owned(),
            reach: keep.get("reach")?.as_object()?.clone(),
            opened: option_value(options).map(str::to_owned),
            picked: false,
        })
    }

    fn span(&self, mode: &str) -> Option<(u64, u64)> {
        let span = self.reach.get(mode)?;
        Some((span.get(0)?.as_u64()?, span.get(1)?.as_u64()?))
    }

    /// Whether `mode` surely asks more than `now`.
    fn stricter(&self, mode: &str, now: &str) -> bool {
        matches!((self.span(mode), self.span(now)), (Some((_, most)), Some((least, _))) if most < least)
    }

    /// The mode the chat is in. A model switch changes the option alone, and a `set_mode` the
    /// mode alone: an option that moved since the open is the newer word.
    fn now<'a>(&self, session: &'a Session) -> Option<&'a str> {
        let by_mode = session.rest.get("modes").and_then(|modes| text(modes, "currentModeId"));
        let by_option = option_value(config_options(session));
        if by_option.is_some() && by_option != self.opened.as_deref() {
            return by_option;
        }
        by_mode.or(by_option)
    }
}

fn mode_option(options: &[Value]) -> Option<&Value> {
    options
        .iter()
        .find(|option| category(option) == Some(MODE_CATEGORY) || option.get("id").and_then(Value::as_str) == Some("mode"))
}

fn option_value(options: &[Value]) -> Option<&str> {
    mode_option(options).and_then(|option| text(option, "currentValue"))
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str).filter(|text| !text.is_empty())
}

impl State {
    /// The reopen of `session_id` answered with `reply`.
    pub(super) fn note_kept_mode(&mut self, session_id: &str, reply: &Value) {
        match KeptMode::of(reply) {
            Some(kept) => self.book.reopened.modes.insert(session_id.to_owned(), kept),
            None => self.book.reopened.modes.remove(session_id),
        };
    }

    /// The user set `option`, or the mode itself.
    pub(super) fn kept_mode_picked(&mut self, session_id: &str, option: Option<&str>) {
        if !self.book.reopened.modes.contains_key(session_id) {
            return;
        }
        let is_mode = option.is_none_or(|id| self.sessions.get(session_id).and_then(|s| mode_option(config_options(s))).and_then(|o| text(o, "id")) == Some(id));
        if is_mode && let Some(kept) = self.book.reopened.modes.get_mut(session_id) {
            kept.picked = true;
        }
    }

    /// The mode to go back to now, and the option that sets it when the agent has no modes.
    pub(super) fn stricter_kept_mode(&self, session_id: &str) -> Option<(String, Option<String>)> {
        let kept = self.book.reopened.modes.get(session_id)?;
        let session = self.sessions.get(session_id)?;
        let option = mode_option(config_options(session));
        let option_id = option.and_then(|option| text(option, "id"));
        if kept.picked {
            return None;
        }
        if !kept.stricter(&kept.mode, kept.now(session)?) {
            return None;
        }
        let listed = session.rest.get("modes").and_then(|modes| modes.get("availableModes")).and_then(Value::as_array);
        if let Some(listed) = listed.filter(|listed| !listed.is_empty()) {
            return listed.iter().any(|mode| text(mode, "id") == Some(&kept.mode)).then(|| (kept.mode.clone(), None));
        }
        let offered = flatten(option?).iter().any(|value| value.value == kept.mode);
        offered.then(|| (kept.mode.clone(), option_id.map(str::to_owned))).filter(|(_, id)| id.is_some())
    }

    /// The stricter mode is being set: from here on the mode itself is the newer word.
    pub(super) fn keeping_mode(&mut self, session_id: &str, fx: &mut Vec<Effect>) {
        let option = self.sessions.get(session_id).and_then(|s| option_value(config_options(s))).map(str::to_owned);
        if let Some(kept) = self.book.reopened.modes.get_mut(session_id) {
            kept.opened = option;
        }
        fx.push(Effect::info(SOURCE, format!("Restoring the stricter saved mode of reopened session {session_id}")));
    }

    /// `values` a heal would set on a reopened chat, without a mode that is not stricter than
    /// the one it runs in: the agent's saved mode may be another chat's.
    pub(super) fn without_looser_mode(&self, session_id: &str, mut values: Map<String, Value>) -> Map<String, Value> {
        let (Some(kept), Some(session)) = (self.book.reopened.modes.get(session_id), self.sessions.get(session_id)) else {
            return values;
        };
        let Some(id) = mode_option(config_options(session)).and_then(|option| text(option, "id")) else { return values };
        // What the user picked in this chat since is the chat's own.
        if kept.picked {
            return values;
        }
        let Some(now) = kept.now(session) else { return values };
        let loosens = values.get(id).and_then(Value::as_str).is_some_and(|mode| mode != now && !kept.stricter(mode, now));
        if loosens {
            values.remove(id);
        }
        values
    }
}

#[cfg(test)]
#[path = "reopen_mode_tests.rs"]
mod tests;
