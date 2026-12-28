//! How much a teammate's agent asks before it acts, from its mode, its approval options and the
//! mode a new chat of it starts in. The names are the ones the host's
//! `src-tauri/src/acp/approval_reach.rs` knows. Agents name modes as they like, so a name that is
//! not there says nothing. A host that sends `asks` in the Crew view says it itself, and then
//! its word counts and not the names.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::crew::CrewMemberView;

/// From the most careful to the least.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Asks {
    /// It does not ask: what it may not do is refused.
    Refuses,
    First,
    /// It only answers or plans while it has to ask: it changes nothing, also after a yes.
    OnlyAnswers,
    /// Nothing here says how much it asks.
    Unsaid,
    /// It does some things unasked: edits, or what it judges safe.
    SomeThings,
    Never,
    /// It has to ask and has no mode for that, so the host sends it nothing.
    Cannot,
}

/// Lowercase, without a URL-style prefix, `-`, `_` and spaces.
pub(crate) fn normalized(id: &str) -> String {
    id.rsplit('#').next().unwrap_or(id).chars().filter(|c| !matches!(c, '-' | '_' | ' ')).flat_map(char::to_lowercase).collect()
}

/// What a session mode or an approval policy says.
#[must_use]
pub fn mode_asks(mode: &str) -> Asks {
    let mode = normalized(mode);
    match mode.as_str() {
        "default" | "manual" | "normal" | "plan" | "ask" | "readonly" | "onrequest" | "untrusted" => Asks::First,
        "dontask" => Asks::Refuses,
        "acceptedits" | "autoedit" | "workspacewrite" | "onfailure" | "auto" | "agent" | "smart" => Asks::SomeThings,
        "autopilot" | "autonomous" | "never" => Asks::Never,
        _ if ["bypass", "yolo", "fullaccess", "autoapprove", "dangerous"].iter().any(|part| mode.contains(part)) => Asks::Never,
        _ => Asks::Unsaid,
    }
}

/// What a config option says. None for one that does not decide when the agent asks. An on/off
/// value depends on what it names: a shortcut (`skip_permissions`) asks when it is off, a
/// safeguard (`sandbox`) when it is on.
#[must_use]
pub fn option_asks(id: &str, value: &str) -> Option<Asks> {
    let id = normalized(id);
    if id == "mode" {
        return Some(mode_asks(value));
    }
    if !["permission", "approv", "sandbox"].iter().any(|word| id.contains(word)) {
        return None;
    }
    let on = match normalized(value).as_str() {
        "true" | "on" | "enabled" => true,
        "false" | "off" | "disabled" | "none" => false,
        _ => return Some(mode_asks(value)),
    };
    let shortcut = ["auto", "skip", "bypass", "allow", "disable"].iter().any(|word| id.contains(word));
    Some(if on == shortcut { Asks::Never } else { Asks::First })
}

fn registry_id(agent: &str) -> &str {
    agent.strip_prefix("acp-registry:").unwrap_or(agent)
}

/// What a new chat of this agent does before anybody picks a mode. None is known to ask: an
/// agent's own settings can start it in a mode that does not.
#[must_use]
pub fn start_asks(agent: &str) -> Asks {
    match registry_id(agent) {
        "codex-acp" | "cursor" | "devin" => Asks::SomeThings,
        _ => Asks::Unsaid,
    }
}

/// What a teammate on `agent` does with this mode and these options. The least careful one counts.
pub fn setup_asks<'a>(agent: &str, mode: Option<&str>, options: impl IntoIterator<Item = (&'a str, &'a str)>) -> Asks {
    let mut mode = mode.filter(|mode| !mode.is_empty()).map(mode_asks);
    let mut rest = None;
    for (id, value) in options {
        let said = option_asks(id, value);
        let slot = if normalized(id) == "mode" { &mut mode } else { &mut rest };
        *slot = said.max(*slot);
    }
    let mode = mode.unwrap_or_else(|| start_asks(agent));
    rest.map_or(mode, |rest| mode.max(rest))
}

