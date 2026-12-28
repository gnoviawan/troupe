//! What the crew does unasked: the ideas members leave for a person to start, and how each member
//! looks around for them. The host owns every fact (`docs/api-contracts.md`, "Crew initiative");
//! this module reads its `initiative` view and describes it.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::crew_offers::RuleOffer;
pub use crate::crew_routines::Status;

/// The Crew watch scope that carries every member's settings, looks and ideas.
pub const SCOPE: &str = "initiative";
/// The host's limit on the text an idea is started with.
pub const MAX_TEXT_BYTES: usize = 2 * 1024;
/// A look that began this close to a check is that check's.
const SAME_CHECK_MS: i64 = 60_000;
/// The first line of the message a started idea posts in the member's chat.
const MARKER: &str = "Idea · ";

/// How much a member does unasked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Quiet,
    Suggest,
    Act,
    /// A level this client does not know yet.
    #[serde(other)]
    Unknown,
}

/// When a member may look: week days and hours in one zone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Hours {
    #[serde(default)]
    pub days: Vec<String>,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub timezone: String,
}

/// Why nothing looks right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldReason {
    NoLooks,
    AgentNotSupported,
    Paused,
    Failing,
    OutsideHours,
    DailyLimit,
    IdeasWaiting,
    PlanLimit,
    /// A reason this client does not know yet.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Holding {
    pub reason: HoldReason,
    /// When it ends, if the host knows. The host sends no frame at that moment.
    #[serde(default)]
    pub until: Option<i64>,
}

/// One list of one app a member watches.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewLook {
    pub id: String,
    pub member_id: String,
    #[serde(default)]
    pub revision: i64,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub source: Value,
    /// The last check of the app failed.
    #[serde(default)]
    pub failing: bool,
    /// The last check that worked.
    #[serde(default)]
    pub last_checked_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LookOutcome {
    Ideas,
    NoIdeas,
    Skipped,
    Failed,
    /// An end this client does not know yet.
    #[serde(other)]
    Unknown,
}

/// One time a member thought about what was new.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LookRun {
    pub run_id: String,
    pub look_id: String,
    pub at: i64,
    pub outcome: LookOutcome,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub ideas: u32,
}

/// One member's settings, looks and why nothing looks right now.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberInitiative {
    pub member_id: String,
    #[serde(default)]
    pub revision: i64,
    #[serde(default)]
    pub level: Level,
    #[serde(default)]
    pub every_ms: i64,
    #[serde(default)]
    pub hours: Hours,
    #[serde(default)]
    pub stop_at_percent: u32,
    #[serde(default)]
    pub max_looks_per_day: u32,
    #[serde(default)]
    pub max_acts_per_day: u32,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub looks: Vec<CrewLook>,
    #[serde(default)]
    pub looks_today: u32,
    /// The newest that ended, newest first.
    #[serde(default)]
    pub last_looks: Vec<LookRun>,
    #[serde(default)]
    pub muted_topics: Vec<String>,
    #[serde(default)]
    pub holding: Option<Holding>,
    /// The host cannot read how much of the plan is used.
    #[serde(default)]
    pub plan_unknown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdeaState {
    New,
    /// Someone started it, and the member's agent has not taken the turn yet.
    Starting,
    Started,
    Dismissed,
    Muted,
    Expired,
    /// A state this client does not know yet.
    #[serde(other)]
    Unknown,
}

/// Something a member would do if a person says so. Every word of it is a model's: plain text.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewIdea {
    pub id: String,
    pub member_id: String,
    pub title: String,
    /// What starting it sends.
    pub text: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub topic: String,
    /// The look it came from, as the host names it: the app, then the tool.
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub expires_at: i64,
    pub state: IdeaState,
    #[serde(default)]
    pub answered_at: Option<i64>,
    #[serde(default)]
    pub edited: bool,
    #[serde(default)]
    pub chat_id: Option<String>,
    /// The member began it unasked, in a chat of its own.
    #[serde(default)]
    pub by_member: bool,
}

/// The app in a look's label: the host writes "Mail · list_messages".
fn app_in(label: &str) -> Option<&str> {
    let app = label.rsplit_once(" · ").map_or(label, |(app, _)| app).trim();
    (!app.is_empty()).then_some(app)
}

impl CrewLook {
    #[must_use]
    pub fn app(&self) -> Option<&str> {
        app_in(&self.label)
    }
}

impl CrewIdea {
    /// Nobody has answered it, or its start is still under way.
    #[must_use]
    pub fn waits(&self) -> bool {
        matches!(self.state, IdeaState::New | IdeaState::Starting)
    }

    /// The app it came from.
    #[must_use]
    pub fn app(&self) -> Option<&str> {
        app_in(&self.source)
    }

