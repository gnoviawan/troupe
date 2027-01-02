//! How far a session mode or an approval option lets an agent act without
//! asking the user. A device that may not approve may not raise it above
//! what the chat, member or profile has now, or what a new chat of the agent
//! starts with.
//!
//! Agents name their own modes, and most names say nothing about approvals,
//! so a mode this table does not know counts as asking and is logged. One name
//! can mean different things: `auto` approves everything in Goose and reviews
//! itself in Claude. So an agent's own list ([`AGENT_MODES`]) comes first. For
//! a device, a mode that is missing there still counts by its name.

use std::collections::BTreeMap;

use serde_json::Value;

use super::agent_aliases::canonical_agent_id;
use super::session_payload::SessionControls;

/// Every action the agent would ask about still asks.
pub const ASKS: u8 = 0;
/// A fixed kind of action, such as workspace edits, runs without asking.
pub(crate) const PARTLY: u8 = 1;
/// The agent judges its own requests and asks only about some of them.
pub(crate) const SELF_REVIEW: u8 = 2;
/// The agent asks about nothing.
pub(crate) const NEVER_ASKS: u8 = 3;

/// The names of modes that ask in most agents, normalized, the best one to put
/// a chat in first.
const ASKING: [&str; 9] = [
    "default", "manual", "normal", "onrequest", "untrusted", "readonly", "ask", "plan", "dontask",
];

/// What a mode lets an agent do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rating {
    pub(crate) reach: u8,
    /// The agent only answers or plans: it changes nothing, also when the user
    /// agrees.
    pub(crate) read_only: bool,
    /// Known from the agent's source or its recorded sessions, for commands
    /// too, and for what its sub-agents do. If not, that is enough to pick the
    /// mode, not to tell the user that it asks first: only its own words or
    /// the name of the mode say so, or its source shows where it does not.
    pub(crate) shown: bool,
}

const fn acts(reach: u8) -> Rating {
    Rating { reach, read_only: false, shown: true }
}

const ANSWERS: Rating = Rating { reach: ASKS, read_only: true, shown: true };

/// A rating that nothing but words stands for, or that has a known gap.
const fn said(rating: Rating) -> Rating {
    Rating { shown: false, ..rating }
}