/// The agent, mode and options in a member's record.
fn brain(member: &CrewMemberView) -> (&str, Option<&str>, impl Iterator<Item = (&str, &str)>) {
    let brain = member.rest.get("brain").unwrap_or(&Value::Null);
    let agent = brain.get("agentId").and_then(Value::as_str).unwrap_or_default();
    let mode = brain.get("mode").and_then(Value::as_str);
    let options = brain.get("configOptions").and_then(Value::as_object).into_iter().flatten();
    (agent, mode, options.filter_map(|(id, value)| Some((id.as_str(), value.as_str()?))))
}

/// [`setup_asks`] of a member as the host lists them.
#[must_use]
pub fn member_asks(member: &CrewMemberView) -> Asks {
    let (agent, mode, options) = brain(member);
    setup_asks(agent, mode, options)
}

/// How much the host says a mode asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    First,
    /// It does some things unasked, or only its own word says that it asks.
    Some,
    /// A turn that has to ask is refused.
    Never,
}

/// What a member does in the turns that have to ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach {
    pub level: Level,
    pub mode: Option<String>,
    /// It only answers or plans: it changes nothing, also after a yes.
    pub read_only: bool,
}

type Reaches = BTreeMap<String, Reach>;

/// `asks` of the Crew view: how much each member asks, by the host's own word.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AsksView {
    /// The members who are set to ask, by id. One that is not here is not known.
    members: Reaches,
    /// What a new member with no mode chosen does, by the agent's registry id.
    agents: Reaches,
    /// The groups that are set to ask, by id. None from a host that does not make a group's
    /// members ask.
    groups: Option<BTreeMap<String, Reaches>>,
    /// Members on "Just do it" whose chat did not get their own mode back, and the mode it stays
    /// in when the host knows it.
    held_back: BTreeMap<String, Option<String>>,
}

fn reaches(value: &Value) -> Reaches {
    let one = |(id, value): (&String, &Value)| {
        // A level a newer host adds promises no more than "some".
        let level = match value.get("level")?.as_str()? {
            "first" => Level::First,
            "never" => Level::Never,
            _ => Level::Some,
        };
        let mode = value.get("mode").and_then(Value::as_str).map(str::to_owned);
        let read_only = value.get("readOnly").and_then(Value::as_bool).unwrap_or(false);
        Some((id.clone(), Reach { level, mode, read_only }))
    };
    value.as_object().into_iter().flatten().filter_map(one).collect()
}

impl AsksView {
    /// None from a host that does not make anybody ask.
    #[must_use]
    pub fn read(asks: Option<&Value>) -> Option<Self> {
        let asks = asks.filter(|asks| asks.is_object())?;
        let groups = asks.get("groups").and_then(Value::as_object);
        let held_back = asks.get("ownModeNotSet").and_then(Value::as_object);
        Some(Self {
            members: asks.get("members").map(reaches).unwrap_or_default(),
            agents: asks.get("agents").map(reaches).unwrap_or_default(),
            groups: groups.map(|groups| groups.iter().map(|(id, members)| (id.clone(), reaches(members))).collect()),
            held_back: held_back
                .into_iter()
                .flatten()
                .map(|(id, held)| (id.clone(), held.get("mode").and_then(Value::as_str).map(str::to_owned)))
                .collect(),
        })
    }

    /// Whether a group's "Ask me first" makes its members ask on this host.
    #[must_use]
    pub fn holds_groups(&self) -> bool {
        self.groups.is_some()
    }

    /// What a member does in the turns of a group that asks. None when the host does not know.
    #[must_use]
    pub fn in_group(&self, group: &str, member: &str) -> Option<&Reach> {
        self.groups.as_ref()?.get(group)?.get(member)
    }

    /// The member is on "Just do it", but their chat stays in the mode it was in before: "Still in
    /// default mode".
    #[must_use]
    pub fn held_back(&self, member: &str) -> Option<String> {
        let mode = self.held_back.get(member)?;
        Some(mode.as_ref().map_or_else(|| "Not in their own mode yet".to_owned(), |mode| format!("Still in {mode} mode")))
    }

