//! A member changes or drops its notes with `crew_note_change`.

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};

use super::*;
use crate::crew::skills::NotDone;

/// The id of a turn in which she tidies.
const TIDY: &str = "notes-tidy-1";

impl Ana {
    fn makes(&self, chat: &str, note: &str, new: &str) -> Result<NoteDone, NotDone> {
        self.store.change_own_note(chat, note, Some(new))
    }

    fn drops(&self, chat: &str, note: &str) -> Result<NoteDone, NotDone> {
        self.store.change_own_note(chat, note, None)
    }

    /// She wrote `notes` in an earlier turn.
    async fn has(&self, notes: &str) {
        let turn = self.begins("own", "0").await;
        self.writes(notes);
        turn.end().await;
    }

    /// The person adds a note in About, and gets its id.
    fn is_given(&self, text: &str) -> String {
        let added = self.store.change_memory("ana", MemoryChange::Add(text));
        added.unwrap().notes.pop().unwrap().id
    }
}

fn code(refused: Result<NoteDone, NotDone>) -> &'static str {
    refused.unwrap_err().code
}

/// Every one of them is said in a chat that may not have all of the file.
#[test]
fn no_refusal_sends_her_to_the_file() {
    let io = CrewError::Io("MEMORY.md could not be read or written safely".into());
    let over = CrewError::Invalid("MEMORY.md exceeds 64 KiB; edit the file".into());
    for error in [CrewError::NoteChanged, over, io] {
        let refused = NotDone::from(error);
        assert!(!refused.message.contains("MEMORY.md"), "{refused:?}");
        assert!(refused.message.contains("Do not add a second") || refused.code == "not_saved");
    }
    let late = crate::acp::host_mcp::skill_tools::NOTE_LATE;
    assert!(!late.contains("MEMORY.md"));
    assert!(
        late.contains("Do not drop it again"),
        "it can be there twice"
    );
}

#[tokio::test]
async fn one_note_is_changed_and_one_dropped_each_with_its_undo() {
    let ana = ana();
    ana.has(&format!("- First\n{FRIDAY}{TAXES}")).await;
    let turn = ana.begins("in-shop", "crew-1").await;
    let done = ana.makes("in-shop", "inv", "- Invoices go out on Mondays ");
    assert_eq!(done, Ok(NoteDone::Changed));
    // The answer of the first call was lost.
    let again = ana.makes("in-shop", "crew-note:inv", "Invoices go out on Mondays");
    assert_eq!(again, Ok(NoteDone::Changed));
    assert_eq!(ana.drops("in-shop", "tax"), Ok(NoteDone::Dropped));
    turn.end().await;

    let left = ana.reads();
    let (first, monday) = left.split_once('\n').unwrap();
    assert_eq!(first, "- First");
    let start = "- Invoices go out on Mondays <!-- crew-note:inv added:";
    assert!(monday.starts_with(start), "{monday}");
    let changes = ana.changes().split_off(3);
    let kinds: Vec<_> = changes.iter().map(|change| change.kind).collect();
    use CrewRememberedKind::{Changed, Removed};
    assert_eq!(kinds, [Changed, Removed], "and nothing found by comparing");
    for change in &changes {
        assert_eq!(change.from.by, CrewNoteBy::Member);
        assert_eq!(change.from.turn_id.as_deref(), Some("crew-1"));
        ana.store.set_remembered(&change.id, true).unwrap();
    }
    assert_eq!(ana.reads(), format!("- First\n{FRIDAY}{TAXES}"));
}

#[tokio::test]
async fn a_line_without_an_id_is_named_by_its_words_and_gets_one() {
    let ana = ana();
    ana.has("# Shop\n* Opens at 9\n* Two\n- Two\n").await;
    let _turn = ana.begins("own", "1").await;
    assert_eq!(
        ana.makes("own", "Opens at 9", "Opens at 10"),
        Ok(NoteDone::Changed)
    );
    assert!(ana.reads().contains("\n- Opens at 10 <!-- crew-note:"));
    assert_eq!(
        code(ana.drops("own", "Two")),
        "unknown_note",
        "there are two"
    );
    assert_eq!(ana.drops("own", "* Two"), Ok(NoteDone::Dropped));
    assert_eq!(code(ana.drops("own", "Shop")), "unknown_note");
    let none = ana.drops("own", "none").unwrap_err().message;
    assert!(!none.contains("MEMORY.md") && none.contains("give the whole line"));
    for unfit in [
        "",
        "one\ntwo",
        "\u{1b}",
        "—",
        "a <!-- crew-note:b",
        &"x".repeat(501),
    ] {
        assert_eq!(
            code(ana.makes("own", "- Two", unfit)),
            "invalid_note",
            "{unfit}"
        );
    }
    assert!(ana.reads().contains("- Two\n"));
}

