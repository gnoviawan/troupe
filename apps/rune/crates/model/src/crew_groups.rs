//! Groups: members who share one chat to work on one job. The host owns them and lists them in
//! the Crew watch. A change sends the whole group back, with every field this app does not know.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::crew::{CrewMemberView, MAX_SLUG, slug};

/// The host's bounds on a group (`crew/model.rs`).
pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_MEMBERS: usize = 32;
/// The brief's cap, in UTF-8 bytes.
pub const MAX_BRIEF_BYTES: usize = 8 * 1024;
pub const MIN_HOPS: u8 = 1;
pub const MAX_HOPS: u8 = 10;
pub const DEFAULT_HOPS: u8 = 3;
/// A new group starts with this many members. One that shrinks later keeps at least one.
pub const NEW_GROUP_MEMBERS: usize = 2;

const JUST_DO_IT: &str = "allowAll";
const ASK_FIRST: &str = "ask";
const EVERYONE: &str = "everyone";
const ONLY_LEAD: &str = "lead";
const KEEPS_TO_ITSELF: &str = "keepsToItself";

/// Whether an `approvals` of a member or a group is "Ask me first". None when it says neither.
#[must_use]
pub fn asks_first(approvals: Option<&str>) -> Option<bool> {
    match approvals {
        Some(ASK_FIRST) => Some(true),
        Some(JUST_DO_IT) => Some(false),
        _ => None,
    }
}

/// Who answers a message that names nobody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answers {
    /// Everybody reads it and answers by their role. The lead steps in when nobody does.
    #[default]
    Everyone,
    /// The lead alone.
    Lead,
    /// Nobody: a message has to name somebody.
    Named,
}

/// A host-owned group. A field the host leaves out, or sends in another shape, reads as its
/// default, so one odd group never hides the crew.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "BTreeMap<String, Value>")]
pub struct CrewGroupView {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
    /// Who answers a message that mentions nobody, or steps in when nobody else does.
    pub lead: Option<String>,
    /// The host's own word, or none from a host where the lead alone answers ([`Answers`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answers: Option<String>,
    /// What every member of the group is told.
    pub brief: String,
    /// How many hand-offs a request may take before the members ask.
    pub hop_cap: u8,
    /// The host's own word, or none from a host that does not know the setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approvals: Option<String>,
    pub archived: bool,
    /// Fields this app does not know, and known ones in a shape it does not. They are written
    /// last, so an odd field goes back as the host sent it until an edit replaces it.
    #[serde(flatten)]
    pub rest: BTreeMap<String, Value>,
}

impl From<BTreeMap<String, Value>> for CrewGroupView {
    fn from(mut raw: BTreeMap<String, Value>) -> Self {
        let mut group = Self::new(String::new(), String::new(), Vec::new());
        take(&mut raw, "id", &mut group.id);
        take(&mut raw, "name", &mut group.name);
        take(&mut raw, "members", &mut group.members);
        take(&mut raw, "lead", &mut group.lead);
        take(&mut raw, "answers", &mut group.answers);
        take(&mut raw, "brief", &mut group.brief);
        take(&mut raw, "approvals", &mut group.approvals);
        take(&mut raw, "archived", &mut group.archived);
        take(&mut raw, "hopCap", &mut group.hop_cap);
        let hops = group.hop_cap;
        group.hop_cap = hops.clamp(MIN_HOPS, MAX_HOPS);
        if group.hop_cap != hops {
            raw.insert("hopCap".to_owned(), hops.into());
        }
        if let Some(Value::Array(items)) = raw.get("members") {
            group.members = items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect();
        }
        group.rest = raw;
        group
    }
}

/// Move the field at `key` into its place, if it has the shape the place takes.
fn take<T: DeserializeOwned>(raw: &mut BTreeMap<String, Value>, key: &str, into: &mut T) {
    let read = raw.get(key).and_then(|value| T::deserialize(value).ok());
    if let Some(value) = read {
        *into = value;
        raw.remove(key);
    }
}

