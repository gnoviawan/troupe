//! What makes "Ask me first" true. An agent may start in a mode that acts
//! without asking: Claude in the user's `permissions.defaultMode`, Codex and
//! Cursor in one that reviews itself, Goose in one that approves everything.
//! It then sends no request, so no approval rule, guard or question ever sees
//! the action.
//!
//! So before every turn of a member's chat the host puts the chat in the mode
//! its setting stands for ([`before_turn`]). For a member that asks it sets
//! the mode each time, also when the record already names it: an agent that
//! reopened a chat, or took it over on another account, picks its own mode
//! again and the record does not say so.
//!
//! [`super::chat_modes`] picks the mode. A mode chosen for the member applies
//! from its next turn, except one that never asks: "Ask me first" wins over
//! it. Without a choice it is the best asking mode the chat offers.
//! What someone picked in the chat stays while it asks as much. On "Just do
//! it" the chat gets back the mode it had before the host made it stricter.
//! A turn that must ask and whose mode cannot be set is refused
//! ([`CannotAsk`]).
//!
//! A group that has its members ask first overrules all of that for its own
//! turns, and for every turn that goes on with them
//! ([`turn_asks_for`]). Then only a mode that asks about everything counts,
//! and the member's own mode comes back at its next own turn. When the agent
//! does not take that mode back, the chat stays in the stricter one and the
//! view says so ([`NotSet`]). Outside a group the same holds for what a teammate
//! that asks first handed over, however many hands it went through, and for
//! everything in the chat a member has for its own ideas.
//!
//! Claude also runs what the user allowed in its own settings files without a
//! request, in every mode. So the session of a chat that must ask is held to
//! rules that make it ask ([`crate::acp::manager::AskRules`]), and reopened
//! when it has others. Those rules also stop the user's hooks, so before the
//! next own turn of a member on "Just do it" the session goes back to rules
//! that do not. Every chat of a member is opened without Claude's own timers:
//! work they start later would count for the wrong turn.
//!
//! An agent that offers no asking mode, but one that asks for some things,
//! runs in that one, an agent that is known to ask about nothing does not run,
//! and an agent whose modes the host cannot judge keeps its own. The Crew view
//! says how much each member asks ([`AsksView`]), and says nothing where the
//! host does not know.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::{SessionConfigOption, SessionModeState};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::json;

pub use super::cannot_ask::{CannotAsk, CannotAskWhy};
use super::chat_modes::{decide, ChatModes, Modes, Needs};
use super::model::{CrewGroup, CrewMember, CrewState, MemberBrain};
use super::place::Place;
use super::rooms::{may_be_unseen, open_work_asks_for, turn_asks_for, AsksFor};
use super::session_asking::option_after_switch;
use super::store::CrewStore;
use crate::acp::approval_reach::{
    approval_options_reach, is_listed, is_mode_id, is_opencode, listed_agents, mode_option_value,
    mode_reach_on, rating, registry_id, unset_mode, ASKS, NEVER_ASKS,
};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::{AskRules, ConfigOptionValue, NoAskRules};
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::AcpManager;
use crate::logging::redact_session_id;
use crate::web::prompt_turn::TurnOrigin;

/// How long an agent may take to switch its mode. The user waits for it.
const SET_LIMIT: Duration = Duration::from_secs(10);

/// The registry id of the one agent that takes ask rules.
const CLAUDE: &str = "claude-acp";

/// How much an agent asks before it acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AskLevel {
    /// It asks before it changes anything, except for what the user allowed.
    First,
    /// It changes some things unasked: files, or what it judges safe. Also an
    /// agent that says that it asks where nothing else shows that it does, and
    /// one whose sub-agents run everything unasked after a yes to start them.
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
    /// The user's own hooks do not run while the chat asks, also none that
    /// would refuse a call.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hooks_off: bool,
}