    /// What a member will do in a group that asks and that the host does not have yet. None when that
    /// is not known. The host keeps a mode chosen for them that asks about everything, and only it
    /// can tell which do: here a mode known to act unasked is sure to give way to the agent's asking
    /// one, and any other leaves it open. So does an option that turns every question off, such as
    /// `auto_approve`. An agent that never asks does not with any mode.
    #[must_use]
    pub fn in_new_group(&self, member: &CrewMemberView) -> Option<&Reach> {
        let (agent, mode, mut options) = brain(member);
        let reach = self.agent(agent)?;
        let kept = |mode: &str| !mode.is_empty() && !self.asking_mode(agent, mode) && mode_asks(mode) <= Asks::Unsaid;
        // Without a sandbox the agent may still ask.
        let silences = |id: &str, value: &str| !normalized(id).contains("sandbox") && option_asks(id, value) == Some(Asks::Never);
        let open = mode.is_some_and(kept)
            || options.any(|(id, value)| if normalized(id) == "mode" { kept(value) } else { silences(id, value) });
        (reach.level == Level::Never || !open).then_some(reach)
    }

    /// What a member on this agent does when nobody chose a mode.
    #[must_use]
    pub fn agent(&self, agent: &str) -> Option<&Reach> {
        self.agents.get(registry_id(agent))
    }

    /// Whether `mode` is the one the host has this agent ask in.
    #[must_use]
    pub fn asking_mode(&self, agent: &str, mode: &str) -> bool {
        self.agent(agent).is_some_and(|reach| reach.level != Level::Never && reach.mode.as_deref() == Some(mode))
    }

    fn word(&self, agent: &str, reach: Option<&Reach>) -> Asks {
        let Some(reach) = reach else { return Asks::Unsaid };
        match reach.level {
            Level::Never => Asks::Cannot,
            _ if reach.read_only => Asks::OnlyAnswers,
            Level::First => Asks::First,
            // The best mode the agent has: it says that it asks, and nothing shows more.
            Level::Some if reach.mode.is_none() || self.agent(agent).is_some_and(|best| best.mode == reach.mode) => Asks::Unsaid,
            Level::Some => Asks::SomeThings,
        }
    }
}

/// The careful names promise nothing on a host that does not set the mode before each turn.
fn unheld(asks: Asks) -> Asks {
    asks.max(Asks::Unsaid)
}

/// What a member who is set to ask does: the host's word, or what [`member_asks`] warns of
/// without one.
#[must_use]
pub fn member_says(view: Option<&AsksView>, member: &CrewMemberView) -> Asks {
    let Some(view) = view else { return unheld(member_asks(member)) };
    view.word(brain(member).0, view.members.get(&member.id))
}

/// Whether the AI of `member` does things without a request to Troupe, so that even what always asks
/// may not. "Ask me first" has the host pick its mode. "Without asking" leaves a chat in its own, which
/// may ask for nothing, so there an AI is one of these unless its mode is known to ask.
#[must_use]
pub fn acts_unasked(view: Option<&AsksView>, member: &CrewMemberView) -> bool {
    if !member.just_does_it() {
        // One that cannot ask gets nothing to do.
        return matches!(member_says(view, member), Asks::SomeThings | Asks::Never);
    }
    let never = view.and_then(|view| view.agent(brain(member).0)).is_some_and(|reach| reach.level == Level::Never);
    never || member_asks(member) >= Asks::Unsaid
}

/// What a new member on `agent` will do when set to ask: the host's word, or what [`setup_asks`]
/// warns of without one. A mode the host would not have picked, and an approval option, count by name.
pub fn hire_says<'a>(
    view: Option<&AsksView>,
    agent: &str,
    mode: Option<&str>,
    options: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Asks {
    let Some(view) = view else { return unheld(setup_asks(agent, mode, options)) };
    let picked = mode.filter(|mode| !mode.is_empty() && !view.asking_mode(agent, mode));
    let host = match view.word(agent, view.agent(agent)) {
        // That was said of another mode than the picked one.
        Asks::OnlyAnswers if picked.is_some() => Asks::First,
        word => word,
    };
    let own = |&(id, value): &(&str, &str)| !(normalized(id) == "mode" && view.asking_mode(agent, value));
    let options = options.into_iter().filter(own).filter_map(|(id, value)| option_asks(id, value));
    let named = picked.map(mode_asks).into_iter().chain(options).max();
    host.max(named.unwrap_or(Asks::Refuses))
}

#[cfg(test)]
#[path = "crew_asks_tests.rs"]
mod tests;