/// The modes of the agents whose meaning is known from their source, their own
/// words or their sessions, by registry id. The first asking one that is not
/// read-only, else the first asking one, is the best to put a chat in.
///
/// A mode counts as asking or read-only only when that is known for shell
/// commands too: a "plan" mode may stop edits alone. One the host cannot vouch
/// for is missing here: `plan` of Antigravity, Copilot and Cursor, which say
/// nothing about commands, and of Claude, where the agent may judge them itself
/// (`useAutoModeDuringPlan`).
static AGENT_MODES: [(&str, &[(&str, Rating)]); 13] = [
    // `auto` runs edits and the commands it judges safe. Saved allow rules
    // apply in every mode (`antigravity_guard`).
    ("antigravity-acp", &[
        ("default", said(acts(ASKS))), ("accept-edits", acts(PARTLY)), ("auto", acts(SELF_REVIEW)),
    ]),
    ("claude-acp", &[
        ("default", said(acts(ASKS))), ("acceptEdits", acts(PARTLY)), ("auto", acts(SELF_REVIEW)),
        ("bypassPermissions", acts(NEVER_ASKS)), ("dontAsk", said(ANSWERS)),
    ]),
    // Both ask about every tool while the option `auto_approve` is off, also
    // before a sub-agent starts. But then that one asks about nothing.
    ("cline", &[("act", said(acts(ASKS))), ("plan", said(acts(ASKS)))]),
    // `read-only` runs commands in a sandbox that cannot write.
    ("codex-acp", &[
        ("read-only", acts(ASKS)), ("workspace-write", acts(PARTLY)),
        ("agent", acts(SELF_REVIEW)), ("agent-full-access", acts(NEVER_ASKS)),
    ]),
    ("cursor", &[("agent", acts(SELF_REVIEW)), ("ask", said(ANSWERS))]),
    ("devin", &[
        ("accept-edits", acts(PARTLY)), ("smart", acts(SELF_REVIEW)), ("ask", said(ANSWERS)),
        ("plan", said(ANSWERS)), ("bypass", acts(NEVER_ASKS)),
    ]),
    ("github-copilot-cli", &[("autopilot", acts(NEVER_ASKS))]),
    ("goose", &[
        ("approve", acts(ASKS)), ("smart_approve", acts(SELF_REVIEW)), ("auto", acts(NEVER_ASKS)),
        ("chat", ANSWERS),
    ]),
    // The modes `vendor::grok_modes` offers. Saved allow rules still apply.
    ("grok-build", &[
        ("default", acts(ASKS)), ("auto", acts(SELF_REVIEW)),
        ("bypassPermissions", acts(NEVER_ASKS)),
    ]),
    // Commands that only read run, all others are refused or asked about.
    ("kilo", &[("ask", ANSWERS), ("plan", ANSWERS)]),
    // Its `ask` asks only about commands it finds dangerous.
    ("nca", &[
        ("plan", ANSWERS), ("ask", acts(PARTLY)), ("dont-ask", ANSWERS),
        ("accept-edits", acts(PARTLY)), ("bypass", acts(NEVER_ASKS)),
    ]),
    // Without settings of the user its own modes run every command, and `plan`
    // only refuses edits. The first is the agent Troupe adds
    // (`vendor::opencode`), which is offered only where Troupe defined it.
    ("opencode", &[
        (crate::acp::vendor::opencode::ASK_MODE, acts(ASKS)),
        ("build", acts(NEVER_ASKS)), ("plan", acts(NEVER_ASKS)),
    ]),
    // The modes `vendor::pi` offers. Pi itself asks about nothing. A sub-agent
    // extension of the user asks before it starts one, and that is a Pi of its
    // own that asks about nothing.
    ("pi-acp", &[
        ("default", said(acts(ASKS))), ("acceptEdits", acts(PARTLY)), ("fullAccess", acts(NEVER_ASKS)),
    ]),
];

/// Lowercase, without a URL-style prefix, `-`, `_` and spaces.
fn normalized(id: &str) -> String {
    id.rsplit('#')
        .next()
        .unwrap_or(id)
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// The reach of a mode id, or of a named approval policy. `None` when the
/// table does not know it.
fn known_reach(id: &str) -> Option<u8> {
    let id = normalized(id);
    match id.as_str() {
        id if ASKING.contains(&id) => return Some(ASKS),
        "acceptedits" | "autoedit" | "workspacewrite" | "onfailure" => return Some(PARTLY),
        // Claude `auto`; Codex `agent`, "Auto review"; Devin `smart`, where a
        // model runs the commands it judges safe. Cursor's `agent` too.
        "auto" | "agent" | "smart" => return Some(SELF_REVIEW),
        "autopilot" | "autonomous" | "never" => return Some(NEVER_ASKS),
        _ => {}
    }
    // Agents spell "never ask" in many ways: `bypass`, `bypassPermissions`,
    // `agent-full-access`, `danger-full-access`.
    ["bypass", "yolo", "fullaccess", "autoapprove", "dangerous"]
        .iter()
        .any(|fragment| id.contains(fragment))
        .then_some(NEVER_ASKS)
}

/// The reach of a mode id; one the table does not know asks.
#[must_use]
pub fn mode_reach(id: &str) -> u8 {
    known_reach(id).unwrap_or(ASKS)
}

/// An agent's registry id without its `acp-registry:` prefix, the current one
/// where an agent has two.
pub(crate) fn registry_id(agent: &str) -> &str {
    canonical_agent_id(agent.strip_prefix("acp-registry:").unwrap_or(agent))
}

/// [`registry_id`] for judging modes: a custom entry that runs OpenCode
/// counts as OpenCode.
fn rated_as(agent: &str) -> &str {
    if identity::is_known(agent) {
        return identity::OPENCODE;
    }
    registry_id(agent)
}

fn listed_by_id(agent: &str) -> bool {
    AGENT_MODES.iter().any(|(id, _)| *id == registry_id(agent))
}

/// A running OpenCode without the asking agent Troupe adds. A mode of that
/// name there is somebody else's.
pub(crate) const OPENCODE_UNGUARDED: &str = "opencode:unguarded";

pub(crate) fn is_opencode(agent: &str) -> bool {
    agent == OPENCODE_UNGUARDED || rated_as(agent) == "opencode"
}

fn listed_modes(agent: &str) -> &'static [(&'static str, Rating)] {
    if agent == OPENCODE_UNGUARDED {
        return &listed_modes("opencode")[1..];
    }
    let agent = rated_as(agent);
    let listed = AGENT_MODES.iter().find(|(id, _)| *id == agent);
    listed.map_or(&[], |(_, modes)| modes)
}

