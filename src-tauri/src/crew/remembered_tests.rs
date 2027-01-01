#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::row::WAY_BACK_MS;
use super::*;
use crate::crew::memory::MemoryChange;
use crate::crew::test_member;
use troupe_protocol::ws::CrewRememberedKind;

#[path = "remembered/change_tests.rs"]
mod change_tests;
#[path = "remembered/learned_tests.rs"]
mod learned_tests;

const FRIDAY: &str = "- Invoices go out on Fridays <!-- crew-note:inv added:1 -->\n";
const MONDAY: &str = "- Invoices go out on Mondays <!-- crew-note:inv added:2 -->\n";
const TAXES: &str = "- Taxes are due in March <!-- crew-note:tax added:3 -->\n";

struct Ana {
    dir: tempfile::TempDir,
    store: Arc<CrewStore>,
    id: MemberId,
}

/// A member with a chat of its own and one for the group `shop`.
fn ana() -> Ana {
    let dir = tempfile::tempdir().unwrap();
    let ana = Ana {
        store: Arc::new(CrewStore::open(dir.path())),
        dir,
        id: MemberId::parse("ana").unwrap(),
    };
    ana.store.upsert_member(test_member("ana"), None).unwrap();
    let group = json!({ "id": "shop", "name": "Shop", "members": ["ana"] });
    let group: crate::crew::CrewGroup = serde_json::from_value(group).unwrap();
    ana.store.upsert_group(group).unwrap();
    let hire = ana.hire().1;
    ana.store
        .set_member_chat(&ana.id, hire, Some("own"))
        .unwrap();
    ana.store.chat_in_group("ana", "shop", "in-shop");
    ana
}

impl Ana {
    fn hire(&self) -> Hire {
        self.store.hire_of(&self.id).unwrap()
    }

    fn file(&self) -> PathBuf {
        self.store.homes().home_dir(&self.id).join("MEMORY.md")
    }

    fn writes(&self, text: &str) {
        std::fs::write(self.file(), text).unwrap();
    }

    fn reads(&self) -> String {
        std::fs::read_to_string(self.file()).unwrap()
    }

    /// The agent goes on in `chat` after the turn "1".
    fn goes_on_alone(&self, chat: &str) -> Option<u64> {
        let from = CrewNoteFrom {
            turn_id: Some("1".into()),
            ..self.store.origin_in(chat).unwrap()
        };
        self.store.begin_work(&self.hire(), chat, from, true)
    }

    async fn begins(&self, chat: &str, turn: &str) -> Remembering {
        let admitted = AdmittedTurn {
            chat: chat.to_string(),
            member: self.id.clone(),
            hire: self.hire().1,
        };
        let begun = self.store.remembers(admitted, Some(turn.to_string()), None);
        begun.await.unwrap()
    }

    fn changes(&self) -> Vec<CrewRemembered> {
        serde_json::from_value(self.store.remembered.value()["changes"].clone()).unwrap()
    }

    fn only_change(&self) -> CrewRemembered {
        let mut changes = self.changes();
        assert_eq!(changes.len(), 1);
        changes.remove(0)
    }

    /// The turns of the changes, `None` for one that belongs to none.
    fn turns(&self) -> Vec<Option<String>> {
        let changes = self.changes().into_iter();
        changes.map(|change| change.from.turn_id).collect()
    }

    fn again(self) -> Self {
        let store = Arc::new(CrewStore::open(self.dir.path()));
        Self { store, ..self }
    }
}

