//! What makes "Ask me first" true. An agent may start in a mode that acts
//! without asking: Claude in the user's `permissions.defaultMode`, Codex and
//! Cursor in one that reviews itself, Devin in one that accepts edits. It then
//! sends no request, so no approval rule, guard or question ever sees the
//! action.
//!
//! So before every turn of a member set to "Ask me first" the host sets the
//! mode of its chat ([`before_turn`]). It sets it each time, also when the
//! record already names it: an agent that reopened a chat, or took it over on
//! another account, picks its own mode again and the record does not say so.
//!
//! The mode is the one the user chose for the member. Without one it is the
//! best asking mode the chat offers. A chat that someone put in a stricter
//! mode keeps it. A turn whose mode cannot be set is refused ([`CannotAsk`]).
//! A member set to "Just do it" is left alone.
//!
//! An agent that offers no asking mode, but one that asks for some things,
//! runs in that one, and an agent whose modes say nothing keeps its own. The
//! Crew view says how much each member asks ([`AsksView`]), and says nothing
//! where the host does not know.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use agent_client_protocol::schema::v1::{SessionConfigOption, SessionModeState};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};

use super::model::{CrewMember, CrewState, MemberBrain};
use super::store::CrewStore;
use crate::acp::approval_reach::{
    approval_options_reach, asking_rank, is_mode_id, is_mode_option, is_read_only, known_reach,
    registry_id, value_text, ASKS, NEVER_ASKS,
};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::ConfigOptionValue;
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::session_payload::SessionControls;
use crate::acp::AcpManager;
use crate::logging::redact_session_id;

/// How long an agent may take to switch its mode.
const SET_LIMIT: Duration = Duration::from_secs(30);

/// The mode the host picks on each agent whose modes it knows, as long as no
/// mode is chosen. Only for the view: a turn reads what the chat offers.
const PICKED_ON: [(&str, &str); 5] = [
    ("antigravity-acp", "default"),
    ("claude-acp", "default"),
    ("codex-acp", "read-only"),
    ("cursor", "ask"),
    ("devin", "ask"),
];

/// Why a turn of a member set to "Ask me first" did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CannotAsk {
    /// The member's name.
    pub member: String,
    pub why: CannotAskWhy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CannotAskWhy {
    /// Every mode the agent offers acts without asking.
    NoAskingMode,
    /// The agent did not switch to this mode.
    NotSet(String),
    /// The modes of the chat could not be read.
    Unreadable,
}

impl CannotAsk {
    /// The error code a refused turn carries.
    pub const CODE: &'static str = "CREW_CANNOT_ASK_FIRST";
}

impl std::fmt::Display for CannotAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let member = &self.member;
        write!(
            f,
            "{member} is set to \"Ask me first\", so this was not sent: "
        )?;
        match &self.why {
            CannotAskWhy::NoAskingMode => write!(
                f,
                "every mode of {member}'s agent acts without asking. Pick another agent for \
                 {member}, or set {member} to \"Just do it\"."
            ),
            CannotAskWhy::NotSet(mode) => write!(
                f,
                "{member}'s agent did not switch to its {mode} mode. Send it again. If that does \
                 not help, choose another mode for {member}."
            ),
            CannotAskWhy::Unreadable => write!(
                f,
                "Troupe could not read which modes {member}'s chat has. Send it again."
            ),
        }
    }
}

impl std::error::Error for CannotAsk {}

/// How much an agent asks before it acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AskLevel {
    /// It asks before it changes anything, except for what the user allowed.
    First,
    /// It changes some things unasked: files, or what it judges safe.
    Some,
    Never,
}

/// How much a chat asks, and the mode that makes it so.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asks {
    pub level: AskLevel,
    pub mode: String,
    /// The agent only answers or plans in this mode: it changes nothing, also
    /// when the user agrees.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
}

impl Asks {
    /// What a chat in `mode` does under the options of `brain`; `None` when
    /// the host does not know the mode.
    fn of(mode: &str, brain: &MemberBrain) -> Option<Self> {
        let reach = known_reach(mode)?.max(approval_options_reach(&brain.config_options));
        let level = match reach {
            ASKS => AskLevel::First,
            NEVER_ASKS => AskLevel::Never,
            _ => AskLevel::Some,
        };
        Some(Self {
            level,
            mode: mode.to_string(),
            read_only: is_read_only(mode),
        })
    }
}

