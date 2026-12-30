//! A note learned in a group that keeps to itself is told only there.

use super::*;

const HEADING: &str = "# The board meets on Monday\n";

impl Ana {
    /// Whether Shop keeps to itself from now on.
    fn shop_keeps(&self, keeps_to_itself: bool) {
        let mut shop = self.store.state().group("shop").unwrap().clone();
        shop.keeps_to_itself = keeps_to_itself;
        self.store.upsert_group(shop).unwrap();
    }

    /// A new group Shop, for which she works in `chat`.
    fn makes_shop(&self, keeps_to_itself: bool, chat: &str) {
        assert!(self.store.state().group("shop").is_none());
        let shop = json!({
            "id": "shop", "name": "Shop", "members": ["ana"], "keepsToItself": keeps_to_itself,
        });
        let shop: crate::crew::CrewGroup = serde_json::from_value(shop).unwrap();
        self.store.upsert_group(shop).unwrap();
        self.store.chat_in_group("ana", "shop", chat);
    }

    /// Changes `crew.json`, for the next host.
    fn changes_record(&self, change: impl FnOnce(&mut Value)) {
        let path = self.dir.path().join(crate::crew::store::FILE_NAME);
        let record = std::fs::read(&path).unwrap();
        let mut record = serde_json::from_slice(&record).unwrap();
        change(&mut record);
        std::fs::write(&path, record.to_string()).unwrap();
    }

    /// The notes as a session that knows nothing is told them in `chat`.
    fn told(&self, chat: &str) -> String {
        let admitted = AdmittedTurn {
            chat: chat.to_string(),
            member: self.id.clone(),
            hire: self.hire().1,
        };
        self.store.role_block(&admitted).unwrap().whole()
    }

    /// The groups that keep each note to themselves, as About has it.
    fn only_in(&self) -> Vec<Vec<String>> {
        let notes = self.store.member_memory("ana").unwrap().notes;
        notes.into_iter().map(|note| note.only_in).collect()
    }

    /// One whole turn in `chat`, which leaves `text` as the notes.
    async fn turn(&self, chat: &str, turn: &str, text: &str) {
        let running = self.begins(chat, turn).await;
        self.writes(text);
        running.end().await;
    }
}

/// Ana, whose group Shop keeps to itself.
fn private_shop() -> Ana {
    let ana = ana();
    ana.shop_keeps(true);
    ana
}

fn in_shop() -> Vec<String> {
    vec!["shop".to_string()]
}

#[tokio::test]
async fn a_note_is_told_only_there_while_its_group_keeps_to_itself() {
    let ana = private_shop();
    ana.turn("own", "1", TAXES).await;
    ana.turn("in-shop", "crew-1", &format!("{TAXES}{HEADING}{FRIDAY}"))
        .await;
    let own = ana.told("own");
    assert!(own.contains("Taxes are due"), "{own}");
    assert!(
        !own.contains("Fridays") && !own.contains("board meets"),
        "{own}"
    );
    assert!(own.contains("Some lines of MEMORY.md are left out"));
    assert!(!own.contains("Shop"), "the group is not named: {own}");
    let shop = ana.told("in-shop");
    assert!(shop.contains("Fridays") && shop.contains("board meets"));
    assert!(!shop.contains("are left out"), "{shop}");
    assert_eq!(ana.only_in(), [vec![], in_shop(), in_shop()]);
    assert_eq!(ana.changes()[1].only_in, in_shop());

    // It is judged when it is told, and watchers hear of it.
    let before = ana.changes()[1].rev;
    ana.shop_keeps(false);
    assert!(ana.told("own").contains("Fridays"));
    let change = ana.changes().remove(1);
    assert!(change.only_in.is_empty() && change.rev > before);
    ana.shop_keeps(true);
    assert!(!ana.told("own").contains("Fridays"));
}

