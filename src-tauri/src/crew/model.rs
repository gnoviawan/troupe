//! The Crew record: members, groups and the crew-wide pause, plus the
//! boundary validation every change passes before it is saved.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::acp::orchestrator::SubagentApprovals;

/// The record schema this build reads and writes. A file with a higher
/// `version` was saved by a newer host: it loads read-only.
pub const CREW_SCHEMA_VERSION: u32 = 1;
/// A member or group id: a lowercase slug of at most this many characters.
pub const MAX_ID_CHARS: usize = 48;
/// A member's or group's display name, and a member's job title.
pub const MAX_NAME_CHARS: usize = 80;
/// A group's brief.
pub const MAX_BRIEF_CHARS: usize = 4000;
/// ROLE.md as one upsert may write it.
pub const MAX_ROLE_BYTES: usize = 64 * 1024;
/// The bounds of a group's hand-off hop cap.
pub const HOP_CAP_BOUNDS: (u8, u8) = (1, 10);
pub const DEFAULT_HOP_CAP: u8 = 3;

/// A member's id: a slug that also names the member's home folder.
pub type MemberId = String;

/// Which of a member's events reach the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Notify {
    #[default]
    All,
    NeedsMe,
    Quiet,
}

/// How far a member acts without being asked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Initiative {
    Quiet,
    #[default]
    Suggest,
    Act,
}

/// The agent a member runs on, with the same knobs a sub-agent profile has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberBrain {
    pub agent_id: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub config_options: BTreeMap<String, String>,
}

/// One crew member. The role text lives in the member's home folder
/// (`ROLE.md`), never in the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewMember {
    pub id: MemberId,
    pub name: String,
    /// An asset key, not a path or URL.
    #[serde(default)]
    pub avatar: Option<String>,
    /// The job title, e.g. "Customer care".
    #[serde(default)]
    pub title: String,
    pub brain: MemberBrain,
    #[serde(default)]
    pub approvals: SubagentApprovals,
    /// The sub-agent profile the member was hired from, if any.
    #[serde(default)]
    pub from_profile: Option<String>,
    /// Project ids the member works in.
    #[serde(default)]
    pub works_in: Vec<String>,
    /// MCP server names; stored only, not enforced yet.
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    /// Members this one may hand work to.
    #[serde(default)]
    pub can_ask: Vec<MemberId>,
    #[serde(default)]
    pub notify: Notify,
    #[serde(default)]
    pub initiative: Initiative,
    #[serde(default)]
    pub paused: bool,
    /// The member's one home chat. Host-owned: an upsert keeps the stored
    /// value.
    #[serde(default)]
    pub chat_id: Option<String>,
    /// Epoch ms. Host-owned: set on the first upsert, kept after.
    #[serde(default)]
    pub created_at: u64,
}

/// A named set of members with an optional lead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub members: Vec<MemberId>,
    #[serde(default)]
    pub lead: Option<MemberId>,
    #[serde(default)]
    pub brief: String,
    /// How many hand-offs a request may take inside the group.
    #[serde(default = "default_hop_cap")]
    pub hop_cap: u8,
}

const fn default_hop_cap() -> u8 {
    DEFAULT_HOP_CAP
}

/// The whole record, as saved in `crew.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewState {
    pub version: u32,
    #[serde(default)]
    pub members: Vec<CrewMember>,
    #[serde(default)]
    pub groups: Vec<CrewGroup>,
    /// Epoch ms until which the whole crew is paused.
    #[serde(default)]
    pub paused_until: Option<u64>,
}

impl Default for CrewState {
    fn default() -> Self {
        Self {
            version: CREW_SCHEMA_VERSION,
            members: Vec::new(),
            groups: Vec::new(),
            paused_until: None,
        }
    }
}

impl CrewState {
    #[must_use]
    pub fn member(&self, id: &str) -> Option<&CrewMember> {
        self.members.iter().find(|member| member.id == id)
    }

    /// Remove `id` from the record: the member, its group seats, any lead
    /// it held and every other member's `can_ask`. `false` when no member
    /// had the id.
    pub fn remove_member(&mut self, id: &str) -> bool {
        let before = self.members.len();
        self.members.retain(|member| member.id != id);
        if self.members.len() == before {
            return false;
        }
        for member in &mut self.members {
            member.can_ask.retain(|other| other != id);
        }
        for group in &mut self.groups {
            group.members.retain(|other| other != id);
            if group.lead.as_deref() == Some(id) {
                group.lead = None;
            }
        }
        true
    }
}

/// Why the host refused a Crew change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrewError {
    /// A field broke a boundary rule.
    Invalid(String),
    UnknownMember(String),
    UnknownGroup(String),
    /// The record was saved by a newer Troupe; this build never writes it.
    NewerSchema(u32),
    /// The record or a home folder could not be written.
    Io(String),
}