/// What the Crew view says about asking.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AsksView {
    /// Members set to "Ask me first", by id. One whose agent the host cannot
    /// judge is left out.
    pub members: BTreeMap<String, Asks>,
    /// What a new member set to "Ask me first" with no mode chosen does, by
    /// the registry id of its agent. An agent that is not here is not known.
    pub agents: BTreeMap<&'static str, Asks>,
}

/// What a member's chat did at its last turn.
struct Seen {
    chat: String,
    chosen: Option<String>,
    asks: Option<Asks>,
}

/// What the host learned about its members' chats since it started.
#[derive(Default)]
pub(super) struct Asking {
    seen: Mutex<HashMap<String, Seen>>,
    /// The modes a chat opened with, for a host that keeps no history.
    opened: Mutex<HashMap<String, Modes>>,
}

impl Asking {
    pub(super) fn view(&self, state: &CrewState) -> AsksView {
        let seen = self.seen.lock();
        let members = state.members.iter().filter_map(|member| {
            let asks = asks_of(member, seen.get(&member.id))?;
            Some((member.id.clone(), asks))
        });
        let unset = MemberBrain::default();
        let agents = PICKED_ON.iter().filter_map(|(agent, mode)| {
            let asks = Asks::of(mode, &unset)?;
            Some((*agent, asks))
        });
        AsksView {
            members: members.collect(),
            agents: agents.collect(),
        }
    }

    fn note(&self, member: &str, seen: Seen) {
        self.seen.lock().insert(member.to_string(), seen);
    }
}

/// How much `member` asks: as its last turn showed, or as its record says
/// before there was one.
fn asks_of(member: &CrewMember, seen: Option<&Seen>) -> Option<Asks> {
    if member.approvals != SubagentApprovals::Ask {
        return None;
    }
    let brain = &member.brain;
    let chosen = chosen_mode(brain, None);
    let current =
        seen.filter(|seen| Some(&seen.chat) == member.chat_id.as_ref() && seen.chosen == chosen);
    if let Some(seen) = current {
        return seen.asks.clone();
    }
    let agent = registry_id(&brain.agent_id);
    let picked = || PICKED_ON.iter().find(|(id, _)| *id == agent);
    match &chosen {
        Some(mode) => Asks::of(mode, brain),
        None => Asks::of(picked()?.1, brain),
    }
}

/// The mode the user chose for the member. An agent may take its mode as a
/// config option; `option` is its id when it is not `mode`.
fn chosen_mode(brain: &MemberBrain, option: Option<&str>) -> Option<String> {
    let by_option = brain
        .config_options
        .iter()
        .find(|(id, _)| is_mode_id(id) || option == Some(id.as_str()));
    by_option
        .map(|(_, value)| value.clone())
        .or_else(|| brain.mode.clone())
}

/// The modes a chat offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Modes {
    /// Set by this config option; `None` for an agent with session modes.
    option: Option<String>,
    offered: Vec<String>,
    /// The mode the chat is in, the strictest first where the agent reports
    /// two that differ: only one of them may be up to date.
    current: Vec<String>,
}

fn texts<'a>(list: Option<&'a Value>, key: &'a str) -> impl Iterator<Item = String> + 'a {
    let list = list.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(move |entry| entry[key].as_str().map(str::to_string))
}

impl Modes {
    /// `modes` and `options` as the agent reports them. An agent may report
    /// its mode both as a mode and as an option.
    fn read(modes: Option<&Value>, options: Option<&Value>) -> Self {
        let options = options.and_then(Value::as_array).into_iter().flatten();
        let option = options.into_iter().find(|option| is_mode_option(option));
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
        let current_mode = modes.and_then(|modes| modes["currentModeId"].as_str());
        let current_option = option.map(|option| value_text(&option["currentValue"]));
        let mut current: Vec<String> = [current_option, current_mode]
            .into_iter()
            .flatten()
            .filter(|mode| !mode.is_empty())
            .map(str::to_string)
            .collect();
        current.sort_by_key(|mode| {
            let reach = known_reach(mode).unwrap_or(NEVER_ASKS);
            (reach, !is_read_only(mode))
        });
        Self {
            option: option
                .filter(|_| set_by_option)
                .and_then(|option| option["id"].as_str())
                .map(str::to_string),
            offered: if set_by_option { by_option() } else { by_mode },
            current,
        }
    }