#[tokio::test]
async fn a_deleted_group_leaves_its_notes_as_open_as_it_was() {
    for keeps_to_itself in [true, false] {
        let ana = ana();
        ana.shop_keeps(keeps_to_itself);
        ana.turn("in-shop", "crew-1", FRIDAY).await;
        ana.store.delete_group("shop").unwrap();
        let ana = ana.again();
        assert_eq!(ana.told("own").contains("Fridays"), !keeps_to_itself);
        let from = ana.store.member_memory("ana").unwrap().notes[0]
            .from
            .clone();
        let place = from.unwrap().place.unwrap();
        let group = place.group().unwrap().to_string();
        assert_ne!(group, "shop", "a later group can have that id");
        let only_in = if keeps_to_itself { vec![group] } else { vec![] };
        assert_eq!(ana.only_in(), [only_in]);
    }
}

#[tokio::test]
async fn a_later_group_with_the_name_gets_no_note_of_the_deleted_one() {
    for (was_private, is_private) in [(true, false), (true, true), (false, true)] {
        let ana = ana();
        ana.shop_keeps(was_private);
        ana.turn("in-shop", "crew-1", FRIDAY).await;
        ana.store.delete_group("shop").unwrap();
        ana.makes_shop(is_private, "in-second");
        ana.turn("in-second", "crew-2", &format!("{FRIDAY}{TAXES}"))
            .await;
        let has = |ana: &Ana, chat: &str| {
            let told = ana.told(chat);
            (told.contains("Fridays"), told.contains("Taxes"))
        };
        assert_eq!(has(&ana, "own"), (!was_private, !is_private));
        assert_eq!(has(&ana, "in-second"), (!was_private, true));

        ana.store.delete_group("shop").unwrap();
        ana.makes_shop(false, "in-third");
        let ana = ana.again();
        for chat in ["own", "in-third"] {
            assert_eq!(has(&ana, chat), (!was_private, !is_private), "{chat}");
        }
    }
}

/// The record names the group no more, and nobody deleted it.
#[tokio::test]
async fn a_group_that_was_lost_leaves_nothing_for_a_later_one() {
    let ana = private_shop();
    ana.turn("in-shop", "crew-1", FRIDAY).await;
    ana.changes_record(|crew| crew["groups"][0]["hopCap"] = json!(99));
    let ana = ana.again();
    assert!(ana.store.state().groups.is_empty());
    ana.makes_shop(false, "in-second");
    for chat in ["own", "in-second"] {
        assert!(!ana.told(chat).contains("Fridays"), "{chat}");
    }
    assert_eq!(ana.store.gone_chats(), ["in-shop"], "nobody goes on in it");
}

#[tokio::test]
async fn who_still_works_for_a_deleted_group_learns_nothing_for_a_later_one() {
    let ana = private_shop();
    let running = ana.begins("in-shop", "crew-1").await;
    ana.store.delete_group("shop").unwrap();
    ana.makes_shop(false, "in-second");
    ana.writes(FRIDAY);
    running.end().await;
    for chat in ["own", "in-second"] {
        assert!(!ana.told(chat).contains("Fridays"), "{chat}");
    }
}

/// An older Troupe left the old id where it was, and a group has it again.
#[tokio::test]
async fn a_group_that_an_older_troupe_made_again_is_not_the_deleted_one() {
    let ana = private_shop();
    ana.turn("in-shop", "crew-1", FRIDAY).await;
    let hire = ana.hire().1;
    ana.changes_record(|crew| {
        crew["groups"][0]["keepsToItself"] = json!(false);
        crew["placeChats"][0]["gone"] = json!(true);
        crew["privateWork"] = json!([{ "memberId": "ana", "hire": hire, "group": "shop" }]);
    });
    let ana = ana.again();
    assert!(!ana.told("own").contains("Fridays"));
    ana.store.chat_in_group("ana", "shop", "in-second");
    ana.turn("in-second", "crew-2", &format!("{FRIDAY}{TAXES}"))
        .await;
    let ana = ana.again();
    let own = ana.told("own");
    assert!(own.contains("Taxes") && !own.contains("Fridays"), "{own}");
}

