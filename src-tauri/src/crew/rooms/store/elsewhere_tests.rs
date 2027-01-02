#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a member's own chat is still to be told, and stores of other versions.

use super::*;
use crate::crew::rooms::model::{End, NewTurn, Target, Turn};
use crate::crew::rooms::store::{Ask, DB_FILE_NAME, MIGRATIONS};

const GROUP: &str = "launch";
const HOME: &str = "ana-home";
const ROOM: &str = "ana-launch";
const NOW: i64 = 100 * DAY_MS;

fn open(dir: &tempfile::TempDir) -> RoomStore {
    RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap()
}

fn store() -> (RoomStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    (store, dir)
}

fn target(member: &str) -> Target {
    Target {
        member_id: member.to_string(),
        name: member.to_uppercase(),
        hire: 1,
    }
}

fn run(store: &RoomStore, id: &str, chat: &str) -> Turn {
    store.claim(id, NOW).unwrap().unwrap();
    store.accepted(id, chat).unwrap().unwrap()
}

/// The user writes `text` in the group, and `member` works on it in `chat`.
fn asked(store: &RoomStore, text: &str, member: &str, chat: &str) -> Turn {
    let entries = store.post(GROUP, text, &[], vec![target(member)], None, NOW);
    run(store, entries.unwrap()[1].id(), chat)
}

fn end(store: &RoomStore, turn: &Turn, end: End, at: i64) {
    let ended = store.finish(&turn.id, TurnState::Running, end, at);
    ended.unwrap().unwrap();
}

fn answer(store: &RoomStore, turn: &Turn, at: i64) {
    end(store, turn, End::Done(Some("Yes.".to_string())), at);
}

/// A turn that the user began in the chat of cleo.
fn own_of_cleo(store: &RoomStore, chat_turn: &str) -> Turn {
    let own = store.open_own_turn(target("cleo"), "cleo-home", chat_turn, 3, NOW);
    own.unwrap()
}

fn hand_off(store: &RoomStore, asker: &Turn, to: &str, title: &str) -> Turn {
    let ask = Ask {
        target: target(to),
        title,
        message: "Please",
        chat_turn: "in-chat",
        barred: None,
    };
    let handed = store.hand_off(asker, ask, 3, NOW).unwrap();
    handed.turn.unwrap()
}

/// The turn ends before the host has a chat for it.
fn fails_without_a_chat(store: &RoomStore, id: &str) {
    store.claim(id, NOW).unwrap().unwrap();
    let lost = store.finish(id, TurnState::Running, End::Failed("chat"), NOW);
    assert!(lost.unwrap().unwrap().chat_id.is_none());
}

fn news(store: &RoomStore) -> Elsewhere {
    store.elsewhere("ana", 1, HOME, NOW, |_| true).unwrap()
}

fn ids(told: &[Did]) -> Vec<&str> {
    told.iter().map(|did| did.id.as_str()).collect()
}

fn user(message: &str) -> AskedBy {
    AskedBy::User(message.to_string())
}

#[test]
fn work_of_other_chats_is_new_until_the_chat_was_told() {
    let (store, _dir) = store();
    assert_eq!(news(&store), Elsewhere::default());
    let first = asked(&store, "Is it paid?", "ana", ROOM);
    let second = asked(&store, "And shipped?", "ana", "ana-other");
    // In the order they ended, not in the order they began.
    answer(&store, &second, NOW);
    answer(&store, &first, NOW);
    let told = news(&store);
    assert_eq!(ids(&told.done), [first.id.as_str(), second.id.as_str()]);
    assert_eq!(told.done[0].asked, user("Is it paid?"));
    assert_eq!(told.done[0].text.as_deref(), Some("Yes."));
    assert_eq!(news(&store), told, "to read is not to tell");

    store.set_told(HOME, told.until.unwrap()).unwrap();
    let after = news(&store);
    assert!(after.done.is_empty());
    assert_eq!(after.until, None);
    // A later change of the row does not make it new.
    let later = asked(&store, "Anything else?", "ana", ROOM);
    answer(&store, &later, NOW);
    assert_eq!(ids(&news(&store).done), [later.id.as_str()]);
    // The mark is that of the chat, not that of the member.
    let new_home = store.elsewhere("ana", 1, "ana-new-home", NOW, |_| true);
    assert_eq!(new_home.unwrap().done.len(), 3);
}

