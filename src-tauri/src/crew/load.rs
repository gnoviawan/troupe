//! Reading `crew.json` at boot, and finishing let-go folder moves a crash
//! interrupted.
//!
//! Only a missing file starts an empty, writable crew. Every other way a
//! file can be wrong keeps its bytes:
//! - unreadable, or a backup that could not be made: the store is
//!   read-only, so the only copy is never replaced;
//! - a `version` newer than this build (read from raw JSON, before typed
//!   decoding, so a changed shape still counts as newer): read-only;
//! - not JSON or not this schema: copied to `crew.json.corrupt-<ms>` first,
//!   then an empty crew loads;
//! - entries that break the upsert rules, and chat rows this build cannot
//!   read: dropped from memory, the whole file copied to
//!   `crew.json.invalid-<ms>` first.

use std::collections::{BTreeSet, HashSet};
use std::fmt::Display;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::home::{is_parked_name, let_go_stamp, CrewHomes, LET_GO_DIR};
use super::model::{
    newer_schema_reason, validate_group, validate_member, validate_member_fields, CrewState,
    MemberId, PendingMove, RetainedChat, CREW_SCHEMA_VERSION, MAX_GROUPS, MAX_MEMBERS,
    MAX_PENDING_MOVES, MAX_RETAINED_CHATS,
};
use super::place::{cut_retained, PlaceChat};

/// The record as boot found it.
#[derive(Debug)]
pub(super) struct Loaded {
    pub state: CrewState,
    /// Why the record must never be written, when it must not.
    pub read_only: Option<String>,
    /// The file was there and every entry of it loaded. Otherwise a member
    /// who is not in `state` may still exist.
    pub whole: bool,
}

impl Loaded {
    fn writable(state: CrewState) -> Self {
        Self {
            state,
            read_only: None,
            whole: true,
        }
    }

    /// Writable, but not all that the crew was.
    fn partial(state: CrewState) -> Self {
        Self {
            whole: false,
            ..Self::writable(state)
        }
    }

    fn read_only(state: CrewState, reason: String) -> Self {
        log::warn!("[crew] the crew is read-only; see the Crew view for recovery details");
        Self {
            state,
            read_only: Some(reason),
            whole: false,
        }
    }
}

type Backup<'a> = &'a dyn Fn(&Path, &[u8], &str) -> io::Result<PathBuf>;

pub(super) fn load(path: &Path) -> Loaded {
    load_with(path, &copy_aside)
}

/// [`load`] with the backup step injectable, so tests can make it fail.
pub(super) fn load_with(path: &Path, backup: Backup<'_>) -> Loaded {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Loaded::partial(CrewState::default());
        }
        Err(error) => {
            return Loaded::read_only(
                CrewState::default(),
                format!("crew.json could not be read ({error}); fix it and restart Troupe"),
            );
        }
    };
    let mut value: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(error) => return corrupt(path, &bytes, &not_json(&error), &error, backup),
    };
    let Some(version) = value
        .as_object()
        .and_then(|object| object.get("version"))
        .and_then(Value::as_u64)
    else {
        return corrupt(path, &bytes, NO_VERSION, &NO_VERSION, backup);
    };
    let unreadable = drop_unreadable_chats(&mut value);
    if version > u64::from(CREW_SCHEMA_VERSION) {
        // Shown as far as it decodes; nothing from it is ever written.
        let state = serde_json::from_value::<CrewState>(value)
            .map(|state| sanitize(state).0)
            .unwrap_or_default();
        return Loaded::read_only(state, newer_schema_reason(version));
    }
    let state = match serde_json::from_value::<CrewState>(value) {
        Ok(state) => state,
        Err(error) => return corrupt(path, &bytes, OTHER_SHAPE, &error, backup),
    };
    let (state, invalid) = sanitize(state);
    let dropped = [unreadable, invalid].concat();
    if dropped.is_empty() {
        return Loaded::writable(state);
    }
    for why in &dropped {
        log::warn!("[crew] dropped an invalid entry: {why}");
    }
    match backup(path, &bytes, "invalid") {
        Ok(_) => {
            log::warn!(
                "[crew] {} invalid entries dropped; the original record was copied aside",
                dropped.len()
            );
            Loaded::partial(state)
        }
        Err(error) => Loaded::read_only(
            state,
            format!(
                "{} invalid entries were found and the file could not be copied aside \
                 ({error}); it is kept untouched",
                dropped.len()
            ),
        ),
    }
}