    /// The line the host puts before the text of the message it sends.
    #[must_use]
    pub fn first_line(&self) -> String {
        format!("{MARKER}{}", self.title)
    }

    /// What its row says: what starting it sends, under the title when that says something else.
    /// The words that go out are always there.
    #[must_use]
    pub fn lines(&self) -> (&str, Option<&str>) {
        if says(&self.text, &self.title) { (&self.text, None) } else { (&self.title, Some(&self.text)) }
    }
}

/// Whether `text` has all of `title` in it, whatever the case and the marks between the words.
fn says(text: &str, title: &str) -> bool {
    let words = |of: &str| -> Vec<String> {
        of.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
    };
    let (text, title) = (words(text), words(title));
    title.is_empty() || text.windows(title.len()).any(|part| part == title)
}

/// What a member's line in "Looking around" says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    pub words: String,
    /// When that was, to show beside it.
    pub at: Option<i64>,
    /// The plan's limit stopped the looks. The user can move that limit.
    pub stopped: bool,
}

impl MemberInitiative {
    /// Why nothing looks at `now`. The host sends no frame when a reason ends by the clock.
    #[must_use]
    pub fn held(&self, now: i64) -> Option<Holding> {
        self.holding.filter(|held| held.until.is_none_or(|until| until > now))
    }

    /// The line for a member named `name`: what they looked at, or what the user can do about
    /// it. None for one who has not looked, and for a pause that is nobody's news.
    #[must_use]
    pub fn looked(&self, name: &str, now: i64) -> Option<Looked> {
        if self.level == Level::Quiet {
            return None;
        }
        if let Some(held) = self.held(now) {
            let plan = match self.stop_at_percent {
                0 => "almost used up".to_owned(),
                percent => format!("past {percent}%"),
            };
            let words = format!("{name} stopped looking: your AI plan is {plan}");
            return (held.reason == HoldReason::PlanLimit).then_some(Looked { words, at: None, stopped: true });
        }
        if let Some(look) = self.looks.iter().find(|look| look.enabled && look.failing) {
            let words = format!("{name} couldn't check {}", look.app().unwrap_or("an app"));
            // The only time the host has is of the last check that worked.
            return Some(Looked { words, at: None, stopped: false });
        }
        let last = self.looks.iter().filter(|look| look.enabled).max_by_key(|look| look.last_checked_at)?;
        let at = last.last_checked_at?;
        let mut words = format!("{name} checked {}", last.app().unwrap_or("an app"));
        // A look that thought about what the check found began with it, give or take the host's
        // own work between the two. Checks are 15 minutes apart at least. The host lists a look
        // once it ended, so without one the member may still be thinking.
        let thought = self.last_looks.iter().find(|run| run.look_id == last.id && run.at + SAME_CHECK_MS >= at);
        if thought.is_some_and(|run| run.outcome == LookOutcome::NoIdeas) {
            words.push_str(" · Nothing new");
        }
        Some(Looked { words, at: Some(at), stopped: false })
    }

    /// Why nothing looks. `waiting` is how many of their ideas nobody has answered; `slot` writes
    /// a moment ahead.
    #[must_use]
    pub fn held_words(&self, held: Holding, waiting: usize, slot: impl Fn(i64) -> String) -> String {
        match held.reason {
            HoldReason::NoLooks => "Nothing to look at yet".to_owned(),
            HoldReason::AgentNotSupported => "Can't look around with this AI".to_owned(),
            HoldReason::Paused => "Paused".to_owned(),
            HoldReason::Failing => "Couldn't look. Trying again tomorrow".to_owned(),
            HoldReason::OutsideHours => match held.until {
                Some(until) => format!("Back {}", slot(until)),
                None => "Off for now".to_owned(),
            },
            HoldReason::DailyLimit => match self.looks_today {
                0 => "Looked enough for today".to_owned(),
                1 => "Looked once today".to_owned(),
                n => format!("Looked {n} times today"),
            },
            HoldReason::IdeasWaiting => match waiting {
                0 => "Waiting for your answers".to_owned(),
                1 => "Waiting for you to answer 1 idea".to_owned(),
                n => format!("Waiting for you to answer {n} ideas"),
            },
            HoldReason::PlanLimit => match self.stop_at_percent {
                0 => "Not looking now: your AI plan is almost used up".to_owned(),
                percent => format!("Not looking now: your AI plan is past {percent}%"),
            },
            HoldReason::Unknown => "Not looking around now".to_owned(),
        }
    }
}

/// The host's view, as the `initiative` watch last sent it.
#[derive(Clone, Debug, Default)]
pub struct Initiative {
    pub status: Status,
    members: Vec<MemberInitiative>,
    ideas: Vec<CrewIdea>,
    offers: Vec<RuleOffer>,
}

