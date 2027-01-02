//! The Crew record: members, groups and the crew-wide pause, plus the
//! boundary validation every change passes before it is saved.

use std::collections::{BTreeMap, BTreeSet};

use parking_lot::Mutex;
use serde::{Deserialize, Deserializer, Serialize};
use troupe_protocol::ws::CrewFolder;

use super::place::{Place, PlaceChat};
use super::store::now_ms;
use crate::acp::orchestrator::SubagentApprovals;
use crate::web::auth::devices::{APPROVE_NOT_ALLOWED_CODE, APPROVE_NOT_ALLOWED_MESSAGE};

/// The record schema this build reads and writes. A file with a higher
/// `version` was saved by a newer host: it loads read-only.
pub const CREW_SCHEMA_VERSION: u32 = 2;
/// A member or group id: a lowercase slug of at most this many characters.
pub const MAX_ID_CHARS: usize = 48;
/// A member's or group's display name, and a member's job title.
pub const MAX_NAME_CHARS: usize = 80;
/// A group's brief, in bytes.
pub const MAX_BRIEF_BYTES: usize = 8 * 1024;
/// ROLE.md as one upsert may write it, and as much of it as a view reads.
pub const MAX_ROLE_BYTES: usize = 64 * 1024;
/// An avatar asset key, an agent id, a model, a mode, a config key, a
/// profile id and each entry of `worksIn` / `mcpServers`.
pub const MAX_KEY_CHARS: usize = 200;
/// One `brain.configOptions` value, in bytes.
pub const MAX_CONFIG_VALUE_BYTES: usize = 1024;
/// Entries in any one list or map of a member or group.
pub const MAX_LIST_ENTRIES: usize = 32;
/// Members in the crew.
pub const MAX_MEMBERS: usize = 100;
/// Groups in the crew.
pub const MAX_GROUPS: usize = 50;
/// Maximum unresolved let-go moves.
pub const MAX_PENDING_MOVES: usize = 100;
/// Let-go members' personal chats whose parked home is kept; past it the
/// oldest is forgotten, and that chat can no longer reopen.
pub const MAX_RETAINED_CHATS: usize = 1000;
/// 48-byte id plus separators and two u64 decimal fields.
pub const MAX_PARKED_NAME_BYTES: usize = MAX_ID_CHARS + 1 + 20 + 1 + 20;
/// The bounds of a group's hand-off hop cap.
pub const HOP_CAP_BOUNDS: (u8, u8) = (1, 10);
pub const DEFAULT_HOP_CAP: u8 = 3;

/// A member id that passed [`validate_slug`]. Only this type names a home
/// folder, so no filesystem path is ever built from an unchecked id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemberId(String);

impl MemberId {
    /// Check `id` and wrap it.
    pub fn parse(id: &str) -> Result<Self, CrewError> {
        validate_slug("member", id)?;
        Ok(Self(id.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for MemberId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A let-go whose folder move may not have finished: written in the same
/// save that removes the member, cleared once the folder is parked. Paths
/// are relative to the crew root: `from` is the member id, `to` is
/// `.let-go/<id>-<epoch ms>[-n]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingMove {
    pub id: String,
    pub from: String,
    pub to: String,
}

/// A chat of a member who was let go. The chat stays, and reopens in the
/// member's parked folder `.let-go/<home>`. While it is kept, no new member
/// takes its id. `home` is `None` when the member had no folder to park. The
/// personal chat goes on as a quick chat; the others only stay to be read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetainedChat {
    pub chat_id: String,
    pub member_id: String,
    #[serde(default)]
    pub home: Option<String>,
    #[serde(default, skip_serializing_if = "Place::is_personal")]
    pub place: Place,
    /// Its group was deleted, and the chat is to be.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    /// The member's name and face when it was let go; none in a row of an
    /// older host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// When it was let go (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_at: Option<u64>,
}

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
    pub id: String,
    pub name: String,
    /// An asset key, not a path or URL.
    #[serde(default)]
    pub avatar: Option<String>,
    /// The mark of the member's own picture ([`super::pictures`]), which is
    /// shown instead of `avatar`. An older host drops it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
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
    /// Folders on this computer the member works in. Host-owned like `chat_id`:
    /// only [`super::folders`] changes them. An older host drops them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<CrewFolder>,
    /// MCP server names; stored only, not enforced yet.
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    /// Members this one may hand work to.
    #[serde(default)]
    pub can_ask: Vec<String>,
    #[serde(default)]
    pub notify: Notify,
    #[serde(default)]
    pub initiative: Initiative,
    #[serde(default)]
    pub paused: bool,
    /// Runs one turn at a time, its personal chat's included, because its app
    /// allows one login ([`super::rooms::who_first`]).
    #[serde(default)]
    pub one_at_a_time: bool,
    /// The member's personal chat. Host-owned: an upsert keeps the stored
    /// value. Its other chats are in [`CrewState::place_chats`].
    #[serde(default)]
    pub chat_id: Option<String>,
    /// Epoch ms. Host-owned: set on the first upsert, kept after.
    #[serde(default)]
    pub created_at: u64,
}

/// A member as a client sends it: one that an older client does not know keeps
/// its stored value.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewMemberEdit {
    #[serde(flatten)]
    pub member: CrewMember,
    /// `None` when the client did not say. `null` takes the picture away.
    #[serde(default, deserialize_with = "said")]
    pub picture: Option<Option<String>>,
}