const NO_VERSION: &str = "it has no numeric version";
const OTHER_SHAPE: &str = "its shape is not that of this schema";

/// Where the JSON breaks, for the log.
fn not_json(error: &serde_json::Error) -> String {
    format!(
        "not valid JSON at line {}, column {}",
        error.line(),
        error.column()
    )
}

/// `logged` holds nothing of the file. `why` may quote it: it goes only to
/// the user, whose record it is.
fn corrupt(
    path: &Path,
    bytes: &[u8],
    logged: &str,
    why: &dyn Display,
    backup: Backup<'_>,
) -> Loaded {
    log::warn!("[crew] the crew record is corrupt: {logged}");
    match backup(path, bytes, "corrupt") {
        Ok(_) => {
            log::warn!("[crew] the corrupt record was copied aside and an empty crew loaded");
            Loaded::partial(CrewState::default())
        }
        Err(error) => Loaded::read_only(
            CrewState::default(),
            format!(
                "crew.json is corrupt ({why}) and could not be backed up ({error}); it is kept untouched"
            ),
        ),
    }
}

/// Whether somebody may exist whom the record at `path` does not name, because
/// some of it was lost: at this start, which did not find it `whole` although
/// there was a crew, or at an earlier one that copied it aside. The user may put
/// that copy back, so what is kept for a member or group nobody names stays.
pub(super) fn may_miss_some(path: &Path, whole: bool, homes: &CrewHomes) -> bool {
    if !whole && homes.root().exists() {
        return true;
    }
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return true;
    };
    let name = name.to_string_lossy();
    let is_copy = |found: &str| {
        let tag = found
            .strip_prefix(&*name)
            .and_then(|rest| rest.strip_prefix('.'));
        tag.is_some_and(|tag| tag.starts_with("corrupt-") || tag.starts_with("invalid-"))
    };
    match std::fs::read_dir(folder) {
        Ok(entries) => entries
            .flatten()
            .any(|entry| is_copy(&entry.file_name().to_string_lossy())),
        Err(error) => error.kind() != io::ErrorKind::NotFound,
    }
}

/// Copy `bytes` to a new `<file>.<tag>-<epoch ms>[-n]` beside `path`,
/// never replacing a file, synced before it counts.
pub(super) fn copy_aside(path: &Path, bytes: &[u8], tag: &str) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("crew.json");
    let stamp = super::store::now_ms();
    for attempt in 0..1000u32 {
        let suffix = if attempt == 0 {
            String::new()
        } else {
            format!("-{attempt}")
        };
        let copy = path.with_file_name(format!("{name}.{tag}-{stamp}{suffix}"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = match options.open(&copy) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        file.write_all(bytes)?;
        file.sync_all()?;
        #[cfg(unix)]
        if let Some(parent) = copy.parent() {
            std::fs::File::open(parent)?.sync_all()?;
        }
        return Ok(copy);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free name for the copy",
    ))
}

/// Take out the chat rows this build cannot read, so that one of them costs
/// its own chat and not the crew. Answers one line per row.
fn drop_unreadable_chats(value: &mut Value) -> Vec<String> {
    let mut dropped = Vec::new();
    take_unreadable::<PlaceChat>(value, "placeChats", &mut dropped);
    take_unreadable::<RetainedChat>(value, "retainedChats", &mut dropped);
    dropped
}

fn take_unreadable<Row: DeserializeOwned>(
    value: &mut Value,
    list: &str,
    dropped: &mut Vec<String>,
) {
    let Some(rows) = value.get_mut(list).and_then(Value::as_array_mut) else {
        return;
    };
    let mut at = 0;
    rows.retain(|row| {
        at += 1;
        let is_read = serde_json::from_value::<Row>(row.clone()).is_ok();
        if !is_read {
            dropped.push(format!("{list} entry {at}: {OTHER_SHAPE}"));
        }
        is_read
    });
}