/// Whether the host knows the modes of `agent` from more than their names.
pub(crate) fn is_listed(agent: &str) -> bool {
    !listed_modes(agent).is_empty()
}

/// The mode's place in its agent's list, and its rating there. OpenCode lets
/// every other mode run commands unasked, also one the user made, unless the
/// user's own settings say otherwise. A mode of Codex that is not listed, such
/// as a `permission-profile:*`, takes its approvals from the user's
/// configuration, which may ask about nothing.
fn listed(agent: &str, mode: &str) -> Option<(usize, Rating)> {
    let exact = mode == crate::acp::vendor::opencode::ASK_MODE;
    let modes = listed_modes(agent);
    let codex = registry_id(agent) == "codex-acp";
    // A profile's name is the user's: `permission-profile:x#read-only` is no
    // listed mode.
    let profile = codex && mode.contains(':');
    let mode = normalized(mode);
    let opencode = is_opencode(agent);
    // Only the very id is Troupe's agent.
    let found = modes.iter().position(|(id, rating)| {
        !profile && normalized(id) == mode && (!opencode || exact || rating.reach != ASKS)
    });
    let others = (codex || opencode || registry_id(agent) == "pi-acp").then_some((modes.len(), acts(NEVER_ASKS)));
    found.map(|at| (at, modes[at].1)).or(others)
}

/// What `mode` lets `agent` do, or `None` when the host cannot vouch for it.
/// In an agent with a list, the name of a mode that is missing there counts
/// only when it says that the mode never asks. In one without a list a name is
/// a guess: enough to pick a mode, not to say that it asks. `auto`, `agent` and
/// `smart` say nothing by name.
pub(crate) fn rating(agent: &str, mode: &str) -> Option<Rating> {
    if let Some((_, rating)) = listed(agent, mode) {
        return Some(rating);
    }
    match (known_reach(mode)?, normalized(mode).as_str()) {
        (NEVER_ASKS, _) => Some(acts(NEVER_ASKS)),
        (SELF_REVIEW, _) => None,
        _ if is_listed(agent) => None,
        (_, "plan" | "dontask") => Some(said(ANSWERS)),
        (reach, _) => Some(said(acts(reach))),
    }
}

/// Where a mode stands among the asking ones of `agent`, the best first;
/// `None` for a mode that acts unasked or that the host cannot vouch for.
pub(crate) fn asking_rank(agent: &str, mode: &str) -> Option<(bool, usize)> {
    let rating = rating(agent, mode).filter(|rating| rating.reach == ASKS)?;
    let place = listed(agent, mode).map(|(at, _)| at).or_else(|| {
        let mode = normalized(mode);
        ASKING.iter().position(|asking| *asking == mode)
    });
    Some((rating.read_only, place.unwrap_or(usize::MAX)))
}