fn said<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(value).map(Some)
}

impl CrewMemberEdit {
    /// The member to store over `stored`.
    #[must_use]
    pub fn over(self, stored: Option<&CrewMember>) -> CrewMember {
        CrewMember {
            picture: self
                .picture
                .unwrap_or_else(|| stored.and_then(|member| member.picture.clone())),
            ..self.member
        }
    }
}

impl From<CrewMember> for CrewMemberEdit {
    fn from(member: CrewMember) -> Self {
        Self {
            picture: Some(member.picture.clone()),
            member,
        }
    }
}

/// Who answers a message that names nobody, in a group with a lead. A word that
/// only a newer host knows is read as the default, so it costs no group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "Option<serde_json::Value>")]
pub enum Answers {
    /// Everyone hears it and decides by itself.
    #[default]
    Everyone,
    Lead,
}

impl From<Option<serde_json::Value>> for Answers {
    fn from(word: Option<serde_json::Value>) -> Self {
        match word.as_ref().and_then(serde_json::Value::as_str) {
            Some("lead") => Self::Lead,
            _ => Self::Everyone,
        }
    }
}

/// A named set of members with an optional lead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub members: Vec<String>,
    #[serde(default)]
    pub lead: Option<String>,
    #[serde(default)]
    pub brief: String,
    /// How many hand-offs a request may take inside the group.
    #[serde(default = "default_hop_cap")]
    pub hop_cap: u8,
    /// Whether its members ask before they act in the group's turns. `Ask`
    /// overrules a member that is allowed everything; `AllowAll` changes
    /// nothing for one that asks.
    #[serde(default)]
    pub approvals: SubagentApprovals,
    /// Takes no new messages; everything else stays.
    #[serde(default)]
    pub archived: bool,
    /// Its members do not bring up in their own chats what was said here.
    #[serde(default)]
    pub keeps_to_itself: bool,
    #[serde(default)]
    pub answers: Answers,
    /// Grows with every change. Set by the host only; 0 in a record from
    /// before it had one.
    #[serde(default)]
    pub revision: u64,
}

impl CrewGroup {
    /// A new revision for a change. It follows the clock and is past every
    /// one this process handed out, so a group made again under the id of a
    /// deleted one does not start at one of its revisions.
    pub(super) fn touch(&mut self) {
        static LAST: Mutex<u64> = Mutex::new(0);
        let mut last = LAST.lock();
        *last = now_ms().max(self.revision.max(*last).saturating_add(1));
        self.revision = *last;
    }
}

/// A group as a client sends it: a field an older client does not know keeps
/// its stored value.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewGroupEdit {
    #[serde(flatten)]
    pub group: CrewGroup,
    #[serde(default)]
    pub approvals: Option<SubagentApprovals>,
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub keeps_to_itself: Option<bool>,
    #[serde(default)]
    pub answers: Option<Answers>,
    /// The revision the edit was made over, from beside the group in the
    /// request. Without one the edit replaces whatever is stored.
    #[serde(skip)]
    pub base_revision: Option<u64>,
}

impl CrewGroupEdit {
    /// The group to store over `stored`.
    #[must_use]
    pub fn over(self, stored: Option<&CrewGroup>) -> CrewGroup {
        CrewGroup {
            approvals: self
                .approvals
                .unwrap_or_else(|| stored.map_or_else(Default::default, |group| group.approvals)),
            archived: self
                .archived
                .unwrap_or_else(|| stored.is_some_and(|group| group.archived)),
            keeps_to_itself: self
                .keeps_to_itself
                .unwrap_or_else(|| stored.is_some_and(|group| group.keeps_to_itself)),
            answers: self
                .answers
                .unwrap_or_else(|| stored.map_or_else(Default::default, |group| group.answers)),
            revision: stored.map_or(0, |group| group.revision),
            ..self.group
        }
    }
}