#[test]
fn work_that_is_not_the_members_or_not_elsewhere_is_no_news() {
    let (store, _dir) = store();
    let own = asked(&store, "Here", "ana", HOME);
    answer(&store, &own, NOW);
    let ben = asked(&store, "Ben?", "ben", "ben-home");
    answer(&store, &ben, NOW);
    let old = asked(&store, "Long ago", "ana", ROOM);
    answer(&store, &old, NOW - MAX_AGE_MS - 1);
    let stopped = asked(&store, "Never mind", "ana", ROOM);
    end(&store, &stopped, End::Stopped, NOW);
    asked(&store, "Here, now", "ana", HOME);
    // It never reached a chat, so nobody can say that it was another one.
    let cleo = own_of_cleo(&store, "typed-by-the-user");
    let errand = hand_off(&store, &cleo, "ana", "Count the stock");
    fails_without_a_chat(&store, &errand.id);
    // The row of the user's own turn in a chat the member no longer has.
    let own = store.open_own_turn(target("ana"), "ana-old-home", "typed", 3, NOW);
    assert_eq!(own.unwrap().state, TurnState::Running);
    assert_eq!(news(&store), Elsewhere::default());

    let room = asked(&store, "There", "ana", ROOM);
    answer(&store, &room, NOW);
    assert_eq!(ids(&news(&store).done), [room.id.as_str()]);
    let next_hire = store.elsewhere("ana", 2, HOME, NOW, |_| true).unwrap();
    assert_eq!(next_hire, Elsewhere::default());
}

/// What a group asks never goes to the chat of the member itself.
#[test]
fn a_groups_turn_that_never_reached_a_chat_was_elsewhere() {
    let (store, _dir) = store();
    let entries = store.post(GROUP, "Later", &[], vec![target("ana")], None, NOW);
    let queued = entries.unwrap()[1].id().to_string();
    fails_without_a_chat(&store, &queued);
    let news = news(&store);
    assert_eq!(ids(&news.now), [queued.as_str()]);
    assert_eq!(news.now[0].asked, user("Later"));
    assert!(news.done.is_empty());
}

/// Its message can still be taken back as read by nobody.
#[test]
fn a_turn_that_never_began_does_not_tell_what_was_asked() {
    let (store, _dir) = store();
    let entries = store.post(GROUP, "Later", &[], vec![target("ana")], None, NOW);
    let id = entries.unwrap()[1].id().to_string();
    store.take(&id, NOW).unwrap().unwrap();
    let failed = End::Failed("agent_did_not_start");
    let ended = store.finish(&id, TurnState::Running, failed, NOW);
    assert_eq!(ended.unwrap().unwrap().started_at, None);
    let now = news(&store).now;
    assert_eq!(ids(&now), [id.as_str()]);
    assert_eq!(now[0].asked, AskedBy::Unknown(None));
}

#[test]
fn what_runs_or_failed_within_a_day_goes_on_and_leaves_the_mark() {
    let (store, _dir) = store();
    let failed = |text: &str, at: i64| {
        let turn = asked(&store, text, "ana", ROOM);
        end(&store, &turn, End::Failed("turn_failed"), at);
        turn
    };
    failed("Two days ago", NOW - DAY_MS - 1);
    let tried = failed("Again, please", NOW);
    let again = NewTurn::again(&tried, target("ana"), None);
    let again = store.queue(&again, NOW).unwrap();
    let lately = failed("An hour ago", NOW - DAY_MS / 24);
    assert_eq!(ids(&news(&store).now), [lately.id.as_str()]);

    run(&store, &again.id, ROOM);
    let going_on = news(&store);
    assert_eq!(ids(&going_on.now), [again.id.as_str(), lately.id.as_str()]);
    assert_eq!(going_on.now[0].asked, user("Again, please"));
    assert!(going_on.done.is_empty());
    assert_eq!(going_on.until, None);

    answer(&store, &again, NOW);
    let ended = news(&store);
    assert_eq!(ids(&ended.done), [again.id.as_str()]);
    assert_eq!(ids(&ended.now), [lately.id.as_str()]);
    for _ in 0..=MAX_NOW {
        asked(&store, "More", "ana", ROOM);
    }
    assert_eq!(news(&store).now.len(), MAX_NOW);
}

#[test]
fn a_turn_without_a_place_for_its_agent_does_not_go_on_yet() {
    let (store, _dir) = store();
    let entries = store.post(GROUP, "Go", &[], vec![target("ana")], None, NOW);
    let turn = entries.unwrap()[1].id().to_string();
    store.take(&turn, NOW).unwrap().unwrap();
    assert_eq!(news(&store), Elsewhere::default());
    store.begin(&turn, NOW).unwrap().unwrap();
    assert_eq!(ids(&news(&store).now), [turn.as_str()]);
}