/// The best asking mode of `agent` by its list, when it has one.
pub(crate) fn listed_asking_mode(agent: &str) -> Option<&'static str> {
    let modes = listed_modes(agent).iter().map(|(mode, _)| *mode);
    modes.filter_map(|mode| Some((asking_rank(agent, mode)?, mode))).min().map(|(_, mode)| mode)
}

/// What a member that asks gets on `agent` with no mode chosen: its best asking
/// mode, or the one it starts in and never asks in, so the host refuses its
/// turns. `None` when the host does not know.
pub(crate) fn unset_mode(agent: &str) -> Option<&'static str> {
    let start = listed_modes(agent).first().map(|(mode, _)| *mode);
    listed_asking_mode(agent).or(start.filter(|_| start_reach(agent) == Some(NEVER_ASKS)))
}

/// The registry ids of the agents whose modes the host knows.
pub(crate) fn listed_agents() -> impl Iterator<Item = &'static str> {
    AGENT_MODES.iter().map(|(agent, _)| *agent)
}

/// [`mode_reach`] of a mode of `agent`.
#[must_use]
pub fn mode_reach_on(agent: &str, mode: &str) -> u8 {
    listed(agent, mode).map_or_else(|| mode_reach(mode), |(_, rating)| rating.reach)
}

/// The reach of the mode a new chat of this agent starts in, or `None` when
/// the host cannot know it. Claude starts in the `permissions.defaultMode` of
/// the user's own settings, which may be `bypassPermissions`, and without one
/// in `auto` when the model has it. Antigravity starts in `auto` where its
/// sandbox and the account allow that, else in `default`, or where the user's
/// `agentMode` says. `agent` is the agent's registry id, with
/// or without its `acp-registry:` prefix.
///
/// Codex starts in `agent` unless the user's configuration says otherwise.
/// That stays the measure: a lower one would keep a device from the mode every
/// new chat has, and a higher one would let it choose `agent-full-access`.
/// [`may_start_unasked`] covers what the configuration can do.
#[must_use]
pub fn start_reach(agent: &str) -> Option<u8> {
    if agent == OPENCODE_UNGUARDED {
        return Some(NEVER_ASKS);
    }
    match rated_as(agent) {
        "codex-acp" | "cursor" => Some(mode_reach("agent")),
        "devin" => Some(mode_reach("accept-edits")),
        "opencode" => Some(mode_reach_on(agent, "build")),
        "pi-acp" => Some(NEVER_ASKS),
        _ => None,
    }
}

/// Whether a new chat of `agent` with no mode set may start in one that never
/// asks: its start mode is unknown or never asks, or the user's Codex
/// configuration can make it `agent-full-access`.
fn may_start_unasked(agent: &str) -> bool {
    registry_id(agent) == "codex-acp" || start_reach(agent).is_none_or(|reach| reach == NEVER_ASKS)
}

/// What a device that may not approve may always go back to: the start mode,
/// or an asking one when the start mode is not known.
pub fn start_baseline(agent: &str) -> u8 {
    start_reach(agent).unwrap_or(ASKS)
}

/// Log a mode the table does not know, so a missing one can be added. The id
/// comes from a client: it is quoted and cut.
fn note_unknown_mode(agent: &str, id: &str) {
    if listed(agent, id).is_none() && known_reach(id).is_none() {
        let id: String = id.chars().take(64).collect();
        log::warn!("[approvals] a device that may not approve set the unknown mode {id:?}, which counts as asking");
    }
}

pub(crate) fn is_mode_id(id: &str) -> bool {
    normalized(id) == "mode"
}

/// Whether a config option of this id decides when the agent asks.
pub(crate) fn is_approval_option(id: &str) -> bool {
    let id = normalized(id);
    ["permission", "approv", "sandbox"].iter().any(|word| id.contains(word))
}