impl From<CrewGroup> for CrewGroupEdit {
    fn from(group: CrewGroup) -> Self {
        Self {
            approvals: Some(group.approvals),
            archived: Some(group.archived),
            keeps_to_itself: Some(group.keeps_to_itself),
            answers: Some(group.answers),
            base_revision: None,
            group,
        }
    }
}

const fn default_hop_cap() -> u8 {
    DEFAULT_HOP_CAP
}

/// The whole record, as saved in `crew.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewState {
    #[serde(default)]
    pub rules: Vec<super::approvals::ApprovalRule>,
    pub version: u32,
    #[serde(default)]
    pub members: Vec<CrewMember>,
    #[serde(default)]
    pub groups: Vec<CrewGroup>,
    /// Epoch ms until which the whole crew is paused.
    #[serde(default)]
    pub paused_until: Option<u64>,
    /// Let-go folder moves to finish at the next boot or write.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_moves: Vec<PendingMove>,
    /// Let-go members' chats and where they reopen, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained_chats: Vec<RetainedChat>,
    /// The chats members on the crew have besides their personal one. An
    /// older host drops the list when it writes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub place_chats: Vec<PlaceChat>,
    /// Who worked in the deleted groups that kept to themselves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub private_work: Vec<super::private::PrivateWork>,
    /// The ids of the projects that everybody knows ([`super::projects`]). An
    /// older host drops them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<String>,
}

impl Default for CrewState {
    fn default() -> Self {
        Self {
            version: CREW_SCHEMA_VERSION,
            rules: Vec::new(),
            members: Vec::new(),
            groups: Vec::new(),
            paused_until: None,
            pending_moves: Vec::new(),
            retained_chats: Vec::new(),
            place_chats: Vec::new(),
            private_work: Vec::new(),
            projects: Vec::new(),
        }
    }
}

impl CrewState {
    #[must_use]
    pub fn member(&self, id: &str) -> Option<&CrewMember> {
        self.members.iter().find(|member| member.id == id)
    }

    #[must_use]
    pub fn group(&self, id: &str) -> Option<&CrewGroup> {
        self.groups.iter().find(|group| group.id == id)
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
        self.rules.retain(|rule| rule.member_id != id);
        for member in &mut self.members {
            member.can_ask.retain(|other| other != id);
        }
        for group in &mut self.groups {
            if !group.members.iter().any(|other| other == id) {
                continue;
            }
            group.members.retain(|other| other != id);
            if group.lead.as_deref() == Some(id) {
                group.lead = None;
            }
            group.touch();
        }
        true
    }
}

/// Why the host refused a Crew change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrewError {
    /// A field broke a boundary rule.
    Invalid(String),
    /// A field, list or the crew is over one of the size limits.
    TooLarge {
        what: String,
        limit: usize,
    },
    UnknownMember(String),
    UnknownGroup(String),
    /// No picture with that mark is stored here.
    UnknownPicture,
    /// The group is no longer at the revision the edit was made over.
    RevisionConflict {
        current: u64,
    },
    /// The record is kept as found and never written: it was saved by a
    /// newer Troupe, or it could not be read or backed up.
    ReadOnly {
        reason: String,
    },
    /// The record or a home folder could not be written.
    Io(String),
    /// The change lets a member ask less, from a device that may not approve.
    ApproveNotAllowed,
    /// A note is gone or was changed since, so a change of it was not taken
    /// back.
    NoteChanged,
}

impl std::fmt::Display for CrewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) | Self::Io(message) => f.write_str(message),
            Self::TooLarge { what, limit } => write!(f, "{what} is over the limit of {limit}"),
            Self::UnknownMember(id) => write!(f, "no crew member is named {id}"),
            Self::UnknownGroup(id) => write!(f, "no crew group is named {id}"),
            Self::UnknownPicture => f.write_str("the picture is not stored here"),
            Self::RevisionConflict { current } => write!(
                f,
                "the group changed since it was read: it is at revision {current}"
            ),
            Self::ReadOnly { reason } => write!(f, "the crew is read-only: {reason}"),
            Self::ApproveNotAllowed => f.write_str(APPROVE_NOT_ALLOWED_MESSAGE),
            Self::NoteChanged => f.write_str("the note is gone or was changed since"),
        }
    }
}

impl std::error::Error for CrewError {}

impl CrewError {
    /// The `/ws` error code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) | Self::TooLarge { .. } => "VALIDATION_ERROR",
            Self::UnknownMember(_) | Self::UnknownGroup(_) | Self::UnknownPicture => "not_found",
            Self::RevisionConflict { .. } => "REVISION_CONFLICT",
            Self::ReadOnly { .. } => "CREW_READ_ONLY",
            Self::Io(_) => "CREW_WRITE_FAILED",
            Self::ApproveNotAllowed => APPROVE_NOT_ALLOWED_CODE,
            Self::NoteChanged => "CREW_NOTE_CHANGED",
        }
    }

    /// The refusal for a record written by a newer Troupe.
    #[must_use]
    pub fn newer_schema(version: u64) -> Self {
        Self::ReadOnly {
            reason: newer_schema_reason(version),
        }
    }
}