    fn of_controls(controls: &SessionControls) -> Self {
        Self::read(controls.modes.as_ref(), controls.config_options.as_ref())
    }

    /// The mode to put the chat in. A chat whose modes the host knows nothing
    /// about keeps its own; `Ok(None)` when it names none.
    fn pick(&self, chosen: Option<&str>) -> Result<Option<String>, CannotAskWhy> {
        let offers =
            |mode: &str| self.offered.is_empty() || self.offered.iter().any(|id| id == mode);
        let chosen = chosen.filter(|mode| offers(mode));
        let most = chosen.map_or(Some(ASKS), known_reach);
        let now = self.current.first().filter(|mode| offers(mode));
        let is_chosen = self
            .current
            .iter()
            .any(|mode| Some(mode.as_str()) == chosen);
        if let (Some(mode), false) = (now, is_chosen) {
            let reach = known_reach(mode);
            if reach.is_some_and(|reach| most.is_some_and(|most| reach <= most)) {
                return Ok(Some(mode.clone()));
            }
        }
        if let Some(mode) = chosen {
            let has_modes = !self.offered.is_empty() || !self.current.is_empty();
            return Ok(has_modes.then(|| mode.to_string()));
        }
        let asking = self
            .offered
            .iter()
            .filter_map(|id| Some((asking_rank(id)?, id)));
        if let Some((_, mode)) = asking.min() {
            return Ok(Some(mode.clone()));
        }
        let some = self
            .offered
            .iter()
            .filter_map(|id| Some((known_reach(id)?, id)));
        if let Some((_, mode)) = some.filter(|(reach, _)| *reach < NEVER_ASKS).min() {
            return Ok(Some(mode.clone()));
        }
        let never = |mode: &str| known_reach(mode) == Some(NEVER_ASKS);
        let runs_unasked = match self.current.first() {
            Some(mode) => never(mode),
            None => !self.offered.is_empty() && self.offered.iter().all(|id| never(id)),
        };
        if runs_unasked {
            return Err(CannotAskWhy::NoAskingMode);
        }
        Ok(now.cloned())
    }
}

/// Set `mode` on the chat, the way its agent takes it.
async fn set(
    acp: &AcpManager,
    agent: &AgentId,
    chat: &SessionId,
    modes: &Modes,
    mode: &str,
) -> Result<(), String> {
    let mode = mode.to_string();
    let setting = async {
        match &modes.option {
            Some(option) => acp
                .set_config_option(
                    agent,
                    chat.clone(),
                    option.clone(),
                    ConfigOptionValue::Text(mode),
                )
                .await
                .map(|_| ()),
            None => acp.set_mode(agent, chat.clone(), mode).await,
        }
    };
    tokio::time::timeout(SET_LIMIT, setting)
        .await
        .unwrap_or_else(|_| Err("the agent did not answer".to_string()))
}

impl CrewStore {
    /// The modes of `chat` as its record has them now.
    async fn chat_modes(&self, acp: &AcpManager, chat: &SessionId) -> Result<Modes, CannotAskWhy> {
        let Some(persistence) = acp.persistence() else {
            let opened = self.asking.opened.lock();
            return Ok(opened.get(&chat.0).cloned().unwrap_or_default());
        };
        // A chat that was just opened is recorded by a writer that may still
        // be on its way.
        let flushed = persistence.flush_session(&chat.0).await.is_ok();
        let controls = persistence
            .last_controls_async(&chat.0)
            .await
            .map_err(|_| CannotAskWhy::Unreadable)?;
        let modes = controls.as_ref().map(Modes::of_controls);
        if !flushed && modes.is_none() {
            return Err(CannotAskWhy::Unreadable);
        }
        Ok(modes.unwrap_or_default())
    }

