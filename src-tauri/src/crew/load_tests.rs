#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Boot reading of `crew.json`: backups before replacement, read-only when
//! a backup fails, and whole-record validation of what was loaded.

use std::io;

use serde_json::json;

use super::*;
use crate::crew::store::{CrewStore, FILE_NAME, HOMES_DIR};

fn failing_backup(_: &Path, _: &[u8], _: &str) -> io::Result<PathBuf> {
    Err(io::Error::other("disk full"))
}

fn member(id: &str) -> Value {
    json!({ "id": id, "name": "Someone", "brain": { "agentId": "claude-acp" } })
}

fn copies(dir: &Path, tag: &str) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&format!("crew.json.{tag}-"))
        })
        .collect()
}

/// Review item 3: a corrupt file whose backup fails is never replaced.
#[test]
fn a_corrupt_record_whose_backup_fails_is_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    std::fs::write(&path, "{ not json").unwrap();
    let loaded = load_with(&path, &failing_backup);
    assert!(loaded.read_only.unwrap().contains("could not be backed up"));
    assert_eq!(loaded.state, CrewState::default());

    // Shape errors of this schema count as corrupt too.
    std::fs::write(&path, r#"{"version":1,"members":"nope"}"#).unwrap();
    assert!(load_with(&path, &failing_backup).read_only.is_some());
    std::fs::write(&path, r#"{"members":[]}"#).unwrap();
    assert!(load_with(&path, &failing_backup).read_only.is_some());
}

#[test]
fn the_logged_reason_of_a_broken_record_is_only_the_place() {
    let error = serde_json::from_str::<Value>("{\n \"name\": secret }").unwrap_err();
    let reason = not_json(&error);
    assert!(
        reason.starts_with("not valid JSON at line 2, column "),
        "{reason}"
    );
    assert!(!reason.contains("secret"), "{reason}");
}

/// Review item 5: entries that break the upsert rules are dropped, the file
/// as found is copied aside, and no path is built from a bad id.
#[test]
fn invalid_loaded_entries_are_dropped_and_the_file_is_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let mut self_asker = member("cat");
    self_asker["canAsk"] = json!(["cat"]);
    let mut dangling = member("dan");
    dangling["canAsk"] = json!(["ghost"]);
    let mut asks_dropped = member("eve");
    asks_dropped["canAsk"] = json!(["dan"]);
    let mut good_asker = member("ben");
    good_asker["canAsk"] = json!(["ana"]);
    let raw = json!({
        "version": 1,
        "members": [
            member("ana"), member("../notes"), member("/etc"), member("ana"),
            self_asker, dangling, asks_dropped, good_asker,
        ],
        "groups": [
            { "id": "desk", "name": "Desk", "members": ["ana", "ben"], "lead": "ana" },
            { "id": "bad-lead", "name": "Bad", "members": ["ana"], "lead": "ben" },
            { "id": "ghosts", "name": "Ghosts", "members": ["ghost"] },
            { "id": "desk", "name": "Desk again" },
        ],
        "pendingMoves": [
            { "id": "../x", "from": "../x", "to": ".let-go/x-1" },
            { "id": "zed", "from": "zed", "to": "../../outside" },
        ],
    });
    let bytes = serde_json::to_vec(&raw).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let notes = dir.path().join("notes");
    std::fs::create_dir(&notes).unwrap();
    std::fs::write(notes.join("ROLE.md"), "not a crew role").unwrap();

    let store = CrewStore::open(dir.path());
    let state = store.state();
    let ids: Vec<_> = state.members.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["ana", "ben"]);
    let groups: Vec<_> = state.groups.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(groups, ["desk"]);
    let moves: Vec<_> = state.pending_moves.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        moves,
        ["zed"],
        "a bad target keeps the move, not the bad id"
    );
    let view = store.view();
    assert!(!view.read_only);
    assert!(view.roles.values().all(|role| role != "not a crew role"));

    let kept = copies(dir.path(), "invalid");
    assert_eq!(kept.len(), 1);
    assert_eq!(std::fs::read(&kept[0]).unwrap(), bytes);

    let error = store.let_go("../notes").unwrap_err();
    assert_eq!(error.code(), "not_found");
    assert!(
        notes.join("ROLE.md").exists(),
        "the folder outside is untouched"
    );
    assert!(!dir.path().join(HOMES_DIR).join(".let-go").exists());
}