#[tokio::test]
async fn a_note_belongs_to_the_turn_that_wrote_it() {
    let ana = ana();
    ana.writes("- Old\n");
    let turn = ana.begins("in-shop", "crew-1").await;
    ana.writes(&format!("- Old\n{FRIDAY}"));
    turn.end().await;

    let change = ana.only_change();
    assert_eq!(change.kind, CrewRememberedKind::Added);
    assert_eq!(change.text.as_deref(), Some("Invoices go out on Fridays"));
    assert_eq!(change.from.by, CrewNoteBy::Member);
    assert_eq!(change.from.chat_id.as_deref(), Some("in-shop"));
    assert_eq!(change.from.turn_id.as_deref(), Some("crew-1"));
    let place = crate::crew::place::Place::Group { id: "shop".into() };
    assert_eq!(change.from.place, Some(place));
    assert!(change.can_undo && !change.undone && !change.secret);

    let notes = ana.store.member_memory("ana").unwrap().notes;
    assert_eq!(notes[0].from, None, "it was there before");
    assert_eq!(notes[1].from, Some(change.from));
    // What is written while nobody works is no chat's.
    ana.writes(&format!("- Old\n{FRIDAY}- By hand\n"));
    let turn = ana.begins("own", "2").await;
    turn.end().await;
    assert_eq!(ana.changes().len(), 1);
}

#[tokio::test]
async fn two_turns_at_once_leave_only_the_date() {
    let ana = ana();
    let shop = ana.begins("in-shop", "crew-1").await;
    ana.writes("- Alone\n");
    let own = ana.begins("own", "2").await;
    ana.writes("- Alone\n- Together\n");
    shop.end().await;
    ana.writes("- Alone\n- Together\n- Alone again\n");
    own.end().await;

    let turn = |id: &str| Some(id.to_string());
    assert_eq!(ana.turns(), [turn("crew-1"), None, turn("2")]);
    let changes = ana.changes();
    assert_eq!(changes[1].from.by, CrewNoteBy::Unclear);
    assert_eq!(changes[1].from.chat_id, None);
    assert_eq!(changes[1].from.place, None);
    assert!(changes[1].from.at > 0);
}

#[tokio::test]
async fn after_a_turn_nobody_saw_end_the_others_get_no_guess() {
    let ana = ana();
    let own = ana.begins("own", "2").await;
    let lost = ana.begins("in-shop", "crew-1").await;
    ana.writes("- Whose\n");
    drop(lost);
    own.end().await;
    assert_eq!(ana.turns(), vec![None::<String>]);

    // Nothing of it stays behind.
    let own = ana.begins("own", "3").await;
    ana.writes("- Whose\n- Own\n");
    own.end().await;
    assert_eq!(ana.turns(), [None::<String>, Some("3".to_string())]);
    assert!(ana.store.remembered.held.lock().watched.is_empty());
}

#[tokio::test]
async fn a_note_the_member_removed_can_be_put_back_where_it_was() {
    let ana = ana();
    let whole = format!("- First\n{FRIDAY}- Last\n");
    ana.writes(&whole);
    let turn = ana.begins("own", "1").await;
    ana.writes("- First\n- Last\n");
    turn.end().await;

    let change = ana.only_change();
    assert_eq!(change.kind, CrewRememberedKind::Removed);
    assert_eq!(change.text.as_deref(), Some("Invoices go out on Fridays"));
    let back = ana.store.set_remembered(&change.id, true).unwrap();
    assert!(back.undone && back.rev > change.rev);
    assert_eq!(ana.reads(), whole);
    // It is no news of the next turn, and can be taken out again.
    let turn = ana.begins("own", "2").await;
    turn.end().await;
    assert!(!ana.store.set_remembered(&change.id, false).unwrap().undone);
    assert_eq!(ana.reads(), "- First\n- Last\n");
    assert_eq!(ana.changes().len(), 1);
}