/// The view's groups. One without an id cannot be opened or changed, so it is left out.
pub(crate) fn read<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<CrewGroupView>, D::Error> {
    let Value::Array(rows) = Value::deserialize(from)? else { return Ok(Vec::new()) };
    Ok(rows
        .into_iter()
        .filter_map(|row| serde_json::from_value::<CrewGroupView>(row).ok())
        .filter(|group| !group.id.is_empty())
        .collect())
}

/// One edit of a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Name(String),
    Lead(Option<String>),
    Answers(Answers),
    Hops(u8),
    JustDoIt(bool),
    Archived(bool),
    /// Whether the members may bring up in their own chats what they did here.
    ToldElsewhere(bool),
    Brief(String),
    Add(String),
    Remove(String),
    /// Take a [`Change::Remove`] back: the teammate stands where they stood, `at`, and leads
    /// again if they did and nobody else does by now.
    PutBack { id: String, at: usize, led: bool },
}

impl CrewGroupView {
    /// A group with nothing but a name and members yet.
    #[must_use]
    pub fn new(id: String, name: String, members: Vec<String>) -> Self {
        Self {
            id,
            name,
            members,
            lead: None,
            answers: None,
            brief: String::new(),
            hop_cap: DEFAULT_HOPS,
            approvals: None,
            archived: false,
            rest: BTreeMap::new(),
        }
    }

    /// Which edit of the group this is. None from a host that does not count them.
    #[must_use]
    pub fn revision(&self) -> Option<i64> {
        self.rest.get("revision").and_then(Value::as_i64)
    }

    #[must_use]
    pub fn who_answers(&self) -> Answers {
        match (&self.lead, self.answers.as_deref()) {
            (None, _) => Answers::Named,
            (Some(_), None | Some(ONLY_LEAD)) => Answers::Lead,
            (Some(_), Some(_)) => Answers::Everyone,
        }
    }

    /// Whether members act without asking, unless one is set to ask.
    #[must_use]
    pub fn just_do_it(&self) -> bool {
        self.approvals.as_deref() == Some(JUST_DO_IT)
    }

    /// Whether the members may bring up in their own chats what they did here. None from a host
    /// that does not know the setting.
    #[must_use]
    pub fn told_elsewhere(&self) -> Option<bool> {
        self.rest.get(KEEPS_TO_ITSELF).and_then(Value::as_bool).map(|keeps| !keeps)
    }

    /// Make one edit. What the host would refuse changes nothing: a lead from outside the
    /// group, a group with nobody in it, more members than fit. A lead who leaves leads no more.
    pub fn apply(&mut self, change: &Change) {
        match change {
            Change::Name(name) => {
                self.name.clone_from(name);
                self.rest.remove("name");
            }
            Change::Lead(lead) => {
                if lead.as_ref().is_none_or(|id| self.members.contains(id)) {
                    self.lead.clone_from(lead);
                    self.rest.remove("lead");
                }
            }
            Change::Answers(Answers::Named) => self.apply(&Change::Lead(None)),
            Change::Answers(answers) => {
                // A host that does not say it has the lead answer alone.
                if *answers == Answers::Everyone || self.answers.is_some() {
                    self.answers = Some(if *answers == Answers::Everyone { EVERYONE } else { ONLY_LEAD }.to_owned());
                    self.rest.remove("answers");
                }
                // Both need somebody who leads.
                if self.lead.is_none() {
                    self.apply(&Change::Lead(self.members.first().cloned()));
                }
            }
            Change::Hops(hops) => {
                self.hop_cap = (*hops).clamp(MIN_HOPS, MAX_HOPS);
                self.rest.remove("hopCap");
            }
            Change::JustDoIt(on) => {
                self.approvals = Some(if *on { JUST_DO_IT } else { ASK_FIRST }.to_owned());
                self.rest.remove("approvals");
            }
            Change::Archived(on) => {
                self.archived = *on;
                self.rest.remove("archived");
            }
            Change::ToldElsewhere(on) => {
                self.rest.insert(KEEPS_TO_ITSELF.to_owned(), Value::Bool(!on));
            }
            Change::Brief(brief) => {
                self.brief.clone_from(brief);
                self.rest.remove("brief");
            }
            Change::Add(id) => {
                if !self.members.contains(id) && self.members.len() < MAX_MEMBERS {
                    self.members.push(id.clone());
                    self.rest.remove("members");
                }
            }
            Change::PutBack { id, at, led } => {
                if !self.members.contains(id) && self.members.len() < MAX_MEMBERS {
                    self.members.insert((*at).min(self.members.len()), id.clone());
                    self.rest.remove("members");
                    if *led && self.lead.is_none() {
                        self.lead = Some(id.clone());
                        self.rest.remove("lead");
                    }
                }
            }
            Change::Remove(id) => {
                if self.members.len() > 1 {
                    self.members.retain(|member| member != id);
                    self.rest.remove("members");
                    if self.lead.as_ref() == Some(id) {
                        self.lead = None;
                    }
                }
            }
        }
    }