    /// Put `chat` of `member` in the mode "Ask me first" stands for, and keep
    /// what that means for the view.
    async fn ask_first(
        &self,
        acp: &AcpManager,
        member: &CrewMember,
        agent: &AgentId,
        chat: &SessionId,
        modes: Result<Modes, CannotAskWhy>,
    ) -> Result<(), CannotAsk> {
        let refuse = |why: CannotAskWhy| {
            log::warn!(
                "[crew-asking] member {} cannot ask first in chat {}: {why:?}",
                member.id,
                redact_session_id(&chat.0)
            );
            CannotAsk {
                member: member.name.clone(),
                why,
            }
        };
        let modes = modes.map_err(refuse)?;
        let chosen = chosen_mode(&member.brain, modes.option.as_deref());
        let mode = modes.pick(chosen.as_deref()).map_err(refuse)?;
        if let Some(mode) = &mode {
            if let Err(error) = set(acp, agent, chat, &modes, mode).await {
                log::warn!(
                    "[crew-asking] the agent of member {} refused a mode: {}",
                    member.id,
                    crate::acp::limit_runtime::scrub(&error, chat)
                );
                // Nothing is looser than a mode that never asks.
                if known_reach(mode) != Some(NEVER_ASKS) {
                    return Err(refuse(CannotAskWhy::NotSet(mode.clone())));
                }
            }
        }
        let asks = mode.and_then(|mode| Asks::of(&mode, &member.brain));
        if asks.is_none() {
            log::info!(
                "[crew-asking] the host cannot tell how much member {} asks",
                member.id
            );
        }
        let seen = Seen {
            chat: chat.0.clone(),
            chosen: chosen_mode(&member.brain, None),
            asks,
        };
        self.asking.note(&member.id, seen);
        self.announce_asks();
        Ok(())
    }

    /// Set the mode of a chat that was just opened for `member`, so the chat
    /// shows it before the first turn. A failure is not final: the turn tries
    /// again and is refused if it fails too.
    pub(super) async fn opened_chat(
        &self,
        acp: &AcpManager,
        member: &CrewMember,
        agent: &AgentId,
        chat: &SessionId,
        modes: Option<SessionModeState>,
        options: Option<Vec<SessionConfigOption>>,
    ) {
        let mut modes = Modes::read(
            modes.map(|modes| json!(modes)).as_ref(),
            options.map(|options| json!(options)).as_ref(),
        );
        // It was set a moment ago; the agent's answer still names its start
        // mode.
        if let Some(chosen) = chosen_mode(&member.brain, modes.option.as_deref()) {
            modes.current = vec![chosen];
        }
        if acp.persistence().is_none() {
            let mut opened = self.asking.opened.lock();
            opened.insert(chat.0.clone(), modes.clone());
        }
        if member.approvals == SubagentApprovals::Ask {
            let _ = self.ask_first(acp, member, agent, chat, Ok(modes)).await;
        }
    }

    /// Whether `chat` is the home chat of a member set to "Ask me first".
    #[must_use]
    pub fn chat_asks_first(&self, chat: &str) -> bool {
        self.asking_member(chat).is_some()
    }

    fn asking_member(&self, chat: &str) -> Option<CrewMember> {
        let id = self.member_of_chat(chat)?;
        let state = self.state();
        let member = state.member(id.as_str())?;
        (member.approvals == SubagentApprovals::Ask).then(|| member.clone())
    }
}

/// Call right before the agent gets a turn, with the turn claimed, so no other
/// turn runs in the chat. A chat that is no member's costs one index lookup.
pub async fn before_turn(
    acp: &AcpManager,
    agent: &AgentId,
    chat: &SessionId,
) -> Result<(), CannotAsk> {
    let Some(store) = super::installed() else {
        return Ok(());
    };
    let Some(member) = store.asking_member(&chat.0) else {
        return Ok(());
    };
    let modes = store.chat_modes(acp, chat).await;
    store.ask_first(acp, &member, agent, chat, modes).await
}

#[cfg(test)]
#[path = "asking_tests.rs"]
mod asking_tests;