/// The rows this client can read. One it cannot read hides no other.
fn rows<T: DeserializeOwned>(value: &Value) -> Vec<T> {
    let rows = value.as_array().into_iter().flatten();
    rows.filter_map(|row| T::deserialize(row).ok()).collect()
}

impl Initiative {
    /// Take the host's whole view. A host whose view has no ideas is too old for them.
    pub fn replace(&mut self, value: &Value) {
        let Some(ideas) = value.get("ideas").filter(|ideas| ideas.is_array()) else {
            *self = Initiative { status: Status::Unsupported, ..Initiative::default() };
            return;
        };
        self.ideas = rows(ideas);
        // An older host has ideas and no offers.
        self.offers = value.get("offers").map(rows).unwrap_or_default();
        self.members = value.get("members").map(rows).unwrap_or_default();
        self.status = Status::Ready;
    }

    #[must_use]
    pub fn members(&self) -> &[MemberInitiative] {
        &self.members
    }

    #[must_use]
    pub fn member(&self, id: &str) -> Option<&MemberInitiative> {
        self.members.iter().find(|m| m.member_id == id)
    }

    /// Put a member's settings and looks a command answered with in the list, ahead of the watch.
    /// The watch may have brought a newer one by then, which stays.
    pub fn set_member(&mut self, member: MemberInitiative) {
        match self.members.iter_mut().find(|old| old.member_id == member.member_id) {
            Some(old) if old.revision > member.revision => {}
            Some(old) => *old = member,
            None => self.members.push(member),
        }
    }

    /// Put a look a command answered with among its member's, ahead of the watch.
    pub fn set_look(&mut self, look: CrewLook) {
        let Some(member) = self.members.iter_mut().find(|m| m.member_id == look.member_id) else { return };
        match member.looks.iter_mut().find(|old| old.id == look.id) {
            Some(old) if old.revision > look.revision => {}
            Some(old) => *old = look,
            None => member.looks.push(look),
        }
    }

    pub fn remove_look(&mut self, id: &str) {
        for member in &mut self.members {
            member.looks.retain(|look| look.id != id);
        }
    }

    #[must_use]
    pub fn look(&self, id: &str) -> Option<&CrewLook> {
        self.members.iter().flat_map(|m| &m.looks).find(|look| look.id == id)
    }

    /// How many ideas a member had since `at`. The host lists a week of them.
    #[must_use]
    pub fn ideas_since(&self, member: &str, at: i64) -> usize {
        self.ideas.iter().filter(|idea| idea.member_id == member && idea.created_at >= at).count()
    }

    /// Every idea the host lists, newest first, those answered of late included.
    #[must_use]
    pub fn ideas(&self) -> &[CrewIdea] {
        &self.ideas
    }

    #[must_use]
    pub fn idea(&self, id: &str) -> Option<&CrewIdea> {
        self.ideas.iter().find(|idea| idea.id == id)
    }

    /// Put one idea a command answered with in the list, ahead of the watch.
    pub fn upsert(&mut self, idea: CrewIdea) {
        match self.ideas.iter_mut().find(|old| old.id == idea.id) {
            Some(old) => *old = idea,
            None => self.ideas.push(idea),
        }
    }

    /// What an answer just did to an idea, ahead of the watch.
    pub fn set_state(&mut self, id: &str, state: IdeaState) {
        if let Some(idea) = self.ideas.iter_mut().find(|idea| idea.id == id) {
            idea.state = state;
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.ideas.retain(|idea| idea.id != id);
    }

    /// The rules a person may want, newest first.
    #[must_use]
    pub fn offers(&self) -> &[RuleOffer] {
        &self.offers
    }

    /// Take out an offer a command just closed, ahead of the watch.
    pub fn remove_offer(&mut self, id: &str) {
        self.offers.retain(|offer| offer.id != id);
    }

    /// How many of a member's ideas nobody has answered.
    #[must_use]
    pub fn waiting(&self, member: &str) -> usize {
        self.ideas.iter().filter(|idea| idea.member_id == member && idea.waits()).count()
    }

    /// The next moment a reason not to look ends by the clock.
    #[must_use]
    pub fn next_change(&self, now: i64) -> Option<i64> {
        self.members.iter().filter_map(|m| m.held(now)?.until).min()
    }
}

/// A started idea's title and text, from the host's post (`crew_posts` says which are its own).
#[must_use]
pub fn chat_marker(text: &str) -> Option<(&str, &str)> {
    crate::crew_routines::posted(MARKER, text)
}

#[cfg(test)]
#[path = "crew_initiative_tests.rs"]
mod tests;