/// Check every member and group with the upsert rules, and every pending
/// move and chat for its member id. An entry is never dropped for a
/// let-go folder name this build would not make: it keeps its id from being
/// hired again. Answers the kept record and one line per dropped entry.
pub(super) fn sanitize(state: CrewState) -> (CrewState, Vec<String>) {
    let mut dropped = Vec::new();
    let mut seen = BTreeSet::new();
    let mut members = Vec::new();
    for mut member in state.members {
        if members.len() >= MAX_MEMBERS {
            dropped.push(format!(
                "member {:?}: over {MAX_MEMBERS} members",
                member.id
            ));
            continue;
        }
        match validate_member_fields(&mut member) {
            Err(error) => dropped.push(format!("member {:?}: {error}", member.id)),
            Ok(_) if !seen.insert(member.id.clone()) => {
                dropped.push(format!("member {:?}: a duplicate id", member.id));
            }
            Ok(_) => members.push(member),
        }
    }
    // Dropping a member can leave another's canAsk dangling: repeat until
    // every kept member passes against the kept set.
    loop {
        let before = members.len();
        let kept = CrewState {
            members: members.clone(),
            ..CrewState::default()
        };
        members.retain_mut(|member| match validate_member(member, &kept) {
            Ok(_) => true,
            Err(error) => {
                dropped.push(format!("member {:?}: {error}", member.id));
                false
            }
        });
        if members.len() == before {
            break;
        }
    }
    let mut rules = state.rules;
    rules.retain(|rule| rule.enabled || !rule.unanswered);
    let mut next = CrewState {
        version: state.version.max(CREW_SCHEMA_VERSION),
        rules,
        members,
        groups: Vec::new(),
        paused_until: state.paused_until,
        pending_moves: Vec::new(),
        retained_chats: Vec::new(),
        place_chats: Vec::new(),
        private_work: state.private_work,
        projects: super::projects::each_once(state.projects),
    };
    let mut group_ids = BTreeSet::new();
    for mut group in state.groups {
        if next.groups.len() >= MAX_GROUPS {
            dropped.push(format!("group {:?}: over {MAX_GROUPS} groups", group.id));
            continue;
        }
        match validate_group(&mut group, &next) {
            Err(error) => dropped.push(format!("group {:?}: {error}", group.id)),
            Ok(()) if !group_ids.insert(group.id.clone()) => {
                dropped.push(format!("group {:?}: a duplicate id", group.id));
            }
            Ok(()) => next.groups.push(group),
        }
    }
    for (index, pending) in state.pending_moves.into_iter().enumerate() {
        if index >= MAX_PENDING_MOVES {
            dropped.push(format!("pending move: over {MAX_PENDING_MOVES} entries"));
            continue;
        }
        match check_move(&pending, &next) {
            Ok(()) => next.pending_moves.push(pending),
            Err(why) => dropped.push(format!("pending move {pending:?}: {why}")),
        }
    }
    let mut taken: HashSet<String> = next
        .members
        .iter()
        .filter_map(|member| member.chat_id.clone())
        .collect();
    let mut retained = state.retained_chats;
    if cut_retained(&mut retained) > 0 {
        dropped.push(format!("retained chats: over {MAX_RETAINED_CHATS} entries"));
    }
    for kept in retained {
        match check_chat(&kept.member_id, &kept.chat_id, &mut taken) {
            Ok(()) => next.retained_chats.push(kept),
            Err(why) => dropped.push(format!("retained chat of {:?}: {why}", kept.member_id)),
        }
    }
    for chat in state.place_chats {
        let checked = check_place(&chat)
            .and_then(|()| check_chat(&chat.member_id, &chat.chat_id, &mut taken));
        match checked {
            Ok(()) => next.place_chats.push(chat),
            Err(why) => dropped.push(format!("place chat of {:?}: {why}", chat.member_id)),
        }
    }
    end_what_is_over(&mut next);
    (next, dropped)
}

/// A chat has one row, whoever it is of.
fn check_chat(member: &str, chat: &str, taken: &mut HashSet<String>) -> Result<(), String> {
    MemberId::parse(member).map_err(|error| error.to_string())?;
    if chat.is_empty() || chat.len() > MAX_CHAT_ID_BYTES {
        return Err("chatId is empty or too long".into());
    }
    if !taken.insert(chat.to_string()) {
        return Err("another entry has the chat".into());
    }
    Ok(())
}