#[tokio::test]
async fn what_the_person_wrote_stays_unless_they_write_again() {
    let ana = ana();
    let milk = ana.is_given("I drink no milk");
    let refuses = |ana: &Ana| {
        assert_eq!(
            code(ana.makes("own", &milk, "They drink milk")),
            "users_note"
        );
        assert_eq!(code(ana.drops("own", &milk)), "users_note");
        assert!(ana.reads().contains("- I drink no milk <!--"));
    };
    // A routine, a round of a job or another member began it.
    let turn = ana.begins("own", "routine-1").await;
    let answer = ana.store.answers("own", Some("routine-1"), None, None);
    refuses(&ana);
    // A button that an AI drew.
    let mut pressed = TextContent::new("Forget that I drink no milk");
    let by_ai = json!({ "troupe.dev/writtenBy": "ai" });
    pressed.meta = serde_json::from_value(by_ai).unwrap();
    ana.store
        .user_presses("own", &[ContentBlock::Text(pressed)]);
    refuses(&ana);
    // She is done, and goes on without a turn.
    answer.end();
    refuses(&ana);
    turn.end().await;

    let turn = ana.begins("own", "2").await;
    let said = Some("I drink milk again");
    let answer = ana.store.answers("own", Some("2"), None, said);
    assert_eq!(
        ana.makes("own", &milk, "They drink milk"),
        Ok(NoteDone::Changed)
    );
    answer.end();
    turn.end().await;

    // It is still the person's note, in her words.
    let turn = ana.begins("own", "routine-2").await;
    assert_eq!(code(ana.drops("own", &milk)), "users_note");
    turn.end().await;
}

#[tokio::test]
async fn what_the_person_wrote_stays_while_she_tidies() {
    let ana = ana();
    ana.has(&format!("- By hand\n{TAXES}")).await;
    let milk = ana.is_given("I drink no milk");
    let ana = ana.again();
    let _turn = ana.begins("own", TIDY).await;
    let _answer = ana.store.answers("own", Some(TIDY), None, None);
    // Also when they write something into the turn.
    let more = ContentBlock::Text(TextContent::new("Thanks, Ana"));
    ana.store.user_adds("own", &[more]);
    assert_eq!(code(ana.drops("own", &milk)), "users_note");
    assert_eq!(ana.drops("own", "tax"), Ok(NoteDone::Dropped));

    // Nobody saw who wrote it.
    ana.writes("- Older than Troupe\n");
    let ana = ana.again();
    let _turn = ana.begins("own", TIDY).await;
    assert_eq!(code(ana.drops("own", "Older than Troupe")), "users_note");
}

#[tokio::test]
async fn new_words_have_only_what_the_notes_have_while_she_tidies() {
    let ana = ana();
    let rent = "- The rent is $900, due on 5 March <!-- crew-note:rent added:4 -->\n";
    ana.has(&format!("{FRIDAY}{TAXES}{rent}")).await;
    let turn = ana.begins("own", TIDY).await;
    for made_up in [
        "Invoices go out on Mondays",
        "Invoices go out on Fridays at 9",
        "Invoices go out on 6 March",
        "Invoices go to sari@bener.id",
    ] {
        assert_eq!(
            code(ana.makes("own", "inv", made_up)),
            "not_in_notes",
            "{made_up}"
        );
    }
    assert!(ana.reads().starts_with(FRIDAY));
    // What the same turn took out was in the notes too.
    assert_eq!(ana.drops("own", "rent"), Ok(NoteDone::Dropped));
    let both = "Invoices go out on Fridays, the rent is $900, due on 5 March";
    assert_eq!(ana.makes("own", "inv", both), Ok(NoteDone::Changed));
    turn.end().await;

    let _next = ana.begins("own", "2").await;
    assert_eq!(
        code(ana.makes("own", "none", "Fridays at 9")),
        "unknown_note"
    );
    assert_eq!(
        ana.makes("own", "tax", "Taxes are due in May"),
        Ok(NoteDone::Changed)
    );
}