#[tokio::test]
async fn no_group_is_made_while_the_notes_of_an_earlier_one_have_its_id() {
    let ana = private_shop();
    ana.turn("in-shop", "crew-1", FRIDAY).await;
    let path = ana.dir.path().join(FILE_NAME);
    let aside = ana.dir.path().join("aside");
    std::fs::rename(&path, &aside).unwrap();
    // Nothing can be saved where a folder is.
    std::fs::create_dir(&path).unwrap();
    ana.store.delete_group("shop").unwrap();
    let shop = json!({ "id": "shop", "name": "Shop", "members": ["ana"] });
    let shop: crate::crew::CrewGroup = serde_json::from_value(shop).unwrap();
    for _ in 0..2 {
        assert!(ana.store.upsert_group(shop.clone()).is_err());
    }
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&aside, &path).unwrap();
    ana.store.upsert_group(shop).unwrap();
    assert!(!ana.again().told("own").contains("Fridays"));
}

#[tokio::test]
async fn what_the_member_makes_of_such_a_note_elsewhere_stays_there_too() {
    let ana = private_shop();
    ana.turn("in-shop", "crew-1", &format!("{FRIDAY}{TAXES}"))
        .await;
    // Another date, then other words under the same id, then no id.
    for (turn, text) in [
        ("2", FRIDAY.replace("added:1", "added:9")),
        ("3", MONDAY.to_string()),
        ("4", "- Invoices go out on Mondays\n".to_string()),
    ] {
        ana.turn("own", turn, &format!("{text}{TAXES}")).await;
        assert!(!ana.told("own").contains("Invoices"), "{text}");
        assert_eq!(ana.only_in(), [in_shop(), in_shop()], "{text}");
    }
    // Its history is over long before the note is.
    ana.store.remembered.held.lock().saved.changes.clear();
    ana.turn("own", "5", &ana.reads()).await;
    assert!(!ana.told("own").contains("Taxes"));
}

#[tokio::test]
async fn what_may_be_of_such_a_group_is_kept_too() {
    let ana = private_shop();
    // While the group's turn runs, nobody has read its note yet.
    let shop = ana.begins("in-shop", "crew-1").await;
    ana.writes(FRIDAY);
    assert!(!ana.told("own").contains("Fridays"));
    assert_eq!(ana.only_in(), [in_shop()]);
    // Two chats at once: it can be of either.
    let own = ana.begins("own", "2").await;
    ana.writes(&format!("{FRIDAY}{TAXES}"));
    shop.end().await;
    own.end().await;
    assert_eq!(ana.changes()[1].from.by, CrewNoteBy::Unclear);
    assert!(!ana.told("own").contains("Taxes"));

    // A turn that nobody saw end.
    let lost = ana.begins("in-shop", "crew-3").await;
    let notes = format!("{FRIDAY}{TAXES}- Lost\n");
    ana.writes(&notes);
    drop(lost);
    ana.turn("own", "4", &notes).await;
    assert!(!ana.told("own").contains("Lost"));
    assert!(ana.store.remembered.held.lock().watched.is_empty());
}