/// The longest chat id a row may hold.
const MAX_CHAT_ID_BYTES: usize = 200;

fn check_place(chat: &PlaceChat) -> Result<(), String> {
    if chat.place.is_personal() && chat.is_open() {
        return Err("its personal chat is on the member".into());
    }
    Ok(())
}

/// A group says who is in it, and a member has one open chat per place. A file
/// that says otherwise was changed by hand or by an older host: the chat ends
/// here, and the newest of two goes on.
fn end_what_is_over(state: &mut CrewState) {
    let now = super::store::now_ms();
    let groups = &state.groups;
    let is_in = |chat: &PlaceChat| {
        let Some(id) = chat.place.group() else {
            return true;
        };
        let group = groups.iter().find(|group| group.id == id);
        group.is_some_and(|group| group.members.contains(&chat.member_id))
    };
    let mut newest = HashSet::new();
    let mut rows: Vec<&mut PlaceChat> = state.place_chats.iter_mut().collect();
    rows.sort_by_key(|chat| std::cmp::Reverse(chat.opened_at));
    for chat in rows.into_iter().filter(|chat| chat.is_open()) {
        let is_newest = newest.insert((chat.member_id.clone(), chat.hire, chat.place.clone()));
        if !is_newest || !is_in(chat) {
            chat.end(now);
        }
    }
}

fn check_move(pending: &PendingMove, state: &CrewState) -> Result<(), String> {
    MemberId::parse(&pending.id).map_err(|error| error.to_string())?;
    if pending.from != pending.id {
        return Err("from is not the member id".into());
    }
    if state.member(&pending.id).is_some() {
        return Err("the member is still on the crew".into());
    }
    Ok(())
}

/// Finish each pending let-go move: park a folder still at home, clear an
/// entry whose folder is already parked. An entry whose move fails stays
/// for the next try. Answers whether the list changed.
pub(super) fn settle_moves(moves: &mut Vec<PendingMove>, homes: &CrewHomes) -> bool {
    let before = moves.len();
    moves.retain(|pending| {
        let Ok(id) = MemberId::parse(&pending.id) else {
            return false;
        };
        let Some(name) = pending
            .to
            .strip_prefix(LET_GO_DIR)
            .and_then(|rest| rest.strip_prefix('/'))
            .filter(|name| is_parked_name(&id, name))
        else {
            log::warn!(
                "[crew] the pending move of {id} names no {LET_GO_DIR} folder for it; kept, not moved"
            );
            return true;
        };
        let probes = (homes.home_dir(&id).try_exists(), homes.parked_dir(name).try_exists());
        let (Ok(at_home), Ok(parked)) = probes else {
            log::warn!("[crew] cannot inspect pending home of {id}; retaining recovery entry");
            return true;
        };
        match (at_home, parked) {
            (true, false) => match homes.park(&id, name) {
                Ok(()) => {
                    log::info!("[crew] finished letting go of {id}: home moved to {name}");
                    false
                }
                Err(error) => {
                    log::warn!("[crew] could not move the home of {id} yet: {error}");
                    true
                }
            },
            (false, true) | (false, false) => match homes.sync_parked() {
                Ok(()) => false,
                Err(error) => {
                    log::warn!("[crew] cannot sync parked home of {id}: {error}");
                    true
                }
            },
            (true, true) => park_beside(&id, name, homes),
        }
    });
    moves.len() != before
}

/// A home came back for `id` after the move to `name` landed, for example
/// because a running agent still wrote there. Park it under a free name of the
/// same let-go: `name` stays the folder the member's chat reopens in. Answers
/// whether the move stays pending.
fn park_beside(id: &MemberId, name: &str, homes: &CrewHomes) -> bool {
    let at = let_go_stamp(id, name).unwrap_or_else(super::store::now_ms);
    let moved = homes.plan_let_go(id, at).and_then(|free| match free {
        Some(free) => homes.park(id, &free),
        None => homes.sync_parked(),
    });
    match moved {
        Ok(()) => {
            log::info!("[crew] finished letting go of {id}: a second home was parked too");
            false
        }
        Err(error) => {
            log::warn!("[crew] could not move the second home of {id} yet: {error}");
            true
        }
    }
}

#[cfg(test)]
#[path = "load_tests.rs"]
mod load_tests;