#[tokio::test]
async fn two_who_write_at_once_lose_nothing() {
    let ana = ana();
    ana.has(&format!("{FRIDAY}{TAXES}")).await;
    let one = ana.begins("own", "1").await;
    let two = ana.begins("in-shop", "crew-1").await;
    let change = |after: &str| Change {
        before: Some(Line::of(FRIDAY.trim_end())),
        after: Some(Line::of(after.trim_end())),
        below: None,
    };
    let (hire, from) = (ana.hire(), ana.store.works_from("own").unwrap());
    // The other chat adds a line between the reading and the writing.
    let mut times = 0;
    let adds = || {
        times += 1;
        if times == 1 {
            ana.writes(&format!("{}- Late\n", ana.reads()));
        }
    };
    let made = ana
        .store
        .make_change(&ana.id, &hire, &from, change(MONDAY), adds);
    assert_eq!((made, times), (Ok(()), 2));
    assert_eq!(ana.reads(), format!("{MONDAY}{TAXES}- Late\n"));

    // Or the other one was first with this very note.
    let raced = ana
        .store
        .make_change(&ana.id, &hire, &from, change(TAXES), || {});
    assert_eq!(raced, Err(CrewError::NoteChanged));
    assert_eq!(ana.reads(), format!("{MONDAY}{TAXES}- Late\n"));
    assert_eq!(ana.drops("in-shop", "tax"), Ok(NoteDone::Dropped));
    assert_eq!(ana.reads(), format!("{MONDAY}- Late\n"));
    two.end().await;
    one.end().await;
}

/// Every one of them has an Undo, in whatever order they are pressed.
#[tokio::test]
async fn an_earlier_change_is_taken_back_with_those_after_it() {
    let ana = ana();
    ana.has(FRIDAY).await;
    let turn = ana.begins("own", "1").await;
    ana.makes("own", "inv", "Invoices go out on Mondays")
        .unwrap();
    ana.makes("own", "inv", "Invoices go out on Tuesdays")
        .unwrap();
    ana.drops("own", "inv").unwrap();
    turn.end().await;
    assert_eq!(ana.reads(), "");
    let ids: Vec<String> = ana.changes().into_iter().map(|change| change.id).collect();
    let undone =
        |ana: &Ana| -> Vec<bool> { ana.changes().iter().map(|change| change.undone).collect() };

    let back = ana.store.set_remembered(&ids[1], true).unwrap();
    assert!(back.undone && back.id == ids[1]);
    assert_eq!(ana.reads(), FRIDAY);
    assert_eq!(
        undone(&ana),
        [false, true, true, true],
        "the page says so of all"
    );

    // And each is put in place again, the first one first.
    assert!(ana.store.set_remembered(&ids[2], false).is_err());
    for id in &ids[1..] {
        ana.store.set_remembered(id, false).unwrap();
    }
    assert_eq!(ana.reads(), "");
    assert_eq!(undone(&ana), [false; 4]);

    // The note itself was hers too, and what a person did since is not undone.
    ana.store.set_remembered(&ids[3], true).unwrap();
    let note = ana.store.member_memory("ana").unwrap().notes.remove(0);
    let person = ana
        .store
        .change_memory("ana", MemoryChange::Remove(&note.id));
    assert!(person.is_ok());
    assert!(ana.store.set_remembered(&ids[1], true).is_err());
    assert_eq!(ana.reads(), "");
}

#[tokio::test]
async fn a_change_makes_no_address_known() {
    const OFFICE: &str = "office@bener.id";
    let ana = ana();
    ana.has(&format!(
        "- Bener is paid at {OFFICE} <!-- crew-note:pay added:1 -->\n"
    ))
    .await;
    let _turn = ana.begins("own", "1").await;
    let new = format!("Bener is paid at {OFFICE}, 204.000 each month");
    assert_eq!(ana.makes("own", "pay", &new), Ok(NoteDone::Changed));
    let known = ana.store.known_addresses(OFFICE, None).unwrap();
    assert!(!known.to_string().contains(OFFICE), "{known}");
}

#[tokio::test]
async fn she_is_at_work_until_every_chat_is_done() {
    let ana = ana();
    assert!(!ana.store.is_at_work(&ana.hire()));
    let turn = ana.begins("in-shop", "crew-1").await;
    assert!(ana.store.is_at_work(&ana.hire()));
    turn.end().await;
    assert!(!ana.store.is_at_work(&ana.hire()));
}

