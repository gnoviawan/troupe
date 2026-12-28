//! Which mode a member's chat runs in. [`decide`] picks it for one turn from
//! what the chat offers, what is chosen for the member and what the host did
//! before, which [`ChatModes`] keeps on disk.
//!
//! The host moves a chat to a stricter mode for "Ask me first", or for a turn
//! of a group that asks. It keeps the mode the chat had before, so it can give
//! it back, and tells its own doing from a mode a person picked in the chat:
//! what a person picked stays as long as it asks as much as the turn needs. A
//! mode chosen for the member counts only as long as it is chosen: when the
//! choice is gone, the chat's mode is the one it had before the choice.
//!
//! "Ask me first" wins over that choice: while the member asks, a chosen mode
//! that never asks counts as no choice. It stays with the member and is used
//! again on "Just do it".

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::acp::approval_reach::{
    asking_rank, is_listed, is_mode_option, mode_option_value, option_that_never_asks, rating,
    ASKS, NEVER_ASKS,
};
use crate::acp::atomic_file;
use crate::acp::session_payload::SessionControls;

/// The file, in the data dir.
pub(super) const FILE_NAME: &str = "crew-modes.json";

/// The modes a chat offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Modes {
    /// The registry id of the agent, which its mode names belong to.
    pub(super) agent: String,
    /// Set by this config option; `None` for an agent with session modes.
    pub(super) option: Option<String>,
    pub(super) offered: Vec<String>,
    /// The mode the chat is in, the strictest first where the agent reports
    /// two that differ: only one of them may be up to date.
    pub(super) current: Vec<String>,
    /// The mode a chat that was just opened started in, before the one chosen
    /// for the member was set.
    pub(super) began: Option<String>,
    /// The option of the chat that turns every question off, if one does.
    pub(super) never_asks: Option<String>,
}

fn texts<'a>(list: Option<&'a Value>, key: &'a str) -> impl Iterator<Item = String> + 'a {
    let list = list.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(move |entry| entry[key].as_str().map(str::to_string))
}

impl Modes {
    /// `modes` and `options` as `agent` reports them. An agent may report its
    /// mode both as a mode and as an option.
    pub(super) fn read(agent: &str, modes: Option<&Value>, options: Option<&Value>) -> Self {
        let list = options.and_then(Value::as_array).into_iter().flatten();
        let option = list.into_iter().find(|option| is_mode_option(option));
        let by_mode: Vec<String> =
            texts(modes.map(|modes| &modes["availableModes"]), "id").collect();
        let by_option = || -> Vec<String> {
            let values = option.map(|option| &option["options"]);
            let groups = values.and_then(Value::as_array).into_iter().flatten();
            texts(values, "value")
                .chain(groups.flat_map(|group| texts(Some(&group["options"]), "value")))
                .collect()
        };
        let set_by_option = by_mode.is_empty() && option.is_some();
        let current_mode = modes
            .and_then(|modes| modes["currentModeId"].as_str())
            .filter(|mode| !mode.is_empty())
            .map(str::to_string);
        let current_option = options.and_then(mode_option_value).map(str::to_string);
        let current = [current_option, current_mode];
        let mut current: Vec<String> = current.into_iter().flatten().collect();
        current.dedup();
        current.sort_by_key(|mode| {
            let rating = rating(agent, mode);
            (
                rating.map_or(NEVER_ASKS, |rating| rating.reach),
                rating.is_none_or(|rating| !rating.read_only),
            )
        });
        Self {
            agent: agent.to_string(),
            option: option
                .filter(|_| set_by_option)
                .and_then(|option| option["id"].as_str())
                .map(str::to_string),
            offered: if set_by_option { by_option() } else { by_mode },
            current,
            began: None,
            never_asks: options.and_then(option_that_never_asks).map(str::to_string),
        }
    }

    pub(super) fn of_controls(agent: &str, controls: &SessionControls) -> Self {
        Self::read(
            agent,
            controls.modes.as_ref(),
            controls.config_options.as_ref(),
        )
    }