#[tokio::test]
async fn the_person_can_have_a_note_count_everywhere() {
    let ana = private_shop();
    ana.store
        .change_memory("ana", MemoryChange::Add("Mine"))
        .unwrap();
    let mine = ana.reads();
    ana.turn("in-shop", "crew-1", &format!("{mine}{FRIDAY}{TAXES}"))
        .await;
    assert_eq!(ana.only_in(), [vec![], in_shop(), in_shop()]);

    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    ana.store
        .remembered
        .on_change(move |delta| log.lock().push(delta["changes"][0].clone()));
    // Only the words the person saw.
    let everywhere = |id: &str, text: &str| ana.store.note_everywhere("ana", id, text);
    let refused = everywhere("inv", "Invoices go out on Mondays").unwrap_err();
    assert_eq!(refused.code(), "CREW_NOTE_CHANGED");
    assert_eq!(ana.only_in(), [vec![], in_shop(), in_shop()]);
    let view = everywhere("inv", "Invoices go out on Fridays").unwrap();
    assert!(view.notes[1].only_in.is_empty());
    assert!(view.notes[1].from.is_some(), "it still says where it was");
    assert_eq!(seen.lock().len(), 1);
    assert_eq!(seen.lock()[0]["text"], "Invoices go out on Fridays");
    assert!(seen.lock()[0].get("onlyIn").is_none());
    let ana = ana.again();
    let own = ana.told("own");
    assert!(own.contains("Mine") && own.contains("Fridays"), "{own}");
    assert!(!own.contains("Taxes"), "{own}");
    let unknown = ana.store.note_everywhere("ana", "unknown", "Mine");
    assert_eq!(unknown.unwrap_err().code(), "CREW_NOTE_CHANGED");
}

#[tokio::test]
async fn a_new_date_changes_nothing_about_where_a_note_counts() {
    let ana = private_shop();
    ana.turn("own", "1", TAXES).await;
    ana.turn("in-shop", "crew-1", &format!("{TAXES}{FRIDAY}"))
        .await;
    let text = "Invoices go out on Fridays";
    ana.store.note_everywhere("ana", "inv", text).unwrap();
    let dated = |line: &str| line.replace("added:", "added:9");
    let both = format!("{}{}", dated(TAXES), dated(FRIDAY));
    ana.turn("in-shop", "crew-2", &both).await;
    assert_eq!(ana.only_in(), [vec![], Vec::<String>::new()]);
    // Other words are another matter.
    ana.turn("in-shop", "crew-3", &format!("{MONDAY}{}", dated(TAXES)))
        .await;
    assert_eq!(ana.only_in(), [in_shop(), vec![]]);
}

#[tokio::test]
async fn what_a_killed_host_did_not_read_is_kept_too() {
    let ana = private_shop();
    ana.turn("own", "1", TAXES).await;
    let cut = ana.begins("in-shop", "crew-1").await;
    // The person writes one meanwhile.
    let add = |ana: &Ana, text: &str| ana.store.change_memory("ana", MemoryChange::Add(text));
    add(&ana, "During").unwrap();
    ana.writes(&format!("{}{FRIDAY}", ana.reads()));
    let ana = ana.again();
    drop(cut);
    add(&ana, "After").unwrap();
    let own = ana.told("own");
    assert!(own.contains("Taxes") && !own.contains("Fridays"), "{own}");
    assert!(own.contains("During") && own.contains("After"), "{own}");
    assert_eq!(ana.only_in(), [vec![], vec![], in_shop(), vec![]]);
    assert!(ana.store.remembered.held.lock().saved.at_work.is_empty());
}

#[tokio::test]
async fn a_file_that_cannot_be_used_lets_no_note_out() {
    let ana = private_shop();
    ana.turn("in-shop", "crew-1", FRIDAY).await;
    std::fs::write(ana.dir.path().join(FILE_NAME), "{").unwrap();
    let ana = ana.again().again();
    assert!(!ana.told("own").contains("Fridays"));
    assert!(ana.told("in-shop").contains("Fridays"));
    let files = std::fs::read_dir(ana.dir.path()).unwrap().flatten();
    let is_copy = |name: &str| name.starts_with("crew-remembered.json.corrupt-");
    let copies = files.filter(|file| is_copy(&file.file_name().to_string_lossy()));
    let copies: Vec<_> = copies.map(|file| std::fs::read(file.path())).collect();
    assert_eq!(copies.len(), 1, "a second start finds a good one");
    assert_eq!(copies[0].as_deref().unwrap(), b"{");
}