#[tokio::test]
async fn undo_takes_away_exactly_this_note_or_nothing() {
    let ana = ana();
    let turn = ana.begins("own", "1").await;
    ana.writes(&format!("- First\n{FRIDAY}- Last\n"));
    turn.end().await;
    let friday = ana.changes()[1].id.clone();

    // Pressed while the member works: still the person's doing.
    let turn = ana.begins("own", "2").await;
    ana.store.set_remembered(&friday, true).unwrap();
    turn.end().await;
    assert_eq!(ana.reads(), "- First\n- Last\n");
    assert_eq!(ana.changes().len(), 3);
    // Pressed twice, or on two devices.
    assert!(ana.store.set_remembered(&friday, true).unwrap().undone);

    ana.store.set_remembered(&friday, false).unwrap();
    ana.writes(&format!("- First\n{MONDAY}- Last\n"));
    let refused = ana.store.set_remembered(&friday, true).unwrap_err();
    assert_eq!(refused.code(), "CREW_NOTE_CHANGED");
    assert!(ana.reads().contains("Mondays"));
    ana.writes("- First\n");
    assert!(ana.store.set_remembered(&friday, true).is_err());
    assert_eq!(ana.reads(), "- First\n");
    assert!(!ana.changes()[1].undone);
    assert!(ana.store.set_remembered("unknown", true).is_err());
}

#[tokio::test]
async fn what_a_person_does_during_a_turn_is_the_persons() {
    let ana = ana();
    ana.writes("- Old\n");
    let turn = ana.begins("in-shop", "crew-1").await;
    let added = ana.store.change_memory("ana", MemoryChange::Add("Mine"));
    let added = added.unwrap();
    assert_eq!(added.notes[1].from.as_ref().unwrap().by, CrewNoteBy::User);
    let text = ana.reads();
    ana.writes(&format!("{text}{FRIDAY}"));
    let old = added.notes[0].id.clone();
    let removed = ana.store.change_memory("ana", MemoryChange::Remove(&old));
    let removed = removed.unwrap().change_id.unwrap();
    turn.end().await;

    let by: Vec<_> = ana.changes().iter().map(|change| change.from.by).collect();
    assert_eq!(by, [CrewNoteBy::User, CrewNoteBy::User, CrewNoteBy::Member]);
    ana.store.set_remembered(&removed, true).unwrap();
    assert!(ana.reads().starts_with("- Old\n"), "back at its place");
}

#[tokio::test]
async fn a_file_over_the_limit_is_told_and_not_edited() {
    let ana = ana();
    let long = format!("- {}\n", "x".repeat(crate::crew::memory::MAX_MEMORY_BYTES));
    ana.writes(&long);
    let turn = ana.begins("own", "1").await;
    ana.writes(&format!("{long}{FRIDAY}"));
    turn.end().await;
    let change = ana.only_change();
    assert_eq!(
        change.kind,
        CrewRememberedKind::Added,
        "nothing was forgotten"
    );
    let refused = ana.store.set_remembered(&change.id, true).unwrap_err();
    assert_eq!(refused.code(), "VALIDATION_ERROR");
    assert_eq!(ana.reads(), format!("{long}{FRIDAY}"));
}

#[tokio::test]
async fn a_secret_is_never_sent_or_saved_and_can_still_be_removed() {
    let ana = ana();
    let password = "correct-horse-9";
    let line = format!("- Shop password: {password} <!-- crew-note:key added:1 -->\n");
    let turn = ana.begins("own", "1").await;
    ana.writes(&line);
    turn.end().await;

    let sent = ana.store.remembered.value().to_string();
    let saved = || std::fs::read_to_string(ana.dir.path().join(FILE_NAME)).unwrap();
    assert!(!sent.contains(password) && !saved().contains(password));
    let change = ana.changes().remove(0);
    assert!(change.secret && change.text.is_none() && change.can_undo);
    assert!(ana.store.set_remembered(&change.id, true).unwrap().can_undo);
    ana.store.set_remembered(&change.id, false).unwrap();
    assert_eq!(ana.reads(), line);
    assert!(!saved().contains(password));

    // A host that restarted knows which line it was, not what it said.
    let ana = ana.again();
    let undone = ana.store.set_remembered(&change.id, true).unwrap();
    assert_eq!(ana.reads(), "");
    assert!(!undone.can_undo);
    assert!(ana.store.set_remembered(&change.id, false).is_err());
}