    /// What to remember of a chat that was just opened and gets no turn yet:
    /// the mode it was put in for its member, and the one to go back to.
    pub(super) fn as_opened(&self) -> ChatMode {
        ChatMode {
            set: self.current.first().cloned(),
            before: self.began.clone(),
            ..ChatMode::default()
        }
    }

    /// Whether the chat offers a mode the host cannot judge.
    pub(super) fn offers_unknown(&self) -> bool {
        self.offered.iter().any(|mode| self.reach(mode).is_none())
    }

    /// Whether the agent names no modes at all.
    pub(super) fn is_empty(&self) -> bool {
        self.offered.is_empty() && self.current.is_empty()
    }

    fn offers(&self, mode: &str) -> bool {
        self.offered.is_empty() || self.offered.iter().any(|id| id == mode)
    }

    /// How far the agent acts unasked in `mode`; `None` when the host cannot
    /// tell.
    pub(super) fn reach(&self, mode: &str) -> Option<u8> {
        rating(&self.agent, mode).map(|rating| rating.reach)
    }

    /// Whether the host knows that `mode` asks about everything. The name of a
    /// mode is not enough, and neither is an agent that offers none.
    pub(super) fn is_known_to_ask(&self, mode: Option<&str>) -> bool {
        is_listed(&self.agent) && mode.is_some_and(|mode| self.reach(mode) == Some(ASKS))
    }

    /// The mode the chat is in: the one the host put it in, unless a report
    /// names one a person picked since.
    fn now(&self, memory: &ChatMode) -> Option<&String> {
        let set = self
            .current
            .iter()
            .find(|m| Some(*m) == memory.set.as_ref());
        let earlier = [set, memory.before.as_ref(), memory.start.as_ref()];
        let mut picked = self
            .current
            .iter()
            .filter(|mode| !earlier.contains(&Some(*mode)));
        match set {
            Some(set) => Some(picked.next().unwrap_or(set)),
            None => self.current.first(),
        }
    }

    /// The best mode that asks before it acts.
    fn best_asking(&self) -> Option<&String> {
        let asking = self.offered.iter();
        let asking = asking.filter_map(|id| Some((asking_rank(&self.agent, id)?, id)));
        asking.min().map(|(_, mode)| mode)
    }

    /// Without a mode that asks: the mode that acts least on its own. A chat
    /// that already is in such a mode, or in one the host cannot judge, keeps
    /// it: the host never swaps a mode it does not know for one that is known
    /// to act unasked. `Ok(None)` when nothing is known.
    fn least_unasked(&self, base: Option<&String>) -> Result<Option<String>, NoAskingMode> {
        let offered = self.offered.iter();
        let known: Vec<_> = offered.map(|id| (self.reach(id), id)).collect();
        let strictest = known
            .iter()
            .filter_map(|(reach, id)| Some(((*reach)?, *id)));
        let strictest = strictest.min().filter(|(reach, _)| *reach < NEVER_ASKS);
        match base.map(|mode| (self.reach(mode), mode)) {
            Some((None, mode)) => Ok(Some(mode.clone())),
            Some((Some(reach), mode)) => match strictest {
                Some((least, stricter)) if least < reach => Ok(Some(stricter.clone())),
                _ if reach < NEVER_ASKS => Ok(Some(mode.clone())),
                _ => Err(NoAskingMode),
            },
            None if known.is_empty() || known.iter().any(|(reach, _)| reach.is_none()) => Ok(None),
            None => strictest
                .map(|(_, mode)| Some(mode.clone()))
                .ok_or(NoAskingMode),
        }
    }
}

/// Every mode the chat can be put in acts without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NoAskingMode;

/// What the host remembers about the mode of one chat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ChatMode {
    /// The mode the host last put the chat in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) set: Option<String>,
    /// The mode the chat had when the host put it in a stricter one, to go
    /// back to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) before: Option<String>,
    /// The mode that was chosen for the member, and counted, at its last own
    /// turn. Another one now is a new choice, which the chat gets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) chosen: Option<String>,
    /// The mode the chat had before the one chosen for the member, to go back
    /// to when the choice is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) start: Option<String>,
}