impl Asks {
    /// What a chat of `agent` in `mode` does under the options of `brain`;
    /// `None` when the host cannot judge the mode. What an agent says about
    /// itself is not enough to say that it asks first, nor is asking when its
    /// sub-agents do not, and the name of a mode says nothing.
    fn of(agent: &str, mode: &str, brain: &MemberBrain) -> Option<Self> {
        let rating = rating(agent, mode)?;
        let reach = approval_options_reach(&brain.config_options);
        let level = match rating.reach.max(reach) {
            NEVER_ASKS => AskLevel::Never,
            ASKS if rating.shown => AskLevel::First,
            ASKS if !is_listed(agent) => return None,
            _ => AskLevel::Some,
        };
        Some(Self {
            level,
            mode: mode.to_string(),
            read_only: rating.read_only && rating.shown,
            hooks_off: registry_id(agent) == CLAUDE && level != AskLevel::Never,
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
    /// Where it never asks, its turns are refused.
    pub agents: BTreeMap<&'static str, Asks>,
    /// How much each member asks in the turns of a group set to "Ask me
    /// first", by group id and member id. Here also for a member that is on
    /// "Just do it" itself. One whose agent the host cannot judge is left out.
    /// `read_only` is set too where only the agent itself says so.
    pub groups: BTreeMap<String, BTreeMap<String, Asks>>,
    /// Members on "Just do it" whose own mode could not be set, by id.
    #[serde(rename = "ownModeNotSet", skip_serializing_if = "BTreeMap::is_empty")]
    pub own_mode_not_set: BTreeMap<String, NotSet>,
    /// Members on "Just do it" whose own turns run without the user's hooks,
    /// by id: their chat asked before and could not be opened again.
    #[serde(rename = "hooksStillOff", skip_serializing_if = "Vec::is_empty")]
    pub hooks_still_off: Vec<String>,
}

/// A chat that is not in the mode its member is set to, because its agent did
/// not take it. The host tries again at each turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotSet {
    /// The mode the chat is in, as far as the host knows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub wanted: String,
}

/// What a member's chat did at its last turn of one kind.
struct Seen {
    chosen: Option<String>,
    asks: Option<Asks>,
}

/// The same for the two kinds of turns a chat may have.
#[derive(Default)]
struct SeenTurns {
    own: Option<Seen>,
    /// Of a group that asks.
    for_group: Option<Seen>,
}

/// What the host learned about its members' chats since it started, by chat
/// id: a member has more than one, and what one did says nothing about another.
#[derive(Default)]
pub(super) struct Asking {
    seen: Mutex<HashMap<String, SeenTurns>>,
    not_set: Mutex<HashMap<String, NotSet>>,
    /// Those that stay without the user's hooks on "Just do it".
    hooks_still_off: Mutex<HashSet<String>>,
    /// The chats a turn of an asking group is about to start in.
    starting: Mutex<HashSet<String>>,
    /// The modes of a chat, for a host that keeps no history.
    opened: Mutex<HashMap<String, Modes>>,
    modes: ChatModes,
}

impl Asking {
    pub(super) fn open(data_dir: &Path, state: &CrewState) -> Self {
        let personal = state.members.iter().filter_map(|m| m.chat_id.as_ref());
        let placed = state.place_chats.iter().map(|chat| &chat.chat_id);
        let kept = state.retained_chats.iter().map(|chat| &chat.chat_id);
        let chats = personal.chain(placed).chain(kept);
        let chats: HashSet<&str> = chats.map(String::as_str).collect();
        Self {
            modes: ChatModes::open(data_dir, &chats),
            ..Self::default()
        }
    }

    pub(super) fn view(&self, state: &CrewState) -> AsksView {
        let seen = self.seen.lock();
        let members = state.members.iter().filter_map(|member| {
            if member.approvals != SubagentApprovals::Ask {
                return None;
            }
            let turns = member.chat_id.as_ref().and_then(|chat| seen.get(chat));
            let asks = asks_of(member, turns.and_then(|turns| turns.own.as_ref()), may_ask)?;
            Some((member.id.clone(), asks))
        });
        let unset = MemberBrain::default();
        let agents = listed_agents().filter_map(|agent| {
            let asks = Asks::of(agent, unset_mode(agent)?, &unset)?;
            Some((agent, asks))
        });
        let not_set = self.not_set.lock();
        // One that asks now no longer wants its own mode.
        let own = state.members.iter();
        let own = own.filter(|member| member.approvals != SubagentApprovals::Ask);
        let off = self.hooks_still_off.lock();
        let without_hooks = own.clone().filter(|member| {
            let chat = member.chat_id.as_ref();
            chat.is_some_and(|chat| off.contains(chat))
        });
        let hooks_still_off = without_hooks.map(|member| member.id.clone()).collect();
        let not_set = own.filter_map(|member| {
            let not_set = not_set.get(member.chat_id.as_ref()?)?;
            Some((member.id.clone(), not_set.clone()))
        });
        AsksView {
            members: members.collect(),
            agents: agents.collect(),
            groups: groups_ask(&seen, state),
            own_mode_not_set: not_set.collect(),
            hooks_still_off,
        }
    }

    fn note(&self, chat: &str, for_group: bool, seen: Seen) {
        let mut all = self.seen.lock();
        let turns = all.entry(chat.to_string()).or_default();
        if for_group {
            turns.for_group = Some(seen);
        } else {
            turns.own = Some(seen);
        }
    }

    /// Answers whether that is news.
    fn note_not_set(&self, chat: &str, not_set: Option<NotSet>) -> bool {
        let mut all = self.not_set.lock();
        let Some(not_set) = not_set else {
            return all.remove(chat).is_some();
        };
        all.insert(chat.to_string(), not_set.clone()) != Some(not_set)
    }

    /// Answers whether that is news.
    fn note_hooks(&self, chat: &str, still_off: bool) -> bool {
        let mut all = self.hooks_still_off.lock();
        if still_off {
            all.insert(chat.to_string())
        } else {
            all.remove(chat)
        }
    }

    /// `chat` was deleted.
    pub(super) fn forget(&self, chat: &str) {
        self.seen.lock().remove(chat);
        self.not_set.lock().remove(chat);
        self.hooks_still_off.lock().remove(chat);
        self.opened.lock().remove(chat);
    }
}

/// How much the members of each group that asks do so there.
fn groups_ask(
    seen: &HashMap<String, SeenTurns>,
    state: &CrewState,
) -> BTreeMap<String, BTreeMap<String, Asks>> {
    let asking = state.groups.iter();
    let asking = asking.filter(|group| group.approvals != SubagentApprovals::AllowAll);
    let in_group = |group: &CrewGroup| -> BTreeMap<String, Asks> {
        let place = Place::Group {
            id: group.id.clone(),
        };
        let members = group.members.iter().filter_map(|id| state.member(id));
        let asks = members.filter_map(|member| {
            let chat = state.chat_in(member, &place);
            let turns = chat.and_then(|chat| seen.get(chat));
            let seen = turns.and_then(|turns| turns.for_group.as_ref());
            let mut asks = asks_of(member, seen, asks_first)?;
            // A group counts on what its members get done, so here the word
            // of the agent is enough to warn that this one only answers.
            let rating = rating(registry_id(&member.brain.agent_id), &asks.mode);
            asks.read_only = rating.is_some_and(|rating| rating.read_only);
            Some((member.id.clone(), asks))
        });
        asks.collect()
    };
    asking
        .map(|group| (group.id.clone(), in_group(group)))
        .collect()
}

/// How much `member` asks: as the last turn of its chat showed, or as its
/// record says before there was one. `counts` tells for an agent and a mode
/// chosen for the member whether that mode is used.
fn asks_of(
    member: &CrewMember,
    seen: Option<&Seen>,
    counts: impl Fn(&str, &str) -> bool,
) -> Option<Asks> {
    let brain = &member.brain;
    let chosen = chosen_mode(brain, None);
    if let Some(seen) = seen.filter(|seen| seen.chosen == chosen) {
        return seen.asks.clone();
    }
    let agent = registry_id(&brain.agent_id);
    let used = chosen.as_deref().filter(|mode| counts(agent, mode));
    let mode = used.or_else(|| unset_mode(agent))?;
    Asks::of(agent, mode, brain)
}

/// Whether a mode chosen for a member counts while the member asks.
fn may_ask(agent: &str, mode: &str) -> bool {
    rating(agent, mode).is_none_or(|rating| rating.reach < NEVER_ASKS)
}

/// The same in the turns of a group that asks.
fn asks_first(agent: &str, mode: &str) -> bool {
    rating(agent, mode).is_some_and(|rating| rating.reach == ASKS)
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

/// The agent did not go to a mode.
#[derive(Debug)]
pub(super) struct NotSwitched {
    why: String,
    /// The mode it reports instead, when it took the switch.
    stays_in: Option<String>,
}

/// Put `chat` in `mode`, the way its agent takes it, and check that the agent
/// says so too. Where the chat must ask, another mode that asks as much will do
/// as well. Answers the mode the chat is in then.
pub(super) async fn switch(
    acp: &AcpManager,
    agent: &AgentId,
    chat: &SessionId,
    modes: &Modes,
    mode: &str,
    must_ask: bool,
) -> Result<String, NotSwitched> {
    let setting = async {
        let Some(option) = &modes.option else {
            return acp.switch_mode(agent, chat.clone(), mode.to_string()).await;
        };
        let value = ConfigOptionValue::Text(mode.to_string());
        let set = acp
            .switch_option(agent, chat.clone(), option.clone(), value)
            .await?;
        let options = set.options.map(|options| json!(options));
        // An agent may answer without its options. Then what it said before
        // the answer counts.
        Ok(match options.as_ref().and_then(mode_option_value) {
            Some(mode) => vec![mode.to_string()],
            None => set.reported,
        })
    };
    let reported: Vec<String> = tokio::time::timeout(SET_LIMIT, setting)
        .await
        .unwrap_or_else(|_| Err("the agent did not answer".to_string()))
        .map_err(|why| NotSwitched {
            why,
            stays_in: None,
        })?;
    let is_told = reported.iter().any(|told| told == mode);
    let is_wrong = |other: &String| other != mode && (!must_ask || is_looser(modes, mode, other));
    if let Some(other) = reported.iter().find(|other| is_wrong(other)) {
        return Err(NotSwitched {
            why: format!("the agent is in {other} instead"),
            stays_in: Some(other.clone()),
        });
    }
    // One of two reports may be old, so the mode asked for counts if it is
    // among them.
    let other = reported.into_iter().next().filter(|_| !is_told);
    Ok(other.unwrap_or_else(|| mode.to_string()))
}

/// Whether a chat that should be in `mode` and whose agent reports `other`
/// asks less than it should, as far as the host knows.
fn is_looser(modes: &Modes, mode: &str, other: &str) -> bool {
    let reported = modes.reach(other).unwrap_or(NEVER_ASKS);
    other != mode && reported > modes.reach(mode).unwrap_or(ASKS)
}

/// What a turn needs, and why.
struct Turn {
    needs: Needs,
    /// Set for [`Needs::AskingGroup`].
    asks_for: Option<AsksFor>,
    /// Not a turn yet: the chat was just opened.
    opened: bool,
}

/// A turn of an asking group that is about to start in a chat of a member.
/// Until it is dropped nobody without the right to approve loosens the mode of
/// that chat; from then on the work the chat does says so.
pub struct AskingTurn {
    store: Arc<CrewStore>,
    chat: String,
}

impl AskingTurn {
    fn begin(store: &Arc<CrewStore>, chat: &str) -> Self {
        store.asking.starting.lock().insert(chat.to_string());
        Self {
            store: Arc::clone(store),
            chat: chat.to_string(),
        }
    }
}

impl Drop for AskingTurn {
    fn drop(&mut self) {
        self.store.asking.starting.lock().remove(&self.chat);
    }
}

impl CrewStore {
    /// The modes of `chat` as its record has them now.
    async fn chat_modes(
        &self,
        acp: &AcpManager,
        agent: &str,
        chat: &SessionId,
    ) -> Result<Modes, CannotAskWhy> {
        let Some(persistence) = acp.persistence() else {
            let opened = self.asking.opened.lock();
            return Ok(opened.get(&chat.0).cloned().unwrap_or_default());
        };
        // A chat that was just opened is recorded by a writer that may still
        // be on its way.
        let flushed = persistence.flush_session(&chat.0).await.is_ok();
        let controls = acp.controls_of(chat).await;
        let controls = controls.map_err(|_| CannotAskWhy::Unreadable)?;
        let modes = controls
            .as_ref()
            .map(|controls| Modes::of_controls(agent, controls));
        if !flushed && modes.is_none() {
            return Err(CannotAskWhy::Unreadable);
        }
        Ok(modes.unwrap_or_default())
    }

    /// Put `chat` of `member` in the mode this turn needs, and keep what that
    /// means for the view.
    async fn prepare_chat(
        &self,
        acp: &AcpManager,
        member: &CrewMember,
        agent: &AgentId,
        chat: &SessionId,
        modes: Result<Modes, CannotAskWhy>,
        turn: Turn,
    ) -> Result<(), CannotAsk> {
        let Turn {
            needs,
            asks_for,
            opened,
        } = turn;
        let must_ask = needs != Needs::Own { asks: false };
        let refuse = |why: CannotAskWhy| {
            log::warn!(
                "[crew-asking] member {} cannot ask first in chat {}: {why:?}",
                member.id,
                redact_session_id(&chat.0)
            );
            CannotAsk {
                member: member.name.clone(),
                asks_for: asks_for.clone(),
                member_asks: member.approvals == SubagentApprovals::Ask,
                why,
            }
        };
        if !must_ask {
            self.let_hooks_run(acp, member, agent, chat).await;
        }
        let modes = match modes {
            Ok(modes) => modes,
            Err(why) if must_ask => return Err(refuse(why)),
            Err(_) => {
                self.note_owed(member, chat);
                return Ok(());
            }
        };
        let chosen = chosen_mode(&member.brain, modes.option.as_deref());
        let memory = self.asking.modes.get(&chat.0);
        let decision = decide(&modes, chosen.as_deref(), memory.as_ref(), needs, opened);
        // Nobody asked for this work, so the mode that asks most is not enough,
        // and neither is a mode of an unknown agent that is only named `ask`.
        let has_to_be_known = asks_for == Some(AsksFor::Alone);
        let is_known = |mode: Option<&str>| !has_to_be_known || modes.is_known_to_ask(mode);
        let decision = match decision {
            Ok(decision) if !is_known(decision.mode.as_deref()) => Err(CannotAskWhy::NotKnownToAsk),
            Ok(decision) => Ok(decision),
            Err(_) if modes.offers_unknown() => Err(CannotAskWhy::UnclearModes),
            Err(_) => Err(CannotAskWhy::NoAskingMode),
        };
        let decision = match decision {
            Ok(decision) => decision,
            Err(why) => {
                // Seen, so that a mode chosen for the member meanwhile counts
                // as new once it may act without asking.
                let seen = memory.or_else(|| opened.then(|| modes.as_opened()));
                self.asking.modes.put(&chat.0, seen.unwrap_or_default());
                if is_opencode(&modes.agent) {
                    // The list of agents says that OpenCode can ask; this one
                    // cannot.
                    for for_group in [false, true] {
                        let seen = Seen {
                            chosen: chosen_mode(&member.brain, None),
                            asks: Asks::of(&modes.agent, "build", &member.brain),
                        };
                        self.asking.note(&chat.0, for_group, seen);
                    }
                    self.announce_asks();
                }
                return Err(refuse(why));
            }
        };
        if must_ask {
            let rules = AskRules::for_mode(&modes.agent, decision.mode.as_deref());
            let held = acp.hold_ask_rules(agent, chat, rules).await;
            held.map_err(|no| refuse(no_ask_rules(no, chat)))?;
        }
        // Also after a reopen that failed: one before it may have worked, for a
        // turn that was stopped.
        let lost_mode = acp.lost_mode(chat);
        if let Some(during) = decision.during {
            self.asking.modes.put(&chat.0, during);
        }
        let mut after = decision.after;
        // The mode the chat is in from here on, if the host set one.
        let mut set = None;
        let mut turned_on = None;
        if let Some(mode) = decision.mode.as_ref().or(lost_mode.as_ref()) {
            let now = match switch(acp, agent, chat, &modes, mode, must_ask).await {
                Ok(now) => now,
                Err(not) => {
                    log::warn!(
                        "[crew-asking] the agent of member {} did not take a mode: {}",
                        member.id,
                        crate::acp::limit_runtime::scrub(&not.why, chat)
                    );
                    if must_ask {
                        return Err(refuse(CannotAskWhy::NotSet(mode.clone())));
                    }
                    // On "Just do it" it is tried again at the next turn:
                    // nothing was remembered.
                    let not_set = NotSet {
                        mode: not.stays_in.or_else(|| modes.current.first().cloned()),
                        wanted: mode.clone(),
                    };
                    self.show_not_set(chat, Some(not_set));
                    return Ok(());
                }
            };
            if let Some(opened) = self.asking.opened.lock().get_mut(&chat.0) {
                opened.current = vec![now.clone()];
            }
            // Its own mode in place of the one asked for is no pick of a
            // person.
            after.set = Some(now.clone());
            set = Some(now);
            if must_ask {
                let option = option_after_switch(acp, agent, chat).await;
                turned_on = option.map_err(|_| refuse(CannotAskWhy::Unreadable))?;
            }
        }
        self.asking.modes.put(&chat.0, after);
        // As the agent has it now: the chat may have been reopened above.
        let never_asks = if must_ask && !opened {
            let now = self.chat_modes(acp, &modes.agent, chat).await;
            now.map_err(refuse)?.never_asks
        } else {
            modes.never_asks
        };
        if let Some(option) = never_asks.or(turned_on).filter(|_| must_ask) {
            let is_saved = saves_an_option_that_never_asks(member, &option);
            return Err(refuse(if is_saved {
                CannotAskWhy::SavedOptionNeverAsks(option)
            } else {
                CannotAskWhy::OptionNeverAsks(option)
            }));
        }
        if !must_ask {
            self.show_not_set(chat, None);
            return Ok(());
        }
        let asks = set.and_then(|mode| Asks::of(&modes.agent, &mode, &member.brain));
        if asks.is_none() {
            log::info!(
                "[crew-asking] the host cannot tell how much member {} asks",
                member.id
            );
        }
        let seen = Seen {
            chosen: chosen_mode(&member.brain, None),
            asks,
        };
        let for_group = needs == Needs::AskingGroup;
        self.asking.note(&chat.0, for_group, seen);
        if !for_group {
            self.asking.note_not_set(&chat.0, None);
        }
        self.announce_asks();
        Ok(())
    }

    /// Hold `chat` to no more than an own turn on "Just do it" needs, so that
    /// the user's hooks run again. What blocks that does not block the turn;
    /// the view says so.
    async fn let_hooks_run(
        &self,
        acp: &AcpManager,
        member: &CrewMember,
        agent: &AgentId,
        chat: &SessionId,
    ) {
        let held = acp.hold_ask_rules(agent, chat, AskRules::NoTimers).await;
        let still_off = match &held {
            Ok(rules) => rules.stop_hooks(),
            Err(no) => {
                let why = match no {
                    NoAskRules::Working(work) => format!("{work:?}"),
                    NoAskRules::Reopening => "it is being opened or closed".to_string(),
                    NoAskRules::ActsUnasked(why) => format!("{why:?}"),
                    NoAskRules::NotReopened(why) => crate::acp::limit_runtime::scrub(why, chat),
                };
                log::warn!(
                    "[crew-asking] the chat of member {} did not get its hooks back: {why}",
                    member.id
                );
                true
            }
        };
        if self.asking.note_hooks(&chat.0, still_off) {
            self.announce_asks();
        }
    }

    fn show_not_set(&self, chat: &SessionId, not_set: Option<NotSet>) {
        if self.asking.note_not_set(&chat.0, not_set) {
            self.announce_asks();
        }
    }

    /// The modes of `chat` cannot be read before a turn that need not ask. It
    /// runs, and when the chat still has to get a mode, the view says so.
    fn note_owed(&self, member: &CrewMember, chat: &SessionId) {
        let Some(memory) = self.asking.modes.get(&chat.0) else {
            return;
        };
        if let Some(wanted) = memory.owed(chosen_mode(&member.brain, None).as_deref()) {
            let mode = memory.set;
            self.show_not_set(chat, Some(NotSet { mode, wanted }));
        }
    }

    /// Set the mode of a chat that was just opened for `member`, so the chat
    /// shows it before the first turn. `modes` and `options` are those it
    /// started with. A failure is not final: the turn tries again and is
    /// refused if it fails too.
    pub(super) async fn opened_chat(
        &self,
        acp: &AcpManager,
        member: &CrewMember,
        agent: &AgentId,
        chat: &SessionId,
        modes: Option<SessionModeState>,
        options: Option<Vec<SessionConfigOption>>,
    ) {
        let kind = agent_kind(acp, agent, member);
        let start = Modes::read(
            &kind,
            modes.map(|modes| json!(modes)).as_ref(),
            options.map(|options| json!(options)).as_ref(),
        );
        let began = start.current.first().cloned();
        // The member's mode and options were set a moment ago. The agent may
        // have refused any of them.
        let mut modes = match acp.reported_controls(agent, chat.clone()).await {
            Ok(Some(now)) => Modes::read(&kind, now.modes.as_ref(), now.options.as_ref()),
            _ => start,
        };
        modes.began = began;
        // An agent that tells its mode in two ways may update only one.
        let chosen = chosen_mode(&member.brain, modes.option.as_deref());
        if let Some(chosen) = chosen.filter(|mode| modes.current.contains(mode)) {
            modes.current = vec![chosen];
        }
        if acp.persistence().is_none() {
            let mut opened = self.asking.opened.lock();
            opened.insert(chat.0.clone(), modes.clone());
        }
        let turn = Turn {
            needs: own(member),
            asks_for: None,
            opened: true,
        };
        let _ = self
            .prepare_chat(acp, member, agent, chat, Ok(modes), turn)
            .await;
    }

    /// How far an agent may act unasked in `chat` because of what is set for
    /// its member, or for the group it works for now; `None` when `chat` is no
    /// member's chat, or nothing has it ask first. Work that asks goes on
    /// asking after its member was let go.
    #[must_use]
    pub fn asking_chat_reach(&self, chat: &str) -> Option<u8> {
        self.member_of_chat(chat)?;
        let is_starting = self.asking.starting.lock().contains(chat);
        // The next turn of a chat for teammates may be from any of them.
        let may_ask = self.asks_without_a_turn(chat) && anyone_asks(&self.state());
        if is_starting
            || may_ask
            || self.asks_for_its_place(chat)
            || open_work_asks_for(chat).is_some()
        {
            return Some(ASKS);
        }
        own_reach(&self.member_working_in(chat)?)
    }
}

/// How far a member that asks may act unasked in its own turns; `None` for one
/// on "Just do it".
fn own_reach(member: &CrewMember) -> Option<u8> {
    if own(member) != (Needs::Own { asks: true }) {
        return None;
    }
    let agent = &member.brain.agent_id;
    let mode = chosen_mode(&member.brain, None).filter(|mode| may_ask(agent, mode));
    Some(mode.map_or(ASKS, |mode| mode_reach_on(agent, &mode)))
}

/// What a chat of `member` for `place` is opened to ask about. A group that has
/// its members ask is known by then, so its chat asks from its first turn on
/// and is not reopened for it. So does a chat for the member's own ideas, and
/// one for teammates while anyone on the crew asks first, and any while the user
/// has not seen all they wrote on their phone: an agent cannot always open a
/// chat again that has nothing in it, so its first turn could not get the rules
/// it needs.
pub(super) fn opening_ask_rules(crew: &CrewState, member: &CrewMember, place: &Place) -> AskRules {
    let asks = match place {
        Place::Personal => false,
        Place::Group { id } => crew
            .group(id)
            .is_some_and(|group| group.approvals != SubagentApprovals::AllowAll),
        Place::Teammates => anyone_asks(crew),
        Place::Initiative => true,
    };
    if asks || may_be_unseen() {
        return AskRules::for_reach(ASKS);
    }
    own_ask_rules(member)
}

/// Whether a teammate could hand over work that asks first.
fn anyone_asks(crew: &CrewState) -> bool {
    let mut members = crew.members.iter();
    members.any(|member| member.approvals != SubagentApprovals::AllowAll)
}

/// What the member's own setting needs. A turn that needs more has the session
/// reopened first: that costs a moment, while a chat that starts stricter loses
/// the user's hooks in turns that need not ask.
fn own_ask_rules(member: &CrewMember) -> AskRules {
    own_reach(member).map_or(AskRules::NoTimers, AskRules::for_reach)
}

/// What `chat` is reopened to ask about; `None` when it is no member's, or its
/// member was let go.
pub(crate) fn ask_rules_of(chat: &str) -> AskRules {
    let Some(store) = super::installed() else {
        return AskRules::None;
    };
    match store.asking_chat_reach(chat) {
        Some(reach) => AskRules::for_reach(reach),
        None => store
            .member_working_in(chat)
            .map_or(AskRules::None, |member| own_ask_rules(&member)),
    }
}

fn no_ask_rules(no: NoAskRules, chat: &SessionId) -> CannotAskWhy {
    match no {
        NoAskRules::Working(work) => CannotAskWhy::StillWorking(work),
        NoAskRules::Reopening => CannotAskWhy::Reopening,
        NoAskRules::ActsUnasked(why) => CannotAskWhy::ActsUnasked(why),
        NoAskRules::NotReopened(why) => {
            log::warn!(
                "[crew-asking] a chat did not reopen to ask first: {}",
                crate::acp::limit_runtime::scrub(&why, chat)
            );
            CannotAskWhy::NotReopened
        }
    }
}

/// Whether the record of `member` turns every question off with `option`, so
/// that each new chat of it does.
fn saves_an_option_that_never_asks(member: &CrewMember, option: &str) -> bool {
    let saved = member.brain.config_options.get_key_value(option);
    saved.is_some_and(|(id, value)| {
        let only = BTreeMap::from([(id.clone(), value.clone())]);
        approval_options_reach(&only) == NEVER_ASKS
    })
}

fn own(member: &CrewMember) -> Needs {
    Needs::Own {
        asks: member.approvals == SubagentApprovals::Ask,
    }
}

/// The registry id of the agent the chat runs on, which a member that got
/// another agent keeps for its open chat.
fn agent_kind(acp: &AcpManager, agent: &AgentId, member: &CrewMember) -> String {
    if let Some(kind) = acp.opencode_kind_that_asks(agent) {
        return kind.to_string();
    }
    let running = acp.agent_config_id(agent);
    let kind = running.as_deref().unwrap_or(&member.brain.agent_id);
    registry_id(kind).to_string()
}

/// Call right before the agent gets the turn `turn`, with the turn claimed, so
/// no other turn runs in the chat. A turn that is for a group that asks, goes
/// on with one, runs beside a helper of one, or runs in the chat for one needs
/// an asking mode, and so does what a teammate that asks handed over, whatever the member is set to, and leaves the member's own mode to come back at the
/// next turn that is not. Keep what it answers until the turn runs. A chat that
/// is no member's costs one index lookup.
pub async fn before_turn(
    acp: &AcpManager,
    agent: &AgentId,
    chat: &SessionId,
    turn: Option<&str>,
    origin: TurnOrigin,
) -> Result<Option<AskingTurn>, CannotAsk> {
    let Some(store) = super::installed() else {
        return Ok(None);
    };
    let Some(member) = store.member_working_in(&chat.0) else {
        return Ok(None);
    };
    let asks_for = match store.place_asks_for(&chat.0) {
        // Nothing a turn is for makes this one less strict.
        Some(AsksFor::Alone) => Some(AsksFor::Alone),
        for_place => turn_asks_for(&chat.0, turn, origin).or(for_place),
    };
    let is_unknown = turn.is_none() && store.asks_without_a_turn(&chat.0);
    let asks_for = asks_for.or_else(|| is_unknown.then_some(AsksFor::Unknown));
    let starts = asks_for
        .is_some()
        .then(|| AskingTurn::begin(&store, &chat.0));
    let turn = Turn {
        needs: match asks_for {
            Some(_) => Needs::AskingGroup,
            None => own(&member),
        },
        asks_for,
        opened: false,
    };
    let modes = store
        .chat_modes(acp, &agent_kind(acp, agent, &member), chat)
        .await;
    store
        .prepare_chat(acp, &member, agent, chat, modes, turn)
        .await?;
    Ok(starts)
}

#[cfg(test)]
impl CrewStore {
    /// Has `chat` offer `mode` of `agent` alone, on a host that keeps no
    /// history.
    pub(crate) fn chat_offers(&self, chat: &str, agent: &str, mode: &str) {
        let modes = json!({ "currentModeId": mode, "availableModes": [{ "id": mode }] });
        let modes = Modes::read(agent, Some(&modes), None);
        self.asking.opened.lock().insert(chat.to_string(), modes);
    }
}

#[cfg(test)]
#[path = "asking_tests.rs"]
mod tests;
