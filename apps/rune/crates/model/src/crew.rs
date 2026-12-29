//! Crew workspace state for the Rune client: Code vs Crew mode, each
//! workspace's last place, the member and group lists the shell draws, and
//! Today's Needs you / Working now rows from chat activity flags.
//!
//! Members are filled from the host-owned Crew watch. The list
//! starts empty. Mode lives here, never in sidebar layout, shell layout or
//! workspace tabs.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use troupe_protocol::ws::CrewNoteFrom;

use crate::chat_activity::{ChatActivity, chat_needs_you};
use crate::crew_asks::AsksView;
use crate::crew_face::Face;
use crate::crew_groups::CrewGroupView;
use crate::crew_places::Seats;
use crate::workspace::GroupPlace;

/// Device-store key for this client's Crew place (`device/<id>/crew/workspace`).
pub const KEY: &str = "crew/workspace";

/// Shown where the user's computer has a Troupe from before Crew.
pub const OUTDATED: &str = "Your computer has an older Troupe. Update it to use Crew.";

/// Shown when the computer gives no crew for any other reason.
pub const UNAVAILABLE: &str = "Your crew couldn't be opened. Troupe looks again when it reconnects.";

/// What a crew the host only reads says, from the host's reason.
#[must_use]
pub fn read_only_words(reason: Option<&str>) -> &'static str {
    if reason.is_some_and(|why| why.contains("newer Troupe")) { OUTDATED } else { "Your crew can't be changed right now." }
}

/// ROLE.md as one upsert may write it, mirroring the host's `MAX_ROLE_BYTES`.
/// The cap is in UTF-8 bytes, not characters.
pub const MAX_ROLE_BYTES: usize = 64 * 1024;

/// The longest whole-character prefix of `text` the host accepts as ROLE.md.
#[must_use]
pub fn clip_role_bytes(text: &str) -> &str {
    clip_bytes(text, MAX_ROLE_BYTES)
}

/// The longest whole-character prefix of `text` that is at most `max` UTF-8 bytes.
#[must_use]
pub fn clip_bytes(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The role field's visible byte counter.
#[must_use]
pub fn role_bytes_counter(text: &str) -> String {
    format!("{} / {MAX_ROLE_BYTES} bytes", text.len())
}

/// Which workspace the window shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceMode {
    #[default]
    Code,
    Crew,
}

/// A page inside the Crew shell.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CrewPage {
    #[default]
    Today,
    Schedule,
    Activity,
    Chat {
        session_id: String,
    },
    Settings,
    Member {
        id: String,
    },
    Group {
        id: String,
    },
}

/// A host-owned member, with unknown fields preserved for round-trip edits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrewMemberView {
    pub id: String,
    pub name: String,
    #[serde(default, rename = "title", alias = "job")]
    pub job: String,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub chat_id: Option<String>,
    /// Keep host fields, including brain settings, intact on a partial edit.
    #[serde(flatten)]
    pub rest: BTreeMap<String, Value>,
}

/// The member field of [`CrewMemberView::one_at_a_time`].
pub const ONE_AT_A_TIME: &str = "oneAtATime";

impl CrewMemberView {
    /// "Just do it": what no rule allows is allowed all the same, but for what always asks.
    #[must_use]
    pub fn just_does_it(&self) -> bool {
        self.rest.get("approvals").and_then(Value::as_str) == Some("allowAll")
    }

    /// Whether they do one thing at a time. None on a host that does not have the setting.
    #[must_use]
    pub fn one_at_a_time(&self) -> Option<bool> {
        self.rest.get(ONE_AT_A_TIME).and_then(Value::as_bool)
    }
}

/// A chat of the crew: whose it is, and the group it is for when it is not their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrewChat<'a> {
    pub member: &'a CrewMemberView,
    pub group: Option<&'a str>,
}