#[tokio::test]
async fn the_changes_survive_a_restart_and_go_with_the_member() {
    let ana = ana();
    let turn = ana.begins("own", "1").await;
    ana.writes(FRIDAY);
    turn.end().await;
    let before = ana.changes();
    let ana = ana.again();
    assert_eq!(ana.changes(), before);
    ana.store.set_remembered(&before[0].id, true).unwrap();
    assert_eq!(ana.reads(), "");

    ana.store.let_go("ana").unwrap();
    assert!(ana.changes().is_empty());
    let saved = std::fs::read_to_string(ana.dir.path().join(FILE_NAME)).unwrap();
    assert!(!saved.contains("Invoices"));
}

#[tokio::test]
async fn work_without_a_turn_goes_with_the_turn_before_it() {
    let ana = ana();
    assert!(ana.goes_on_alone("own").is_some());
    ana.writes(FRIDAY);
    // The next turn of the chat takes its place.
    let turn = ana.begins("own", "2").await;
    assert_eq!(ana.goes_on_alone("own"), None);
    ana.store.end_alone("own");
    ana.writes(&format!("{FRIDAY}- Second\n"));
    turn.end().await;
    let turn = |id: &str| Some(id.to_string());
    assert_eq!(ana.turns(), [turn("1"), turn("2")]);
}

#[tokio::test]
async fn watchers_get_each_change_once_and_after_an_undo_again() {
    let ana = ana();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    ana.store.remembered.on_change(move |delta| {
        let changes = delta["changes"].as_array().unwrap().iter();
        log.lock().push(
            changes
                .map(|change| change["undone"] == true)
                .collect::<Vec<_>>(),
        );
    });
    let turn = ana.begins("own", "1").await;
    ana.writes(&format!("{FRIDAY}- Second\n"));
    turn.end().await;
    let id = ana.changes()[0].id.clone();
    ana.store.set_remembered(&id, true).unwrap();
    assert_eq!(*seen.lock(), [vec![false, false], vec![true]]);
}

#[tokio::test]
async fn work_without_a_turn_ends_also_where_the_member_works_no_more() {
    let ana = ana();
    assert!(ana.goes_on_alone("own").is_some());
    ana.writes(FRIDAY);
    // The member has another chat of its own since.
    let hire = ana.hire().1;
    ana.store
        .set_member_chat(&ana.id, hire, Some("newer"))
        .unwrap();
    ana.store.end_alone("own");
    assert_eq!(ana.turns(), [Some("1".to_string())]);
    assert!(ana.store.remembered.held.lock().watched.is_empty());
}