/// `keeps_to_itself` is how the group was when it was deleted.
#[tokio::test]
async fn a_lost_list_does_not_let_out_the_notes_of_a_deleted_group() {
    for keeps_to_itself in [true, false] {
        let ana = ana();
        ana.shop_keeps(keeps_to_itself);
        ana.turn("in-shop", "crew-1", FRIDAY).await;
        ana.store.delete_group("shop").unwrap();
        ana.store.forget_gone_chat("in-shop").unwrap();
        // As a later Troupe may have left it.
        let newer = r#"{"version":2,"rev":1,"changes":[]}"#;
        std::fs::write(ana.dir.path().join(FILE_NAME), newer).unwrap();
        let ana = ana.again();
        assert_eq!(ana.told("own").contains("Fridays"), !keeps_to_itself);
        let wire = crate::crew::view_value(&ana.store.view());
        assert!(wire.get("privateWork").is_none());
        // What comes after that is known again.
        ana.turn("own", "2", &format!("{FRIDAY}{TAXES}")).await;
        assert!(ana.told("own").contains("Taxes"));
    }
}

#[tokio::test]
async fn a_password_that_was_removed_leaves_no_trace_of_its_group() {
    let ana = private_shop();
    let line = "- Shop password: correct-horse-9 <!-- crew-note:key added:1 -->\n";
    ana.turn("in-shop", "crew-1", line).await;
    let saved = || -> Value {
        let saved = std::fs::read(ana.dir.path().join(FILE_NAME)).unwrap();
        serde_json::from_slice(&saved).unwrap()
    };
    let known = |saved: &Value| saved["learned"][0]["lines"].as_object().unwrap().len();
    assert_eq!(known(&saved()), 1);
    let removed = ana.store.change_memory("ana", MemoryChange::Remove("key"));
    assert_eq!(known(&saved()), 0);
    // It is kept as before when it is put back.
    let change = removed.unwrap().change_id.unwrap();
    ana.store.set_remembered(&change, true).unwrap();
    assert_eq!(known(&saved()), 1);
    assert!(!ana.told("own").contains("password: correct"));
}

#[tokio::test]
async fn notes_from_before_this_go_by_what_the_changes_say() {
    let ana = private_shop();
    ana.writes("- Old\n");
    ana.turn("in-shop", "crew-1", &format!("- Old\n{FRIDAY}"))
        .await;
    let path = ana.dir.path().join(FILE_NAME);
    let saved = std::fs::read_to_string(&path).unwrap();
    let mut saved: Value = serde_json::from_str(&saved).unwrap();
    let fields = saved.as_object_mut().unwrap();
    assert!(fields.remove("learned").is_some() && fields.remove("groups").is_some());
    std::fs::write(&path, saved.to_string()).unwrap();

    let ana = ana.again();
    let own = ana.told("own");
    assert!(own.contains("- Old") && !own.contains("Fridays"), "{own}");
}

#[tokio::test]
async fn a_line_that_is_cut_is_not_told_as_if_nobody_knew_it() {
    let ana = private_shop();
    let private = format!("- Shop {}\n", "secret plan ".repeat(200));
    let rest = format!(
        "- {}\n",
        "x".repeat(crate::crew::memory::MAX_MEMORY_BYTES - 500)
    );
    ana.turn("in-shop", "crew-1", &private).await;
    ana.turn("own", "2", &format!("{private}{rest}")).await;
    let own = ana.told("own");
    assert!(own.contains("xxxx") && !own.contains("secret plan"));
}

#[tokio::test]
async fn a_note_of_a_file_that_is_too_long_can_count_everywhere() {
    let ana = private_shop();
    let long = format!("- {}\n", "x".repeat(crate::crew::memory::MAX_MEMORY_BYTES));
    ana.writes(&long);
    ana.turn("in-shop", "crew-1", &format!("{long}{FRIDAY}"))
        .await;
    assert!(!ana.told("own").contains("Fridays"));
    let text = "Invoices go out on Fridays";
    let view = ana.store.note_everywhere("ana", "inv", text).unwrap();
    assert!(view.truncated);
    assert!(ana.told("own").contains("Fridays"));
    assert_eq!(ana.reads(), format!("{long}{FRIDAY}"));
}