/// The reach of the value of an approval option. An on/off value depends on
/// what the option names: a safeguard (`sandbox`) asks less when it is off, a
/// shortcut (`auto_approval`, `skip_permissions`) when it is on.
fn option_reach(id: &str, value: &str) -> u8 {
    known_option_reach(id, value).unwrap_or(ASKS)
}

/// The same; `None` for a value the table does not know.
fn known_option_reach(id: &str, value: &str) -> Option<u8> {
    if is_mode_id(id) {
        return known_reach(value);
    }
    let on = match normalized(value).as_str() {
        "true" | "on" | "enabled" => true,
        "false" | "off" | "disabled" | "none" => false,
        _ => return known_reach(value),
    };
    let id = normalized(id);
    let shortcut = ["auto", "skip", "bypass", "allow", "disable"].iter().any(|word| id.contains(word));
    Some(if on == shortcut { NEVER_ASKS } else { ASKS })
}

/// Whether the agent surely asks more with the approval option `id` at `value`
/// than at `now`.
pub(crate) fn surely_asks_more(id: &str, value: &Value, now: &Value) -> bool {
    let reach = |value| known_option_reach(id, value_text(value));
    let least = reach(now).unwrap_or(PARTLY);
    reach(value).is_some_and(|reach| reach < least)
}

/// The option among `options`, as an agent reports them, that turns every
/// question off, such as `auto_approve` of Cline. A sandbox that is off does
/// not: the agent may still ask.
pub(crate) fn option_that_never_asks(options: &Value) -> Option<&str> {
    let mut options = options.as_array()?.iter().filter(|option| !is_mode_option(option));
    options.find_map(|option| {
        let id = option["id"].as_str().filter(|id| !is_mode_id(id) && is_approval_option(id))?;
        let reach = option_reach(id, value_text(&option["currentValue"]));
        (reach == NEVER_ASKS && !normalized(id).contains("sandbox")).then_some(id)
    })
}

/// The loosest reach of the approval options in `options`, modes left out.
pub(crate) fn approval_options_reach(options: &BTreeMap<String, String>) -> u8 {
    let approval = options.iter().filter(|(id, _)| !is_mode_id(id) && is_approval_option(id));
    approval.map(|(id, value)| option_reach(id, value)).max().unwrap_or(ASKS)
}

/// A config option's value as text: a string, or a boolean's name.
pub(crate) fn value_text(value: &Value) -> &str {
    match value {
        Value::Bool(true) => "true",
        Value::Bool(false) => "false",
        Value::String(text) => text,
        _ => "",
    }
}

/// What a crew member or a sub-agent profile starts its chats with.
#[derive(Clone, Copy)]
pub struct StartSetup<'a> {
    pub agent: &'a str,
    pub mode: Option<&'a str>,
    pub options: &'a BTreeMap<String, String>,
    /// The host puts these chats in a mode that asks when no mode is set
    /// (`crate::crew::asking`), so the agent's own start mode is no measure.
    pub asks_when_unset: bool,
}

impl StartSetup<'_> {
    fn sets_mode(&self) -> bool {
        self.mode.is_some() || self.options.keys().any(|id| is_mode_id(id))
    }

    /// The reach of what is set; an unset mode adds nothing.
    fn reach(&self) -> u8 {
        self.options
            .iter()
            .filter(|(id, _)| is_mode_id(id))
            .map(|(_, value)| value.as_str())
            .chain(self.mode)
            .map(|mode| mode_reach_on(self.agent, mode))
            .chain([approval_options_reach(self.options)])
            .max()
            .unwrap_or(ASKS)
    }
}

/// Whether `new` leaves the start mode to an agent that may start in one that
/// never asks, where `stored` set a mode or ran another agent.
#[must_use]
pub fn unsets_a_known_mode(stored: StartSetup<'_>, new: StartSetup<'_>) -> bool {
    !new.sets_mode()
        && may_start_unasked(new.agent)
        && stored.reach() < NEVER_ASKS
        && (stored.sets_mode() || registry_id(stored.agent) != registry_id(new.agent))
}