#[tokio::test]
async fn nobody_waits_for_the_end_of_who_left() {
    let ana = ana();
    assert!(ana.goes_on_alone("in-shop").is_some());
    let turn = ana.begins("own", "2").await;
    let (hire, from) = (ana.hire(), ana.store.origin_in("own").unwrap());
    ana.store.let_go("ana").unwrap();
    assert!(ana.store.remembered.held.lock().watched.is_empty());
    // What ends or begins late finds nobody, and reads no home that is gone.
    turn.end().await;
    ana.store.end_alone("in-shop");
    assert_eq!(ana.store.begin_work(&hire, "own", from, true), None);
    assert!(ana.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn work_that_nobody_hears_of_does_not_count_for_ever() {
    let ana = ana();
    // Its end was told first, so it is never told again.
    assert!(ana.goes_on_alone("own").is_some());
    tokio::time::advance(SILENT_FOR).await;
    ana.store.remembered.heard("own");
    tokio::time::advance(SILENT_FOR).await;
    let shop = ana.begins("in-shop", "crew-1").await;
    ana.writes("- Whose\n");
    shop.end().await;
    // It was heard of until then, so it may be its note.
    assert_eq!(ana.turns(), vec![None::<String>]);

    tokio::time::advance(Duration::from_secs(1)).await;
    let shop = ana.begins("in-shop", "crew-2").await;
    ana.writes("- Whose\n- Of the shop\n");
    shop.end().await;
    let turns = [None, Some("crew-2".to_string())];
    assert_eq!(ana.turns(), turns);
}

#[tokio::test]
async fn the_words_of_a_note_a_person_took_out_are_gone_after_a_day() {
    let ana = ana();
    ana.writes("- Goes by bike\n");
    let turn = ana.begins("own", "1").await;
    ana.writes(&format!("- Goes by bike\n{FRIDAY}{TAXES}"));
    turn.end().await;
    let friday = ana.changes()[0].id.clone();
    let bike = ana.store.member_memory("ana").unwrap().notes[0].id.clone();
    let removed = ana.store.change_memory("ana", MemoryChange::Remove(&bike));
    let removed = removed.unwrap().change_id.unwrap();
    ana.store.set_remembered(&friday, true).unwrap();

    // Until then both come back, and what is back stays.
    ana.store.drop_past(now_ms() + WAY_BACK_MS - 60_000);
    ana.store.set_remembered(&removed, true).unwrap();
    ana.store.set_remembered(&friday, false).unwrap();
    ana.store.drop_past(now_ms() + WAY_BACK_MS);
    assert_eq!(ana.changes().len(), 3);
    ana.store.set_remembered(&removed, false).unwrap();
    ana.store.set_remembered(&friday, true).unwrap();

    ana.store.drop_past(now_ms() + WAY_BACK_MS);
    // What the member wrote and nobody took out stays.
    let left = ana.only_change();
    assert_eq!(left.text.as_deref(), Some("Taxes are due in March"));
    let saved = std::fs::read_to_string(ana.dir.path().join(FILE_NAME)).unwrap();
    assert!(!saved.contains("bike") && !saved.contains("Fridays"));
    assert!(ana.store.set_remembered(&removed, true).is_err());
}

#[tokio::test]
async fn what_was_told_of_such_a_note_goes_with_it() {
    let ana = ana();
    let turn = ana.begins("own", "1").await;
    ana.writes(FRIDAY);
    turn.end().await;
    let turn = ana.begins("own", "2").await;
    ana.writes(&format!("{MONDAY}- Goes by bike\n"));
    turn.end().await;
    let note = ana.store.member_memory("ana").unwrap().notes[0].id.clone();
    let removed = ana.store.change_memory("ana", MemoryChange::Remove(&note));
    removed.unwrap();
    assert_eq!(ana.changes().len(), 4, "added, changed, added, removed");

    // The same words told again after that are a new note.
    tokio::time::sleep(Duration::from_millis(5)).await;
    let turn = ana.begins("own", "3").await;
    ana.writes(&format!("- Goes by bike\n{MONDAY}"));
    turn.end().await;
    ana.store.drop_past(now_ms() + WAY_BACK_MS);
    let left = ana.changes().into_iter();
    let left: Vec<_> = left
        .map(|change| (change.text, change.from.turn_id))
        .collect();
    let told = |text: &str, turn: &str| (Some(text.to_string()), Some(turn.to_string()));
    assert_eq!(
        left,
        [
            told("Goes by bike", "2"),
            told("Invoices go out on Mondays", "3")
        ]
    );
}

#[tokio::test]
async fn what_a_member_does_now_belongs_to_the_turn_of_that_chat() {
    let ana = ana();
    let turn_of = |chat: &str| ana.store.works_from(chat).unwrap().turn_id;
    let own = ana.begins("own", "2").await;
    assert_eq!(turn_of("own").as_deref(), Some("2"));
    assert_eq!(turn_of("in-shop"), None);
    let shop = ana.begins("in-shop", "crew-1").await;
    let from = ana.store.works_from("in-shop").unwrap();
    assert_eq!(from.turn_id.as_deref(), Some("crew-1"));
    assert_eq!(from.chat_id.as_deref(), Some("in-shop"));
    let place = crate::crew::place::Place::Group { id: "shop".into() };
    assert_eq!((from.by, from.place), (CrewNoteBy::Member, Some(place)));
    assert!(from.at > 0);
    own.end().await;
    shop.end().await;
    assert_eq!(turn_of("own"), None);
    assert!(ana.store.works_from("nobody").is_none());
}