/// Review item 5: when the invalid entries cannot be copied aside, the file
/// is not rewritten.
#[test]
fn invalid_entries_whose_copy_fails_make_the_store_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let raw = json!({ "version": 1, "members": [member("ana"), member("Bad Id")] });
    std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let loaded = load_with(&path, &failing_backup);
    assert!(loaded.read_only.is_some());
    assert_eq!(loaded.state.members.len(), 1);
}

/// A clean record loads writable with no copies made.
#[test]
fn a_valid_record_makes_no_copies() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let raw = json!({ "version": 1, "members": [member("ana")], "groups": [] });
    std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let loaded = load(&path);
    assert!(loaded.read_only.is_none());
    assert_eq!(loaded.state.members.len(), 1);
    assert!(copies(dir.path(), "invalid").is_empty());
    assert!(copies(dir.path(), "corrupt").is_empty());
}

/// A pending move whose folder is already parked is just cleared.
#[test]
fn a_finished_move_is_cleared_at_boot() {
    let dir = tempfile::tempdir().unwrap();
    let homes = CrewHomes::new(dir.path().join(HOMES_DIR));
    std::fs::create_dir_all(homes.parked_dir("ana-1700000000000")).unwrap();
    let mut moves = vec![PendingMove {
        id: "ana".into(),
        from: "ana".into(),
        to: ".let-go/ana-1700000000000".into(),
    }];
    assert!(settle_moves(&mut moves, &homes));
    assert!(moves.is_empty());
    assert!(homes.parked_dir("ana-1700000000000").exists());
}

#[test]
fn parked_names_match_only_what_let_go_makes() {
    let ana = MemberId::parse("ana").unwrap();
    for good in [
        "ana-1700000000000",
        "ana-1700000000000-2",
        "ana-17",
        "ana-017-0",
    ] {
        assert!(is_parked_name(&ana, good), "{good}");
    }
    for bad in [
        "ana",
        "ana-",
        "ana-x",
        "anabel-1",
        "ana-1-2-3",
        "../ana-1",
        "ana-1/x",
    ] {
        assert!(!is_parked_name(&ana, bad), "{bad}");
    }
}

#[test]
fn oversized_loaded_journal_is_backed_up_and_keeps_first_hundred() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let moves: Vec<_> = (0..=MAX_PENDING_MOVES)
        .map(|n| {
            json!({
                "id": format!("m{n}"), "from": format!("m{n}"), "to": format!(".let-go/m{n}-1700000000000")
            })
        })
        .collect();
    let bytes = serde_json::to_vec(&json!({"version":1,"pendingMoves":moves})).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let loaded = load(&path);
    assert!(loaded.read_only.is_none());
    assert_eq!(loaded.state.pending_moves.len(), MAX_PENDING_MOVES);
    assert_eq!(loaded.state.pending_moves[99].id, "m99");
    assert_eq!(
        std::fs::read(&copies(dir.path(), "invalid")[0]).unwrap(),
        bytes
    );
}