/// While its chat is opened nobody has read the message. The chat may be busy
/// after all, and then the message waits again and can be taken back.
#[test]
fn a_turn_no_chat_has_taken_yet_does_not_tell_what_was_asked() {
    let (store, _dir) = store();
    let entries = store.post(GROUP, "Oops", &[], vec![target("ana")], None, NOW);
    let turn = entries.unwrap()[1].id().to_string();
    store.claim(&turn, NOW).unwrap().unwrap();
    let opens = news(&store).now;
    assert_eq!(ids(&opens), [turn.as_str()]);
    assert_eq!(opens[0].asked, AskedBy::Unknown(None));

    store.accepted(&turn, ROOM).unwrap().unwrap();
    assert_eq!(news(&store).now[0].asked, user("Oops"));
}

#[test]
fn work_says_who_asked_for_it() {
    let (store, _dir) = store();
    // Nobody asks ana, who has ben count.
    let cleo = own_of_cleo(&store, "typed-by-the-user");
    let handed = hand_off(&store, &cleo, "ana", "Count the stock");
    let handed = run(&store, &handed.id, "ana-errand");
    let by_cleo = AskedBy::Teammate {
        name: Some("CLEO".to_string()),
        title: Some("Count the stock".to_string()),
    };
    assert_eq!(news(&store).now[0].asked, by_cleo);

    // Ana asks ben in turn; the turn with his answer is still cleo's work.
    let ben = hand_off(&store, &handed, "ben", "Look in the back room");
    let ben = run(&store, &ben.id, "ben-errand");
    answer(&store, &ben, NOW);
    answer(&store, &handed, NOW);
    let replies = store.queue_replies(&handed, target("ana"), NOW).unwrap();
    let replies = run(&store, &replies.unwrap().id, "ana-errand");
    assert_eq!(news(&store).now[0].asked, by_cleo);
    answer(&store, &replies, NOW);
    let both = news(&store).done;
    assert!(both.iter().all(|did| did.asked == by_cleo));
    assert_eq!(both.len(), 2);

    // What the member had others do, on its own idea and for a routine.
    let until = news(&store).until.unwrap();
    store.set_told(HOME, until).unwrap();
    for (chat_turn, asked) in [
        ("idea-1-self", AskedBy::Nobody),
        ("routine-1", AskedBy::Unknown(None)),
    ] {
        let own = store.open_own_turn(target("ana"), "ana-old-home", chat_turn, 3, NOW);
        let own = own.unwrap();
        let ben = hand_off(&store, &own, "ben", "Look");
        let ben = run(&store, &ben.id, "ben-errand");
        answer(&store, &ben, NOW);
        answer(&store, &own, NOW);
        let replies = store.queue_replies(&own, target("ana"), NOW).unwrap();
        run(&store, &replies.unwrap().id, "ana-old-home");
        assert_eq!(news(&store).now[0].asked, asked, "{chat_turn}");
    }

    // The user asked ben, and ana only reports that the limit was reached.
    let ben = asked(&store, "Is it paid?", "ben", "ben-launch");
    let report = NewTurn {
        cause: Cause::Cap,
        ..NewTurn::on_message(GROUP, &ben.request_id, target("ana"))
    };
    let report = store.queue(&report, NOW).unwrap();
    run(&store, &report.id, ROOM);
    let request = Some("Is it paid?".to_string());
    assert_eq!(news(&store).now[0].asked, AskedBy::Unknown(request));
}

/// It stands for a turn the member began, not for one the user typed.
#[test]
fn an_idea_of_its_own_is_told_with_what_came_of_it() {
    let (store, _dir) = store();
    let begin = |chat_turn: &str| {
        let own = store.open_own_turn(target("ana"), "ana-ideas", chat_turn, 3, NOW);
        own.unwrap()
    };
    let idea = begin("idea-1-self");
    let theirs = begin("idea-1");
    assert_eq!(ids(&news(&store).now), [idea.id.as_str()]);
    // The queue ends it first, without the words.
    end(&store, &idea, End::Done(None), NOW);
    let without = news(&store);
    assert_eq!(without.done[0].text, None);
    answer(&store, &theirs, NOW);
    let told = store.add_text(&idea.id, "The lamp is broken").unwrap();
    assert_eq!(told.unwrap().text.as_deref(), Some("The lamp is broken"));
    let news_after = news(&store);
    let done = news_after.done;
    assert_eq!(ids(&done), [idea.id.as_str()]);
    assert_eq!(done[0].asked, AskedBy::Nobody);
    assert_eq!(done[0].text.as_deref(), Some("The lamp is broken"));
    assert!(
        news_after.until > without.until,
        "the words are news of their own"
    );
    // Words that are there stay.
    assert_eq!(store.add_text(&idea.id, "Else").unwrap(), None);
}