/// Agents write these lines themselves, and not always as the host does.
#[tokio::test]
async fn an_odd_line_is_named_whole_and_a_note_can_begin_with_a_sign() {
    let ana = ana();
    let odd = "* Opens at 9 <!-- crew-note:open added:2026-12-30 -->";
    ana.has(&format!("{odd}\n- #orders is where Nina posts returns\n"))
        .await;
    let _turn = ana.begins("own", "1").await;
    assert_eq!(
        code(ana.makes("own", "open", "Opens at 10")),
        "unknown_note"
    );
    assert_eq!(ana.makes("own", odd, "Opens at 10"), Ok(NoteDone::Changed));
    let raka = "#orders is where Raka posts returns";
    let done = ana.makes("own", "#orders is where Nina posts returns", raka);
    assert_eq!(done, Ok(NoteDone::Changed));
    assert!(ana.reads().contains(&format!("- {raka} <!-- crew-note:")));
}

#[tokio::test]
async fn a_refusal_for_the_persons_note_says_what_to_do_instead() {
    let ana = ana();
    let milk = ana.is_given("I drink no milk");
    for (turn, next) in [
        ("routine-1", "Do not add a second one."),
        (TIDY, "Go on with the next one."),
    ] {
        let running = ana.begins("own", turn).await;
        let refused = ana.drops("own", &milk).unwrap_err();
        assert!(refused.message.contains(next), "{turn}: {refused:?}");
        running.end().await;
    }
}

/// "Try again" of an app sends the words of the press as a message.
#[tokio::test]
async fn the_words_of_the_press_are_not_the_persons() {
    let ana = ana();
    let milk = ana.is_given("I drink no milk");
    let _turn = ana.begins("own", "2").await;
    // As a message comes in: `prompt_turn` hands over what of it was typed.
    let says = |text: &str| {
        let message = [ContentBlock::Text(TextContent::new(text))];
        let said = crate::crew::skills::typed(&message);
        ana.store.answers("own", Some("2"), None, Some(&said))
    };
    let _pressed = says(troupe_crew_words::sent_by_app::TIDY_UP);
    assert_eq!(code(ana.drops("own", &milk)), "users_note");
    let _typed = says("Forget the milk");
    assert_eq!(ana.drops("own", &milk), Ok(NoteDone::Dropped));
}

/// The account reached its limit, and the chat went on with another one.
#[tokio::test]
async fn what_goes_on_after_tidying_still_tidies() {
    let ana = ana();
    ana.has(FRIDAY).await;
    let admitted = AdmittedTurn {
        chat: "own".into(),
        member: ana.id.clone(),
        hire: ana.hire().1,
    };
    let on = Some(TIDY.to_string());
    let _turn = ana.store.remembers(admitted, Some("2".into()), on).await;
    let made_up = "Invoices go out on Fridays at 9";
    assert_eq!(code(ana.makes("own", "inv", made_up)), "not_in_notes");
}

#[tokio::test]
async fn a_note_of_an_unknown_writer_is_not_hers_once_she_reworded_it() {
    let ana = ana();
    ana.writes("- The rent is 900\n");
    let ana = ana.again();
    let rent = |ana: &Ana, was: &str, new: &str| {
        let _answer = ana.store.answers("own", Some("1"), None, Some("It is new"));
        assert_eq!(ana.makes("own", was, new), Ok(NoteDone::Changed));
    };
    let turn = ana.begins("own", "1").await;
    rent(&ana, "The rent is 900", "The rent is 950");
    rent(&ana, "The rent is 950", "The rent is 980");
    turn.end().await;
    let turn = ana.begins("own", TIDY).await;
    assert_eq!(code(ana.drops("own", "The rent is 980")), "users_note");
    turn.end().await;

    // Nor when she wrote the same into the file anew.
    ana.writes("- By hand\n");
    let ana = ana.again();
    let turn = ana.begins("own", "2").await;
    ana.writes("- By hand <!-- crew-note:new added:1 -->\n");
    turn.end().await;
    let _turn = ana.begins("own", TIDY).await;
    assert_eq!(code(ana.drops("own", "new")), "users_note");
}

/// Only the newest changes are kept.
#[tokio::test]
async fn a_note_of_the_person_stays_theirs_when_its_adding_is_forgotten() {
    let ana = ana();
    let milk = ana.is_given("I drink no milk");
    let turn = ana.begins("own", "1").await;
    let answer = ana.store.answers("own", Some("1"), None, Some("A little"));
    ana.makes("own", &milk, "They drink little milk").unwrap();
    answer.end();
    turn.end().await;
    let first = ana.store.remembered.held.lock().saved.changes.remove(0);
    assert_eq!(first.from.by, CrewNoteBy::User);
    let _turn = ana.begins("own", TIDY).await;
    assert_eq!(code(ana.drops("own", &milk)), "users_note");
}