/// The id of a note is no secret, but whether there is one is.
#[tokio::test]
async fn only_a_chat_that_is_told_a_note_can_change_it() {
    let ana = private_shop();
    ana.turn("own", "1", TAXES).await;
    ana.turn("in-shop", "crew-1", &format!("{TAXES}{FRIDAY}"))
        .await;
    let _own = ana.begins("own", "2").await;
    for new in [Some("Invoices go out on Mondays"), None] {
        let kept = ana.store.change_own_note("own", "inv", new).unwrap_err();
        assert_eq!(kept.code, "unknown_note");
        assert_eq!(
            kept,
            ana.store.change_own_note("own", "none", new).unwrap_err()
        );
    }
    let whole = FRIDAY.trim_end();
    let kept = ana.store.change_own_note("own", whole, None).unwrap_err();
    assert_eq!(kept.code, "unknown_note");
    assert_eq!(ana.reads(), format!("{TAXES}{FRIDAY}"));

    let _shop = ana.begins("in-shop", "crew-2").await;
    let new = Some("Invoices go out on Mondays");
    let done = ana.store.change_own_note("in-shop", "inv", new).unwrap();
    assert_eq!(done, NoteDone::Changed);
    assert_eq!(ana.only_in(), [vec![], in_shop()], "it stays there");
    assert!(ana.told("in-shop").contains("on Mondays"));
    assert!(!ana.told("own").contains("on Mondays"));
    // What it was is not told either, and the change says where it counts.
    assert_eq!(ana.changes().pop().unwrap().only_in, in_shop());
}

/// It was open when the note was changed in another chat, and is not any more.
#[tokio::test]
async fn a_changed_note_keeps_the_groups_of_the_note() {
    let ana = ana();
    ana.turn("in-shop", "crew-1", FRIDAY).await;
    let turn = ana.begins("own", "2").await;
    let new = Some("Invoices go out on Mondays");
    ana.store.change_own_note("own", "inv", new).unwrap();
    turn.end().await;
    ana.shop_keeps(true);
    let ana = ana.again();
    assert_eq!(ana.only_in(), [in_shop()]);
    assert!(!ana.told("own").contains("on Mondays"));
}

/// An open group can keep to itself one day, also what was learned before.
#[tokio::test]
async fn what_a_group_knows_goes_into_no_note_that_counts_beyond_it() {
    const RAISE: &str = "- Sari's raise is decided in May <!-- crew-note:raise added:1 -->\n";
    const PAY: &str = "- Sari gets 8 percent more <!-- crew-note:pay added:2 -->\n";
    let ana = ana();
    ana.turn("own", "1", RAISE).await;
    ana.turn("in-shop", "crew-1", &format!("{RAISE}{PAY}"))
        .await;
    let turn = ana.begins("own", "notes-tidy-1").await;
    let put = |note: &str, new: &str| ana.store.change_own_note("own", note, Some(new));
    let both = "Sari's raise is decided in May, 8 percent";
    assert_eq!(put("raise", both).unwrap_err().code, "not_in_notes");
    // The other way round it stays with the group, and so it may.
    assert_eq!(put("pay", both), Ok(NoteDone::Changed));
    let dropped = ana.store.change_own_note("own", "pay", None);
    assert_eq!(dropped, Ok(NoteDone::Dropped));
    assert_eq!(put("raise", both).unwrap_err().code, "not_in_notes");
    turn.end().await;
    ana.shop_keeps(true);
    assert!(!ana.told("own").contains("8 percent"));
}