/// What this device last saved of the two-workspace place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub mode: WorkspaceMode,
    #[serde(default)]
    pub crew_page: CrewPage,
    #[serde(default)]
    pub last_code_tab: Option<String>,
    #[serde(default)]
    pub detailed: bool,
    /// Device preference for Code’s Crew section, outside the sidebar layout.
    #[serde(default)]
    pub code_rail_collapsed: bool,
    /// "About this group" beside a conversation was closed on this device.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group_panel_closed: bool,
    /// The member last opened or asked on this device.
    #[serde(default)]
    pub last_member: Option<String>,
    /// The tabs of groups and of Crew's pages in Code's panes, by project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub group_tabs: BTreeMap<String, Vec<GroupPlace>>,
    /// Why the messenger did not work when Today's line about it was put away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messenger_put_away: Option<String>,
}

/// Live Crew view state. Members and groups stay empty until the host lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub mode: WorkspaceMode,
    pub crew_page: CrewPage,
    pub last_crew_page: CrewPage,
    pub last_code_tab: Option<String>,
    pub members: Vec<CrewMemberView>,
    pub groups: Vec<CrewGroupView>,
    pub roles: BTreeMap<String, String>,
    pub truncated_roles: Vec<String>,
    pub paused_until: Option<u64>,
    pub read_only: bool,
    pub read_only_reason: Option<String>,
    /// How much each member asks, by the host's word. None from a host that does not say.
    pub asks: Option<AsksView>,
    /// Whether a teammate can go on with another AI in their own chat. An older host cannot.
    pub takes_another_ai: bool,
    /// Whether a teammate can be given folders ([`crate::crew_folders`]). An older host cannot.
    pub takes_folders: bool,
    /// What each chat of the crew is for ([`crate::crew_places`]).
    pub(crate) seats: Seats,
    pub loaded: bool,
    /// Why the host gave no Crew view (no Crew support, or a refused watch).
    pub unavailable: Option<String>,
    pub detailed: bool,
    pub code_rail_collapsed: bool,
    /// As in [`Record::group_panel_closed`].
    pub group_panel_closed: bool,
    pub last_member: Option<String>,
    /// As in [`Record::group_tabs`].
    pub group_tabs: BTreeMap<String, Vec<GroupPlace>>,
    /// As in [`Record::messenger_put_away`].
    pub messenger_put_away: Option<String>,
    pub member_chat: MemberChat,
    pub open_attempt: u64,
    /// The host this device's place was last linked to.
    pub host: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            mode: WorkspaceMode::Code,
            crew_page: CrewPage::Today,
            last_crew_page: CrewPage::Today,
            last_code_tab: None,
            members: Vec::new(),
            groups: Vec::new(),
            roles: BTreeMap::new(),
            truncated_roles: Vec::new(),
            paused_until: None,
            read_only: false,
            read_only_reason: None,
            asks: None,
            takes_another_ai: false,
            takes_folders: false,
            seats: Seats::default(),
            loaded: false,
            unavailable: None,
            detailed: false,
            code_rail_collapsed: false,
            group_panel_closed: false,
            last_member: None,
            group_tabs: BTreeMap::new(),
            messenger_put_away: None,
            member_chat: MemberChat::Idle,
            open_attempt: 0,
            host: None,
        }
    }
}

/// One Today row: a chat of the crew that needs the user, or one that is working.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TodayRow<'a> {
    pub session_id: &'a str,
    pub chat: CrewChat<'a>,
}

/// Needs you, then Working now. A chat that needs you is not also listed as working.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TodayBoard<'a> {
    pub needs_you: Vec<TodayRow<'a>>,
    pub working: Vec<TodayRow<'a>>,
}

impl State {
    /// A new link to `host`. The host's view is always read again; this device's place
    /// survives only a reconnect to the same host. Returns whether the place was kept.
    pub fn relink(&mut self, host: &str) -> bool {
        let same_host = self.host.as_deref() == Some(host);
        let old = std::mem::take(self);
        self.host = Some(host.to_owned());
        // Stays monotonic, so a reply to an attempt made on the old link never matches.
        self.open_attempt = old.open_attempt;
        if same_host {
            self.mode = old.mode;
            self.crew_page = old.crew_page;
            self.last_crew_page = old.last_crew_page;
            self.last_code_tab = old.last_code_tab;
            self.detailed = old.detailed;
            self.code_rail_collapsed = old.code_rail_collapsed;
            self.group_panel_closed = old.group_panel_closed;
            self.last_member = old.last_member;
            self.group_tabs = old.group_tabs;
            self.messenger_put_away = old.messenger_put_away;
        }
        same_host
    }