impl std::fmt::Display for CrewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) | Self::Io(message) => f.write_str(message),
            Self::UnknownMember(id) => write!(f, "no crew member is named {id}"),
            Self::UnknownGroup(id) => write!(f, "no crew group is named {id}"),
            Self::NewerSchema(version) => write!(
                f,
                "the crew was saved by a newer Troupe (version {version}, this build \
                 understands {CREW_SCHEMA_VERSION}); upgrade Troupe to change it"
            ),
        }
    }
}

impl std::error::Error for CrewError {}

impl CrewError {
    /// The `/ws` error code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "VALIDATION_ERROR",
            Self::UnknownMember(_) | Self::UnknownGroup(_) => "not_found",
            Self::NewerSchema(_) => "CREW_READ_ONLY",
            Self::Io(_) => "CREW_WRITE_FAILED",
        }
    }
}

fn invalid(message: impl Into<String>) -> CrewError {
    CrewError::Invalid(message.into())
}

/// A slug: 1 to [`MAX_ID_CHARS`] of `a-z`, `0-9` and single inner hyphens.
/// It cannot start with a dot, so it never names `.let-go`.
pub fn validate_slug(kind: &str, id: &str) -> Result<(), CrewError> {
    let well_formed = !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--");
    if well_formed {
        Ok(())
    } else {
        Err(invalid(format!(
            "a {kind} id is 1 to {MAX_ID_CHARS} lowercase letters, digits and single hyphens; \
             got {id:?}"
        )))
    }
}

fn trimmed_name(kind: &str, field: &str, value: &str, required: bool) -> Result<String, CrewError> {
    let value = value.trim();
    if required && value.is_empty() {
        return Err(invalid(format!("a {kind} needs a {field}")));
    }
    if value.chars().count() > MAX_NAME_CHARS {
        return Err(invalid(format!(
            "a {kind} {field} is at most {MAX_NAME_CHARS} characters"
        )));
    }
    Ok(value.to_string())
}

/// Keep the first of each entry, dropping blanks.
fn dedupe(values: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    values.retain(|value| !value.trim().is_empty() && seen.insert(value.clone()));
}

/// Normalize and check one member against the record it joins. Ids in
/// `can_ask` must name other members of `state`.
pub fn validate_member(member: &mut CrewMember, state: &CrewState) -> Result<(), CrewError> {
    validate_slug("member", &member.id)?;
    member.name = trimmed_name("member", "name", &member.name, true)?;
    member.title = trimmed_name("member", "title", &member.title, false)?;
    member.brain.agent_id = member.brain.agent_id.trim().to_string();
    if member.brain.agent_id.is_empty() {
        return Err(invalid("a member needs an agent (brain.agentId)"));
    }
    dedupe(&mut member.can_ask);
    dedupe(&mut member.works_in);
    dedupe(&mut member.mcp_servers);
    for other in &member.can_ask {
        if *other == member.id {
            return Err(invalid(format!(
                "{} cannot list itself in canAsk",
                member.id
            )));
        }
        if state.member(other).is_none() {
            return Err(invalid(format!(
                "canAsk names {other}, who is not a crew member"
            )));
        }
    }
    Ok(())
}

/// Normalize and check one group against the record it joins.
pub fn validate_group(group: &mut CrewGroup, state: &CrewState) -> Result<(), CrewError> {
    validate_slug("group", &group.id)?;
    group.name = trimmed_name("group", "name", &group.name, true)?;
    group.brief = group.brief.trim().to_string();
    if group.brief.chars().count() > MAX_BRIEF_CHARS {
        return Err(invalid(format!(
            "a group brief is at most {MAX_BRIEF_CHARS} characters"
        )));
    }
    if !(HOP_CAP_BOUNDS.0..=HOP_CAP_BOUNDS.1).contains(&group.hop_cap) {
        return Err(invalid(format!(
            "hopCap must be between {} and {}",
            HOP_CAP_BOUNDS.0, HOP_CAP_BOUNDS.1
        )));
    }
    dedupe(&mut group.members);
    for member in &group.members {
        if state.member(member).is_none() {
            return Err(invalid(format!(
                "the group names {member}, who is not a crew member"
            )));
        }
    }
    if let Some(lead) = &group.lead {
        if !group.members.contains(lead) {
            return Err(invalid(format!(
                "the lead {lead} is not a member of the group"
            )));
        }
    }
    Ok(())
}

/// Check that a role text fits ROLE.md.
pub fn validate_role(role: &str) -> Result<(), CrewError> {
    if role.len() > MAX_ROLE_BYTES {
        return Err(invalid(format!(
            "a role is at most {} KiB",
            MAX_ROLE_BYTES / 1024
        )));
    }
    Ok(())
}