impl ChatMode {
    /// The mode a chat still has to get on "Just do it", with `chosen` for its
    /// member now: a new choice, or the mode it had before.
    pub(super) fn owed(&self, chosen: Option<&str>) -> Option<String> {
        let before = self.before.as_deref();
        let owed = if self.chosen.as_deref() == chosen {
            before
        } else {
            chosen.or(self.start.as_deref()).or(before)
        };
        owed.filter(|mode| self.set.as_deref() != Some(*mode))
            .map(str::to_string)
    }
}

/// Who a turn is for, and so what it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Needs {
    /// The member's own turn; `asks` for "Ask me first".
    Own { asks: bool },
    /// The turn of a group that asks, whatever the member itself is set to.
    /// It changes nothing about the member's own mode.
    AskingGroup,
}

/// What to do with the chat before the turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Decision {
    /// The mode to set; `None` leaves the chat as it is.
    pub(super) mode: Option<String>,
    /// What to remember before the mode is set, so that a chat whose switch
    /// was cut off still gets its earlier mode back.
    pub(super) during: Option<ChatMode>,
    /// What to remember once it is set.
    pub(super) after: ChatMode,
}

/// The mode for one turn. `memory` is `None` for a chat the host has not
/// looked at before, `opened` for one it opened just now, whose mode is the
/// start mode of the agent and nobody's pick.
pub(super) fn decide(
    modes: &Modes,
    chosen: Option<&str>,
    memory: Option<&ChatMode>,
    needs: Needs,
    opened: bool,
) -> Result<Decision, NoAskingMode> {
    let known = memory.cloned().unwrap_or_default();
    // What the chat did before the host first looked at it is not known.
    let is_unseen = memory.is_none() && !opened;
    let stored = chosen;
    let overruled = stored.filter(|mode| {
        needs == (Needs::Own { asks: true }) && modes.reach(mode) == Some(NEVER_ASKS)
    });
    let chosen = stored.filter(|_| overruled.is_none());
    let is_new = opened || memory.is_some_and(|m| m.chosen.as_deref() != chosen);
    let new_choice = is_new && needs != Needs::AskingGroup;
    let now = modes.now(&known);
    let is_ours = now.is_some() && now == known.set.as_ref();
    // The mode the chat has when nothing is chosen for the member and the host
    // asks for nothing. The mode of a choice that is gone is not one.
    let gone = known
        .chosen
        .as_ref()
        .filter(|mode| chosen != Some(mode.as_str()));
    let home = if opened {
        let set = now.filter(|mode| overruled != Some(mode.as_str()));
        modes.began.as_ref().or(set)
    } else {
        let mode = known.before.as_ref().filter(|_| is_ours).or(now);
        let is_overruled = mode.is_some() && mode.map(String::as_str) == overruled;
        if gone.is_some() && mode == gone || is_unseen && is_overruled {
            known.start.as_ref()
        } else {
            mode
        }
    };
    let offered = chosen.filter(|mode| !modes.is_empty() && modes.offers(mode));

    let start = match offered {
        None => None,
        // In the chosen mode already: what was there before it is not known.
        Some(mode) if is_unseen && home.is_some_and(|home| home == mode) => None,
        Some(_) if is_new || memory.is_none() => home.cloned(),
        Some(_) => known.start.clone(),
    };
    let after = |set: Option<String>, before: Option<String>| match (needs, memory) {
        (Needs::AskingGroup, Some(memory)) => ChatMode {
            set,
            before,
            ..memory.clone()
        },
        _ => ChatMode {
            set,
            before,
            chosen: chosen.map(str::to_string),
            start: start.clone(),
        },
    };
    let during = |mode: &String| ChatMode {
        set: Some(mode.clone()),
        before: home
            .filter(|home| *home != mode && modes.offers(home))
            .cloned(),
        chosen: match memory {
            Some(memory) => memory.chosen.clone(),
            // A chat that was just opened gets the choice as a new one next
            // time.
            None => stored.filter(|_| !opened).map(str::to_string),
        },
        start: start
            .clone()
            .or_else(|| known.start.clone())
            .or_else(|| home.filter(|_| overruled.is_some()).cloned()),
    };

    if needs == (Needs::Own { asks: false }) {
        // A chat that was just opened is in the chosen mode, unless its agent
        // refused it.
        let is_there = |mode: &str| opened && modes.current.iter().any(|now| now == mode);
        let mode = match offered.filter(|mode| new_choice && !is_there(mode)) {
            Some(chosen) => Some(chosen.to_string()),
            None => home
                .filter(|mode| !opened && now != Some(*mode) && modes.offers(mode))
                .cloned(),
        };
        let set = mode.clone().or_else(|| known.set.clone());
        return Ok(Decision {
            during: mode.as_ref().filter(|mode| home != Some(*mode)).map(during),
            mode,
            after: after(set, None),
        });
    }

    let own = matches!(needs, Needs::Own { .. });
    let offered = offered.filter(|mode| own || modes.reach(mode) == Some(ASKS));
    let most = offered.and_then(|mode| modes.reach(mode)).unwrap_or(ASKS);
    let allowed =
        |mode: &str| offered == Some(mode) || modes.reach(mode).is_some_and(|reach| reach <= most);
    let base = home.or(now).filter(|mode| modes.offers(mode));
    let kept = base.filter(|mode| !new_choice && allowed(mode));
    let mode = match (kept, offered) {
        (Some(kept), _) => Some(kept.clone()),
        (None, Some(chosen)) => Some(chosen.to_string()),
        (None, None) => match modes.best_asking() {
            Some(asking) => Some(asking.clone()),
            None => modes.least_unasked(base)?,
        },
    };
    // The chat stays as it is, so it may not be in a mode that never asks. An
    // agent may report one that it does not offer.
    let acts = now.is_some_and(|now| modes.reach(now) == Some(NEVER_ASKS));
    if mode.is_none() && acts {
        return Err(NoAskingMode);
    }
    let during = mode.as_ref().filter(|mode| home != Some(*mode)).map(during);
    // The mode chosen for the member is its own, so there is none to go back
    // to while it is chosen.
    let is_own = own && offered.is_some() && mode.as_deref() == offered;
    let earlier = during.as_ref().and_then(|during| during.before.clone());
    let before = earlier.filter(|mode| !is_own && !allowed(mode));
    Ok(Decision {
        after: after(mode.clone(), before),
        mode,
        during,
    })
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    chats: BTreeMap<String, ChatMode>,
}