    /// Only a successful Crew watch establishes support on this host.
    #[must_use]
    pub fn code_rail_visible(&self) -> bool {
        self.loaded && self.unavailable.is_none()
    }

    /// The saved record of mode and place.
    #[must_use]
    pub fn record(&self) -> Record {
        Record {
            mode: self.mode,
            crew_page: self.crew_page.clone(),
            last_code_tab: self.last_code_tab.clone(),
            detailed: self.detailed,
            code_rail_collapsed: self.code_rail_collapsed,
            group_panel_closed: self.group_panel_closed,
            last_member: self.last_member.clone(),
            group_tabs: self.group_tabs.clone(),
            messenger_put_away: self.messenger_put_away.clone(),
        }
    }

    /// Who a sentence with no member goes to: the member last used on this device while they
    /// are still on the crew, else the first member.
    #[must_use]
    pub fn ask_target(&self) -> Option<&CrewMemberView> {
        self.last_member
            .as_ref()
            .and_then(|id| self.members.iter().find(|m| &m.id == id))
            .or_else(|| self.members.first())
    }

    /// Apply a saved record. Unknown pages fall back to Today.
    pub fn hydrate(&mut self, record: Record) {
        self.detailed = record.detailed;
        self.code_rail_collapsed = record.code_rail_collapsed;
        self.group_panel_closed = record.group_panel_closed;
        self.last_member = record.last_member;
        self.group_tabs = record.group_tabs;
        self.messenger_put_away = record.messenger_put_away;
        self.mode = record.mode;
        self.crew_page = record.crew_page;
        self.last_crew_page = self.crew_page.clone();
        self.last_code_tab = record.last_code_tab.filter(|id| !id.is_empty());
    }

    /// Switch workspace and restore that workspace's last place.
    /// `code_tab` is the Code tab on screen when leaving Code.
    pub fn switch(&mut self, mode: WorkspaceMode, code_tab: Option<String>) {
        if self.mode == mode {
            return;
        }
        match mode {
            WorkspaceMode::Crew => {
                self.last_code_tab = code_tab.filter(|id| !id.is_empty());
                self.crew_page = self.last_crew_page.clone();
            }
            WorkspaceMode::Code => {
                self.last_crew_page = self.crew_page.clone();
            }
        }
        self.mode = mode;
    }

    /// Open a Crew page and remember it as this workspace's place. The workspace on screen stays:
    /// Code goes to Crew only from a control that says so.
    pub fn open_page(&mut self, page: CrewPage) {
        self.crew_page = page.clone();
        self.last_crew_page = page;
    }

    /// The Crew workspace with `page` in it, for a scene or a test that starts there.
    pub fn enter(&mut self, page: CrewPage) {
        self.mode = WorkspaceMode::Crew;
        self.open_page(page);
    }