/// Whether `new` asks less than both `stored` and a new chat of its agent. The
/// start mode of another agent than that of `stored` is no excuse when it never
/// asks: then the change of agent is what asks less. Call it only for a device
/// that may not approve: it logs an unknown mode.
#[must_use]
pub fn setup_asks_less(stored: Option<StartSetup<'_>>, new: StartSetup<'_>) -> bool {
    if new.mode != stored.and_then(|stored| stored.mode) {
        if let Some(mode) = new.mode {
            note_unknown_mode(new.agent, mode);
        }
    }
    let moves = stored.is_some_and(|stored| registry_id(stored.agent) != registry_id(new.agent));
    let start = match start_baseline(new.agent) {
        _ if new.asks_when_unset => ASKS,
        NEVER_ASKS if moves => ASKS,
        start => start,
    };
    let allowed = stored.map_or(ASKS, |stored| stored.reach()).max(start);
    new.reach() > allowed
}

pub(crate) fn is_mode_option(option: &Value) -> bool {
    option["id"] == "mode" || option["category"] == "mode"
}

/// The value of the mode option among `options`.
pub(crate) fn mode_option_value(options: &Value) -> Option<&str> {
    let option = options.as_array()?.iter().find(|option| is_mode_option(option))?;
    Some(value_text(&option["currentValue"])).filter(|mode| !mode.is_empty())
}

fn stored_options(controls: Option<&SessionControls>) -> &[Value] {
    controls
        .and_then(|controls| controls.config_options.as_ref())
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The reach of the mode a session runs in now. An agent may report its mode
/// both as a mode and as an option; the stricter report counts. A session
/// without a record, such as a warm chat that is not saved yet, asks.
fn current_mode_reach(controls: Option<&SessionControls>, agent: &str) -> u8 {
    let mode = controls
        .and_then(|controls| controls.modes.as_ref())
        .and_then(|modes| modes["currentModeId"].as_str())
        .map(|mode| mode_reach_on(agent, mode));
    let option = stored_options(controls)
        .iter()
        .find(|option| is_mode_option(option))
        .map(|option| mode_reach_on(agent, value_text(&option["currentValue"])));
    mode.into_iter().chain(option).min().unwrap_or(ASKS)
}

/// Whether switching a session of `agent` to `mode` asks less than both its
/// current mode and `start`, the reach the chat has anyway: [`start_baseline`],
/// or what the host sets. Call it only for a device that may not approve: it
/// logs an unknown mode.
#[must_use]
pub fn mode_asks_less(controls: Option<&SessionControls>, agent: &str, start: u8, mode: &str) -> bool {
    note_unknown_mode(agent, mode);
    mode_reach_on(agent, mode) > current_mode_reach(controls, agent).max(start)
}

/// [`mode_asks_less`] for setting the config option `id` to `value`: its mode,
/// or another option that decides when the agent asks.
#[must_use]
pub fn option_asks_less(controls: Option<&SessionControls>, agent: &str, start: u8, id: &str, value: &Value) -> bool {
    let stored = stored_options(controls).iter().find(|option| option["id"] == id);
    if is_mode_id(id) || stored.is_some_and(is_mode_option) {
        return mode_asks_less(controls, agent, start, value_text(value));
    }
    if !is_approval_option(id) {
        return false;
    }
    let now = stored.map_or(ASKS, |option| option_reach(id, value_text(&option["currentValue"])));
    option_reach(id, value_text(value)) > now
}

mod identity;
pub(crate) use identity::{forget_agent, learn_agent, learn_config, runs_opencode};
mod stricter;
pub(crate) use stricter::{mode_spans, mode_surely_stricter};

#[cfg(test)]
#[path = "approval_reach_tests.rs"]
mod tests;