/// As two notes are put together: hers gets the words, and the other one goes.
#[tokio::test]
async fn her_own_note_with_the_same_words_opens_none_of_the_persons() {
    const OLD: &str = "- Ship with JNE, never with others\n";
    let ana = ana();
    ana.writes(OLD);
    let ana = ana.again();
    ana.has(&format!(
        "{OLD}- Ship with JNE <!-- crew-note:jne added:1 -->\n"
    ))
    .await;
    let turn = ana.begins("own", TIDY).await;
    let both = "Ship with JNE, never with others";
    assert_eq!(ana.makes("own", "jne", both), Ok(NoteDone::Changed));
    assert_eq!(code(ana.drops("own", OLD)), "users_note");
    assert_eq!(ana.drops("own", "jne"), Ok(NoteDone::Dropped));
    turn.end().await;
    assert_eq!(ana.reads(), OLD);

    // She writes the very same line below it. Only one of the two is hers.
    ana.has(&format!("{OLD}{OLD}")).await;
    let _turn = ana.begins("own", TIDY).await;
    assert_eq!(ana.drops("own", OLD), Ok(NoteDone::Dropped));
    assert_eq!(code(ana.drops("own", OLD)), "users_note");
    assert_eq!(ana.reads(), OLD);
}

#[tokio::test]
async fn a_note_of_hers_with_another_date_is_still_hers() {
    let ana = ana();
    ana.has(FRIDAY).await;
    ana.has(&FRIDAY.replace("added:1", "added:9")).await;
    let _turn = ana.begins("own", TIDY).await;
    assert_eq!(ana.drops("own", "inv"), Ok(NoteDone::Dropped));
}

/// The account's limit, a Stop, or the host went away.
#[tokio::test]
async fn what_the_person_writes_after_a_tidying_that_broke_off_still_tidies() {
    let ana = ana();
    ana.has(FRIDAY).await;
    let milk = ana.is_given("I drink no milk");
    drop(ana.store.answers("own", Some(TIDY), None, None));
    let ana = ana.again();
    // Neither a routine nor an answer in a group ends it, and neither tidies.
    let routine = ana.store.answers("own", Some("routine-1"), None, None);
    routine.end();
    let turn = ana.begins("in-shop", "crew-1").await;
    let said = Some("They go out on Mondays");
    let answer = ana.store.answers("in-shop", Some("crew-1"), None, said);
    let monday = "Invoices go out on Mondays, not before";
    assert_eq!(ana.makes("in-shop", "inv", monday), Ok(NoteDone::Changed));
    answer.end();
    turn.end().await;

    // The first of them breaks off too.
    for breaks_off in [true, false] {
        let turn = ana.begins("own", "2").await;
        let answer = ana.store.answers("own", Some("2"), None, Some("go on"));
        let refused = ana.drops("own", &milk).unwrap_err();
        assert_eq!(refused.code, "users_note", "{breaks_off}");
        assert!(refused.message.contains("ask once more"), "{refused:?}");
        let made_up = ana.makes("own", "inv", "Invoices go out on Mondays at 9");
        let refused = made_up.unwrap_err();
        assert_eq!(refused.code, "not_in_notes", "{breaks_off}");
        assert!(refused.message.contains("ask once more"), "{refused:?}");
        if breaks_off {
            drop(answer);
        } else {
            answer.end();
        }
        turn.end().await;
    }

    let _turn = ana.begins("own", "3").await;
    let said = Some("Forget the milk");
    let _answer = ana.store.answers("own", Some("3"), None, said);
    assert_eq!(ana.drops("own", &milk), Ok(NoteDone::Dropped));
}

#[tokio::test]
async fn a_tidying_that_came_to_its_end_leaves_nothing_behind() {
    let ana = ana();
    let milk = ana.is_given("I drink no milk");
    ana.store.answers("own", Some(TIDY), None, None).end();
    let _turn = ana.begins("own", "2").await;
    let said = Some("Forget the milk");
    let _answer = ana.store.answers("own", Some("2"), None, said);
    assert_eq!(ana.drops("own", &milk), Ok(NoteDone::Dropped));
}