    /// Whose chat `chat` is, or None for a chat of the computer that no teammate owns.
    #[must_use]
    pub fn crew_chat(&self, chat: &str) -> Option<CrewChat<'_>> {
        let seat = self.seat(chat)?;
        Some(CrewChat { member: seat.member?, group: seat.place.group() })
    }

    /// The chat the Crew shell is drawing, if the current page is a chat.
    #[must_use]
    pub fn open_chat(&self) -> Option<&str> {
        match &self.crew_page {
            CrewPage::Chat { session_id } if self.mode == WorkspaceMode::Crew => Some(session_id),
            CrewPage::Member { id } if self.mode == WorkspaceMode::Crew => {
                match &self.member_chat {
                    MemberChat::Open { member_id, chat_id } if id == member_id => Some(chat_id),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// State and delta both carry the entire authoritative host view.
    pub fn apply_watch(&mut self, value: Value) -> Result<(), serde_json::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct View {
            members: Vec<CrewMemberView>,
            #[serde(default, deserialize_with = "crate::crew_groups::read")]
            groups: Vec<CrewGroupView>,
            #[serde(default)]
            roles: BTreeMap<String, String>,
            #[serde(default)]
            truncated_roles: Vec<String>,
            #[serde(default)]
            paused_until: Option<u64>,
            #[serde(default)]
            read_only: bool,
            #[serde(default)]
            read_only_reason: Option<String>,
            #[serde(default)]
            asks: Option<Value>,
            #[serde(default)]
            retained_chats: Option<Value>,
            #[serde(default)]
            takes_another_ai: bool,
            #[serde(default)]
            takes_folders: bool,
        }
        let v: View = serde_json::from_value(value)?;
        self.seats = Seats::read(&v.members, v.retained_chats.as_ref());
        self.members = v.members;
        self.groups = v.groups;
        self.roles = v.roles;
        self.truncated_roles = v.truncated_roles;
        self.paused_until = v.paused_until;
        self.read_only = v.read_only;
        self.read_only_reason = v.read_only_reason;
        self.asks = AsksView::read(v.asks.as_ref());
        self.takes_another_ai = v.takes_another_ai;
        self.takes_folders = v.takes_folders;
        self.loaded = true;
        self.unavailable = None;
        Ok(())
    }

    /// The Crew watch failed before the host sent a view. A view already shown stays.
    pub fn watch_failed(&mut self, reason: &str) {
        if !self.loaded {
            self.unavailable = Some(reason.to_owned());
        }
    }

    /// Why Hire is off, if it is.
    #[must_use]
    pub fn hire_blocked(&self) -> Option<String> {
        if let Some(reason) = &self.unavailable {
            return Some(reason.clone());
        }
        if self.read_only {
            // The banner over the page has the computer's own words.
            return Some(read_only_words(self.read_only_reason.as_deref()).into());
        }
        (!self.loaded).then(|| "The crew is still loading.".into())
    }

    /// The host keeps an expired deadline in the record; only future deadlines pause work.
    pub fn paused_at(&self, now_ms: u64) -> bool {
        self.paused_until.is_some_and(|until| until > now_ms)
    }

    pub fn begin_member_chat(&mut self, id: &str) -> u64 {
        self.open_attempt += 1;
        self.member_chat = MemberChat::Opening {
            member_id: id.into(),
            attempt: self.open_attempt,
        };
        self.open_attempt
    }

    /// Ignore replies for a member the user has since left.
    pub fn settle_member_chat(&mut self, id: &str, attempt: u64, result: Result<String, String>) {
        if !matches!(&self.member_chat, MemberChat::Opening { member_id, attempt: current } if member_id == id && *current == attempt)
        {
            return;
        }
        self.member_chat = match result {
            Ok(chat_id) => MemberChat::Open {
                member_id: id.into(),
                chat_id,
            },
            Err(message) => MemberChat::Error {
                member_id: id.into(),
                message,
            },
        };
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MemberChat {
    #[default]
    Idle,
    Opening {
        member_id: String,
        attempt: u64,
    },
    Open {
        member_id: String,
        chat_id: String,
    },
    Error {
        member_id: String,
        message: String,
    },
}

/// The longest id the host accepts for a member or a group.
pub(crate) const MAX_SLUG: usize = 48;

/// A new member's id.
pub fn member_slug(name: &str) -> String {
    slug(name, "teammate")
}

/// The host accepts ASCII lowercase slugs of at most 48 characters. A name with nothing to
/// use gives `fallback`.
pub(crate) fn slug(name: &str, fallback: &str) -> String {
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() == MAX_SLUG {
            break;
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        fallback.into()
    } else {
        slug.into()
    }
}

/// Hiring presets only describe work; the host still owns the hired member. Each job card
/// shows its own face, which picking the job gives the new teammate.
pub const JOBS: [(&str, Face, &str); 7] = [
    (
        "Writer",
        Face::new(1, 3, 0, 0, 4),
        "Write captions, product pages and the newsletter in our voice. Ask before publishing.",
    ),
    (
        "Scheduler",
        Face::new(4, 2, 1, 0, 2),
        "Help with bookings, reminders and the calendar. Ask before changing appointments.",
    ),
    (
        "Orders",
        Face::new(3, 1, 2, 0, 1),
        "Help with orders, stock and couriers. Ask before changing an order.",
    ),
    (
        "Website",
        Face::new(0, 0, 0, 1, 1),
        "Keep the shop site up to date. Ask before publishing changes.",
    ),
    (
        "Designer",
        Face::new(2, 6, 0, 0, 3),
        "Create promo images and menu boards. Ask before publishing.",
    ),
    (
        "Researcher",
        Face::new(5, 7, 1, 0, 5),
        "Research prices and suppliers. Cite sources and ask before taking action.",
    ),
    (
        "Custom",
        Face::new(0, 4, 3, 2, 0),
        "Describe what this teammate will do. Ask before taking external actions.",
    ),
];

/// Only accept a bounded slug from the host's explicit retry suggestion.
pub fn suggested_id(message: &str) -> Option<String> {
    let id = message.split("; hire as ").nth(1)?.trim();
    (id.len() <= 48
        && !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'))
    .then(|| id.to_owned())
}

/// Simple retains human and agent messages; thoughts and tools stay in Detailed.
pub fn simple_message(role: &crate::acp::types::Role) -> bool {
    matches!(
        role,
        crate::acp::types::Role::User | crate::acp::types::Role::Agent
    )
}

/// How many of the chats `chat` accepts need the user (Today: the crew's; a member row:
/// that member's home chat).
#[must_use]
pub fn needs_you(activity: &ChatActivity, mut chat: impl FnMut(&str) -> bool) -> usize {
    activity
        .sessions
        .iter()
        .filter(|&(id, record)| chat(id.as_str()) && chat_needs_you(Some(record), None))
        .count()
}

/// Today's heading for `count` chats that need the user.
#[must_use]
pub fn needs_you_title(count: usize) -> String {
    match count {
        1 => "1 thing needs you".to_owned(),
        n => format!("{n} things need you"),
    }
}

/// Today's rows from the host's per-chat activity: the chats of the crew and no other.
#[must_use]
pub fn today_board<'a>(crew: &'a State, activity: &'a ChatActivity) -> TodayBoard<'a> {
    let mut board = TodayBoard::default();
    for (session_id, record) in &activity.sessions {
        let Some(chat) = crew.crew_chat(session_id) else { continue };
        let row = TodayRow { session_id, chat };
        if chat_needs_you(Some(record), None) {
            board.needs_you.push(row);
        } else if record.busy {
            board.working.push(row);
        }
    }
    board
}

/// `member` as one `crew_member_upsert` value. Unknown host fields ride in `rest`, so a
/// partial edit never drops a field another client wrote.
#[must_use]
pub fn member_json(member: &CrewMemberView) -> Value {
    serde_json::to_value(member).expect("crew member serializes")
}

/// One string-list member field (`mcpServers`, `canAsk`, `worksIn`). Anything that is not a
/// string is ignored rather than echoed back as an id.
#[must_use]
pub fn member_string_list(member: &CrewMemberView, key: &str) -> Vec<String> {
    member
        .rest
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// `member` with `entry` present in or absent from the string-list field `key`. The list is
/// always sent, including the empty list, so removing the last entry reaches the host.
#[must_use]
pub fn upsert_member_list(
    member: &CrewMemberView,
    key: &str,
    entry: &str,
    on: bool,
) -> Value {
    let mut value = member_json(member);
    let mut list = member_string_list(member, key);
    list.retain(|item| item != entry);
    if on {
        list.push(entry.to_owned());
    }
    value[key] = Value::from(list);
    value
}

/// `member` with one scalar or object field changed, every unknown field preserved.
#[must_use]
pub fn set_member_field(member: &CrewMemberView, key: &str, field: Value) -> Value {
    let mut value = member_json(member);
    value[key] = field;
    value
}

/// A string brain config option (`brain.configOptions.<key>`).
#[must_use]
pub fn brain_config_value<'a>(member: &'a CrewMemberView, key: &str) -> Option<&'a str> {
    member
        .rest
        .get("brain")?
        .get("configOptions")?
        .get(key)?
        .as_str()
}

/// `member` with one string brain config option changed, preserving its agent id and every
/// option the About page does not know.
#[must_use]
pub fn set_brain_config(member: &CrewMemberView, key: &str, pick: &str) -> Value {
    let mut value = member_json(member);
    let mut brain = value
        .get("brain")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    brain["configOptions"][key] = Value::from(pick);
    value["brain"] = brain;
    value
}

/// The longest memory note the host accepts, in Unicode characters.
pub const MAX_MEMORY_NOTE_CHARS: usize = 500;
/// How many notes the Memory tab shows before its "Show more" row.
pub const MEMORY_NOTES_SHOWN: usize = 5;

/// One note in a member's MEMORY.md.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryNote {
    pub id: String,
    pub text: String,
    pub added_at: Option<f64>,
    /// Who wrote it as it is now, and where. None when the host did not see that, or is older.
    pub from: Option<CrewNoteFrom>,
    /// The groups that keep it to themselves. Empty for a note that counts everywhere, and from an
    /// older host.
    pub only_in: Vec<String>,
}

/// The memory list a host memory command returns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryView {
    pub notes: Vec<MemoryNote>,
    pub file: String,
    pub truncated: bool,
    /// What `crew_remembered_set` takes to undo the change this answers. An older host has none.
    pub change_id: Option<String>,
}

/// `text` as a single memory note, or why the host would refuse it.
pub fn clean_memory_note(text: &str) -> Result<String, &'static str> {
    let note = text.trim();
    if note.is_empty() {
        return Err("empty");
    }
    if note.contains(['\n', '\r']) {
        return Err("multiline");
    }
    if note.chars().count() > MAX_MEMORY_NOTE_CHARS {
        return Err("too long");
    }
    Ok(note.to_owned())
}

/// Parse the direct response of `crew_member_memory*`; a `{ "memory": ... }` envelope is
/// accepted too so the client does not depend on an implementation detail of the pending host PR.
pub fn parse_memory(value: &Value) -> Result<MemoryView, String> {
    let value = value
        .get("memory")
        .filter(|v| v.is_object())
        .unwrap_or(value);
    let object = value
        .as_object()
        .ok_or_else(|| "The host returned memory in a shape this client does not know.".to_owned())?;
    let notes = object
        .get("notes")
        .and_then(Value::as_array)
        .ok_or_else(|| "The host returned memory without its notes.".to_owned())?
        .iter()
        .map(|note| {
            Ok(MemoryNote {
                id: note
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "A memory note has no id.".to_owned())?
                    .to_owned(),
                text: note
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "A memory note has no text.".to_owned())?
                    .to_owned(),
                added_at: note
                    .get("addedAt")
                    .and_then(Value::as_f64)
                    .map(|seconds| seconds * 1000.0),
                from: note.get("from").and_then(|from| serde_json::from_value(from.clone()).ok()),
                only_in: note.get("onlyIn").and_then(|ids| serde_json::from_value(ids.clone()).ok()).unwrap_or_default(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(MemoryView {
        notes,
        file: object
            .get("file")
            .and_then(Value::as_str)
            .unwrap_or("MEMORY.md")
            .to_owned(),
        truncated: object
            .get("truncated")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        change_id: object.get("changeId").and_then(Value::as_str).map(str::to_owned),
    })
}

/// The notes on screen and how many the collapsed list hides.
#[must_use]
pub fn visible_memory_notes(notes: &[MemoryNote], show_all: bool) -> (&[MemoryNote], usize) {
    let shown = if show_all {
        notes.len()
    } else {
        notes.len().min(MEMORY_NOTES_SHOWN)
    };
    (&notes[..shown], notes.len() - shown)
}

#[cfg(test)]
#[path = "crew_tests.rs"]
mod tests;