/// Nor a word without a number, also when the group's note is gone by then.
#[tokio::test]
async fn the_words_of_a_group_go_into_no_note_that_counts_beyond_it() {
    const SOLO: &str = "- Sari works in Solo <!-- crew-note:solo added:1 -->\n";
    const RAISE: &str = "- Sari gets a raise <!-- crew-note:raise added:2 -->\n";
    let ana = ana();
    ana.turn("own", "1", SOLO).await;
    ana.turn("in-shop", "crew-1", &format!("{SOLO}{RAISE}"))
        .await;
    let both = Some("Sari works in Solo, gets a raise");
    let is_refused = || {
        let refused = ana.store.change_own_note("own", "solo", both).unwrap_err();
        assert_eq!(refused.code, "not_in_notes");
        assert!(refused.message.contains("The word \"gets\""), "{refused:?}");
        assert!(refused.message.contains("leave both as they are"));
    };
    let turn = ana.begins("own", "notes-tidy-1").await;
    let answer = ana.store.answers("own", Some("notes-tidy-1"), None, None);
    is_refused();
    // What the notes have can be said in another order.
    let other = Some("In Solo works Sari");
    let done = ana.store.change_own_note("own", "solo", other);
    assert_eq!(done, Ok(NoteDone::Changed));
    // The other way round it stays with the group, and so it may.
    let done = ana.store.change_own_note("own", "raise", both);
    assert_eq!(done, Ok(NoteDone::Changed));
    let dropped = ana.store.change_own_note("own", "raise", None);
    assert_eq!(dropped, Ok(NoteDone::Dropped));
    is_refused();
    // It breaks off, and the person says to go on.
    drop(answer);
    turn.end().await;
    let turn = ana.begins("own", "2").await;
    let answer = ana.store.answers("own", Some("2"), None, Some("go on"));
    is_refused();
    answer.end();
    turn.end().await;
    ana.shop_keeps(true);
    assert!(!ana.told("own").contains("raise"));
}

/// Without a group there is nothing to keep in one.
#[tokio::test]
async fn a_member_of_no_group_can_tidy_with_words_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let ana = Ana {
        store: Arc::new(CrewStore::open(dir.path())),
        dir,
        id: MemberId::parse("ana").unwrap(),
    };
    ana.store.upsert_member(test_member("ana"), None).unwrap();
    let hire = ana.hire().1;
    let own = ana.store.set_member_chat(&ana.id, hire, Some("own"));
    own.unwrap();
    ana.turn("own", "1", FRIDAY).await;
    let _turn = ana.begins("own", "notes-tidy-1").await;
    let new = Some("Every invoice leaves on Fridays");
    let done = ana.store.change_own_note("own", "inv", new);
    assert_eq!(done, Ok(NoteDone::Changed));
}

/// A host that is killed between the file and its own record of the change.
#[tokio::test]
async fn a_changed_note_keeps_its_groups_over_a_cut() {
    let ana = ana();
    ana.turn("in-shop", "crew-1", FRIDAY).await;
    let turn = ana.begins("own", "2").await;
    let copy = tempfile::tempdir().unwrap();
    let from = ana.store.works_from("own").unwrap();
    let change = Change {
        before: Some(Line::of(FRIDAY.trim_end())),
        after: Some(Line::of(MONDAY.trim_end())),
        below: None,
    };
    let is_cut = || {
        let record = [FILE_NAME, crate::crew::store::FILE_NAME];
        for name in record {
            std::fs::copy(ana.dir.path().join(name), copy.path().join(name)).unwrap();
        }
    };
    let hire = ana.hire();
    ana.store
        .make_change(&ana.id, &hire, &from, change, is_cut)
        .unwrap();
    turn.end().await;

    let next = Ana {
        store: Arc::new(CrewStore::open(copy.path())),
        dir: copy,
        id: ana.id.clone(),
    };
    next.shop_keeps(true);
    std::fs::create_dir_all(next.file().parent().unwrap()).unwrap();
    next.writes(MONDAY);
    assert_eq!(next.only_in(), [in_shop()]);
    assert!(!next.told("own").contains("on Mondays"));
}