#[test]
fn what_is_kept_back_is_passed_over_once_the_chat_was_told() {
    let (store, _dir) = store();
    let kept = asked(&store, "Between us", "ana", ROOM);
    answer(&store, &kept, NOW);
    asked(&store, "Also between us", "ana", ROOM);
    let news_of = |is_told: bool| store.elsewhere("ana", 1, HOME, NOW, |_| is_told);
    let nothing = news_of(false).unwrap();
    assert!(nothing.done.is_empty() && nothing.now.is_empty());
    let before_a_turn = news_of(true).unwrap();
    assert_eq!(ids(&before_a_turn.done), [kept.id.as_str()]);
    assert_eq!(nothing.until, before_a_turn.until);
    store.set_told(HOME, nothing.until.unwrap()).unwrap();
    let open = news_of(true).unwrap();
    assert!(open.done.is_empty());
    assert_eq!(open.now.len(), 1, "the switch is off again while it runs");
}

#[test]
fn only_the_newest_answers_are_read() {
    let (store, _dir) = store();
    for _ in 0..MAX_QUOTED + 2 {
        let turn = asked(&store, "Go", "ana", ROOM);
        answer(&store, &turn, NOW);
    }
    let done = news(&store).done;
    assert_eq!(done.len(), MAX_QUOTED + 2);
    let read = done.iter().take_while(|did| did.text.is_some());
    assert_eq!(read.count(), MAX_QUOTED);
}

/// The columns of `entry` and `request`, which an older host reads by name.
fn columns(db: &Connection) -> Vec<String> {
    let mut query = db
        .prepare(
            "SELECT t.name || '.' || c.name || ' ' || c.type || ' ' || c.\"notnull\"
             FROM sqlite_master AS t, pragma_table_info(t.name) AS c
             WHERE t.name IN ('entry', 'request', 'room_rev') ORDER BY 1",
        )
        .unwrap();
    let columns = query.query_map([], |row| row.get(0)).unwrap();
    columns.map(Result::unwrap).collect()
}

#[test]
fn a_store_from_before_the_mark_opens_and_an_older_host_reads_it_after() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE_NAME);
    let before = MIGRATIONS
        .iter()
        .position(|sql| sql.contains("CREATE TABLE chat_mark"))
        .unwrap();
    let db = Connection::open(&path).unwrap();
    for sql in &MIGRATIONS[..before] {
        db.execute_batch(sql).unwrap();
    }
    db.pragma_update(None, "user_version", before).unwrap();
    db.execute(
        "INSERT INTO entry (id, rev, posted_rev, kind, group_id, request_id, member_id, member_name,
             hire, cause, state, text, chat_id, created_at, finished_at)
         VALUES ('old', 1, 1, 'turn', 'launch', 'gone', 'ana', 'ANA', 1, 'message', 'done', 'Yes.',
             'ana-launch', ?1, ?1)",
        params![NOW],
    )
    .unwrap();
    let known = columns(&db);
    assert!(known.contains(&"entry.posted_rev INTEGER 0".to_string()));
    drop(db);

    let store = open(&dir);
    let told = news(&store);
    assert_eq!(ids(&told.done), ["old"]);
    assert_eq!(
        told.done[0].asked,
        AskedBy::Unknown(None),
        "its message is gone"
    );
    store.set_told(HOME, told.until.unwrap()).unwrap();
    drop(store);

    // An older host knows these columns and skips the upgrades it lacks. What
    // came later may stay empty, because it writes its rows without it.
    let db = Connection::open(&path).unwrap();
    let now = columns(&db);
    assert!(known.iter().all(|column| now.contains(column)));
    let later: Vec<_> = now
        .iter()
        .filter(|column| !known.contains(*column))
        .collect();
    assert_eq!(
        later,
        [
            // It has a default.
            "entry.answer_due INTEGER 1",
            // It has a default.
            "entry.commands_stopped INTEGER 1",
            // It has a default.
            "entry.did_more INTEGER 1",
            "entry.ends_it INTEGER 1",
            "entry.files_json TEXT 0",
            "entry.follows TEXT 0",
            "entry.looked_json TEXT 0",
            // It has a default.
            "entry.may_pass INTEGER 1",
            // It has a default.
            "entry.new_topic INTEGER 1",
            // It has a default.
            "entry.only_files INTEGER 1",
            // It has a default.
            "entry.quiet INTEGER 1",
            "entry.ran_on_json TEXT 0",
            "entry.reaction TEXT 0",
            "entry.routine_json TEXT 0",
            // It has a default.
            "entry.spoke INTEGER 1",
            "entry.times INTEGER 0",
            "entry.via TEXT 0",
            "entry.waits_for TEXT 0",
            "entry.waits_in_json TEXT 0",
            "entry.work_id TEXT 0",
            // It has a default.
            "entry.worked INTEGER 1",
            "entry.working INTEGER 0",
            "entry.written_at INTEGER 0"
        ]
    );
    drop(db);
    assert!(news(&open(&dir)).done.is_empty(), "the mark is on disk");
}