/// Why a record from a newer Troupe is read-only.
#[must_use]
pub fn newer_schema_reason(version: u64) -> String {
    format!(
        "it was saved by a newer Troupe (version {version}, this build understands \
         {CREW_SCHEMA_VERSION}); upgrade Troupe to change it"
    )
}

fn too_large(what: impl Into<String>, limit: usize) -> CrewError {
    CrewError::TooLarge {
        what: what.into(),
        limit,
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

fn bounded_key(what: &str, value: &str) -> Result<(), CrewError> {
    if value.chars().count() > MAX_KEY_CHARS {
        return Err(too_large(format!("{what} (characters)"), MAX_KEY_CHARS));
    }
    Ok(())
}

fn bounded_list(what: &str, values: &[String], key_bound: bool) -> Result<(), CrewError> {
    if values.len() > MAX_LIST_ENTRIES {
        return Err(too_large(format!("{what} (entries)"), MAX_LIST_ENTRIES));
    }
    if key_bound {
        for value in values {
            bounded_key(&format!("an entry of {what}"), value)?;
        }
    }
    Ok(())
}

fn validate_brain(brain: &mut MemberBrain) -> Result<(), CrewError> {
    brain.agent_id = brain.agent_id.trim().to_string();
    if brain.agent_id.is_empty() {
        return Err(invalid("a member needs an agent (brain.agentId)"));
    }
    bounded_key("brain.agentId", &brain.agent_id)?;
    if let Some(model) = &brain.model {
        bounded_key("brain.model", model)?;
    }
    if let Some(mode) = &brain.mode {
        bounded_key("brain.mode", mode)?;
    }
    if brain.config_options.len() > MAX_LIST_ENTRIES {
        return Err(too_large("brain.configOptions (entries)", MAX_LIST_ENTRIES));
    }
    for (key, value) in &brain.config_options {
        bounded_key("a brain.configOptions key", key)?;
        if value.len() > MAX_CONFIG_VALUE_BYTES {
            return Err(too_large(
                format!("brain.configOptions.{key} (bytes)"),
                MAX_CONFIG_VALUE_BYTES,
            ));
        }
    }
    Ok(())
}

/// Normalize and check the member's own fields, without looking at the
/// rest of the crew. Answers the checked id.
pub fn validate_member_fields(member: &mut CrewMember) -> Result<MemberId, CrewError> {
    let id = MemberId::parse(&member.id)?;
    member.name = trimmed_name("member", "name", &member.name, true)?;
    member.title = trimmed_name("member", "title", &member.title, false)?;
    if let Some(avatar) = &member.avatar {
        bounded_key("avatar", avatar)?;
    }
    if let Some(profile) = &member.from_profile {
        bounded_key("fromProfile", profile)?;
    }
    validate_brain(&mut member.brain)?;
    dedupe(&mut member.can_ask);
    dedupe(&mut member.works_in);
    dedupe(&mut member.mcp_servers);
    bounded_list("canAsk", &member.can_ask, false)?;
    bounded_list("worksIn", &member.works_in, true)?;
    bounded_list("mcpServers", &member.mcp_servers, true)?;
    Ok(id)
}

/// Normalize and check one member against the record it joins. Ids in
/// `can_ask` must name other members of `state`.
pub fn validate_member(member: &mut CrewMember, state: &CrewState) -> Result<MemberId, CrewError> {
    let id = validate_member_fields(member)?;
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
    Ok(id)
}

/// Normalize and check one group against the record it joins.
pub fn validate_group(group: &mut CrewGroup, state: &CrewState) -> Result<(), CrewError> {
    validate_slug("group", &group.id)?;
    group.name = trimmed_name("group", "name", &group.name, true)?;
    group.brief = group.brief.trim().to_string();
    if group.brief.len() > MAX_BRIEF_BYTES {
        return Err(too_large("a group brief (bytes)", MAX_BRIEF_BYTES));
    }
    if !(HOP_CAP_BOUNDS.0..=HOP_CAP_BOUNDS.1).contains(&group.hop_cap) {
        return Err(invalid(format!(
            "hopCap must be between {} and {}",
            HOP_CAP_BOUNDS.0, HOP_CAP_BOUNDS.1
        )));
    }
    dedupe(&mut group.members);
    bounded_list("group members", &group.members, false)?;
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
        return Err(too_large("a role (bytes)", MAX_ROLE_BYTES));
    }
    Ok(())
}