    /// The members with the lead first, as the group's faces show them.
    pub fn lead_first(&self) -> impl Iterator<Item = &str> {
        let lead = self.lead.as_deref();
        lead.into_iter().chain(self.members.iter().map(String::as_str).filter(move |id| Some(*id) != lead))
    }

    /// "4 teammates · Nina leads".
    #[must_use]
    pub fn summary(&self, members: &[CrewMemberView]) -> String {
        let count = match self.members.len() {
            1 => "1 teammate".to_owned(),
            n => format!("{n} teammates"),
        };
        match self.lead_name(members) {
            Some(lead) => format!("{count} · {lead} leads"),
            None => count,
        }
    }

    #[must_use]
    pub fn lead_name<'a>(&self, members: &'a [CrewMemberView]) -> Option<&'a str> {
        let lead = self.lead.as_ref()?;
        members.iter().find(|m| m.id == *lead).map(|m| m.name.as_str())
    }
}

/// Whether the host knows `approvals` and `archived`. None until it has listed a group.
#[must_use]
pub fn host_knows_approvals(groups: &[CrewGroupView]) -> Option<bool> {
    (!groups.is_empty()).then(|| groups.iter().any(|group| group.approvals.is_some()))
}

/// Whether everybody can answer in a group here. None until the host has listed a group.
#[must_use]
pub fn host_knows_answers(groups: &[CrewGroupView]) -> Option<bool> {
    (!groups.is_empty()).then(|| groups.iter().any(|group| group.answers.is_some()))
}

/// The groups the rail lists, then the archived ones.
#[must_use]
pub fn split_archived(groups: &[CrewGroupView]) -> (Vec<&CrewGroupView>, Vec<&CrewGroupView>) {
    groups.iter().partition(|group| !group.archived)
}

/// A new group's id: its name as a slug, numbered when that one is taken.
#[must_use]
pub fn group_id(name: &str, groups: &[CrewGroupView]) -> String {
    let base = slug(name, "group");
    let taken = |id: &str| groups.iter().any(|group| group.id == id);
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| {
            let tail = format!("-{n}");
            let head = &base[..base.len().min(MAX_SLUG - tail.len())];
            format!("{}{tail}", head.trim_end_matches('-'))
        })
        .find(|id| !taken(id))
        .expect("a free number")
}

/// What letting a member go does to each group they are in.
#[must_use]
pub fn leaving_words(groups: &[CrewGroupView], members: &[CrewMemberView], id: &str, name: &str) -> Vec<String> {
    groups
        .iter()
        .filter(|group| group.members.iter().any(|member| member == id))
        .map(|group| {
            let mut words = format!("{name} leaves {}.", group.name);
            let mut staying = group.members.iter().filter(|member| *member != id);
            if let (Some(last), None) = (staying.next(), staying.next())
                && let Some(last) = members.iter().find(|m| m.id == *last)
            {
                words.push_str(&format!(" {} stays in it alone.", last.name));
            }
            if group.lead.as_deref() == Some(id) {
                words.push_str(&format!(" Nobody leads {} after that.", group.name));
            }
            words
        })
        .collect()
}

#[cfg(test)]
#[path = "crew_groups_tests.rs"]
mod tests;