#[test]
fn destination_length_bound_includes_the_numeric_suffix_on_load_and_create() {
    use crate::crew::model::MAX_PARKED_NAME_BYTES;
    let dir = tempfile::tempdir().unwrap();
    let id = MemberId::parse(&"a".repeat(48)).unwrap();
    let homes = CrewHomes::new(dir.path().join(HOMES_DIR));
    homes.ensure(&id, None).unwrap();
    let occupied = format!("{id}-{}", u64::MAX);
    std::fs::create_dir_all(homes.parked_dir(&occupied)).unwrap();
    let name = homes.plan_let_go(&id, u64::MAX).unwrap().unwrap();
    assert_eq!(name, format!("{occupied}-1"));
    assert!(name.len() <= MAX_PARKED_NAME_BYTES);
    let longest = format!("{id}-{}-{}", u64::MAX, u64::MAX);
    assert_eq!(longest.len(), MAX_PARKED_NAME_BYTES);
    assert!(is_parked_name(&id, &longest));
    assert!(!is_parked_name(&id, &format!("{longest}1")));
    let bytes = serde_json::to_vec(&json!({"version":1,"pendingMoves":[{
        "id":id.as_str(),"from":id.as_str(),"to":format!(".let-go/{longest}1")
    }]}))
    .unwrap();
    std::fs::write(dir.path().join(FILE_NAME), &bytes).unwrap();
    let loaded = load(&dir.path().join(FILE_NAME));
    assert_eq!(
        loaded.state.pending_moves.len(),
        1,
        "an over-long target keeps the move"
    );
    assert!(copies(dir.path(), "invalid").is_empty());
}

/// Every row that is wrong costs its own chat only, and the file is kept.
#[test]
fn a_bad_chat_row_loses_that_row_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let shop = json!({ "kind": "group", "id": "shop" });
    let row = |chat: &str, place: &Value, opened: u64| json!({ "chatId": chat, "memberId": "ana", "hire": 7, "place": place, "openedAt": opened });
    let mut before = row("before", &json!({ "kind": "personal" }), 0);
    before["endedAt"] = json!(5);
    let raw = json!({
        "version": 1,
        "members": [{
            "id": "ana", "name": "Ana", "brain": { "agentId": "claude-acp" },
            "createdAt": 7, "chatId": "own"
        }],
        "groups": [{ "id": "shop", "name": "Shop", "members": ["ana"] }],
        "placeChats": [
            row("newest", &shop, 3),
            row("older", &shop, 2),
            row("not-in-it", &json!({ "kind": "group", "id": "elsewhere" }), 1),
            row("a-later-kind", &json!({ "kind": "moon" }), 1),
            row("personal", &json!({ "kind": "personal" }), 1),
            before,
            row("own", &shop, 1),
            row("", &shop, 1),
            { "chatId": "no-member" },
            "not a row",
        ],
        "retainedChats": [{ "memberId": "ben", "chatId": "of-ben" }, { "memberId": "cy" }],
    });
    std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let loaded = load(&path);
    assert!(loaded.read_only.is_none());
    assert_eq!(loaded.state.members[0].chat_id.as_deref(), Some("own"));
    let kept = loaded.state.place_chats.iter();
    let kept: Vec<_> = kept
        .map(|chat| (chat.chat_id.as_str(), chat.is_open()))
        .collect();
    let wanted = [
        ("newest", true),
        ("older", false),
        ("not-in-it", false),
        ("before", false),
    ];
    assert_eq!(
        kept, wanted,
        "one open chat per place, and only in its group"
    );
    assert_eq!(loaded.state.retained_chats.len(), 1);
    assert_eq!(loaded.state.retained_chats[0].chat_id, "of-ben");
    assert_eq!(copies(dir.path(), "invalid").len(), 1);
}

#[test]
fn a_let_go_record_whose_folder_name_does_not_parse_survives_a_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let raw = json!({
        "version": 1,
        "retainedChats": [{ "memberId": "ana", "chatId": "chat-ana", "home": "ana-old" }],
        "pendingMoves": [{ "id": "bob", "from": "bob", "to": ".let-go/bob-old" }],
    });
    std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let loaded = load(&path);
    assert!(loaded.read_only.is_none());
    assert_eq!(loaded.state.retained_chats.len(), 1);
    assert_eq!(
        loaded.state.retained_chats[0].home.as_deref(),
        Some("ana-old")
    );
    assert_eq!(loaded.state.pending_moves.len(), 1);
    assert_eq!(loaded.state.pending_moves[0].to, ".let-go/bob-old");
    assert!(copies(dir.path(), "invalid").is_empty());

    let store = CrewStore::open(dir.path());
    assert_eq!(store.state().retained_chats.len(), 1);
    assert_eq!(
        store.state().pending_moves.len(),
        1,
        "never moved, never dropped"
    );
}