/// [`ChatMode`] by chat id, on disk. A file that cannot be read or written
/// costs the way back to an earlier mode, never the asking, so it is only
/// logged.
#[derive(Default)]
pub(super) struct ChatModes {
    /// `None` in tests that need no file.
    path: Option<PathBuf>,
    chats: Mutex<BTreeMap<String, ChatMode>>,
}

impl ChatModes {
    /// The entries of `chats`, the home chats of the members.
    pub(super) fn open(data_dir: &Path, chats: &HashSet<&str>) -> Self {
        let path = data_dir.join(FILE_NAME);
        let read = std::fs::read(&path).and_then(|bytes| Ok(serde_json::from_slice(&bytes)?));
        let mut file: File = read.unwrap_or_else(|error| {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!("[crew-asking] the modes of the chats could not be read: {error}");
            }
            File::default()
        });
        file.chats.retain(|chat, _| chats.contains(chat.as_str()));
        Self {
            path: Some(path),
            chats: Mutex::new(file.chats),
        }
    }

    pub(super) fn get(&self, chat: &str) -> Option<ChatMode> {
        self.chats.lock().get(chat).cloned()
    }

    /// Keep `mode` for `chat`. Small and rare: it writes on a change only.
    pub(super) fn put(&self, chat: &str, mode: ChatMode) {
        let mut chats = self.chats.lock();
        if chats.get(chat) == Some(&mode) {
            return;
        }
        chats.insert(chat.to_string(), mode);
        let Some(path) = &self.path else {
            return;
        };
        let file = File {
            chats: chats.clone(),
        };
        let written = serde_json::to_vec_pretty(&file)
            .map_err(std::io::Error::from)
            .and_then(|bytes| atomic_file::replace_private(path, &bytes));
        if let Err(error) = written {
            log::warn!("[crew-asking] the mode of a chat could not be saved: {error}");
        }
    }
}

#[cfg(test)]
#[path = "chat_modes_tests.rs"]
mod tests;
