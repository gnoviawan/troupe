#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The transcript on disk: paging, revisions, what a member missed, and the
//! changes of a turn's state that may happen once.

use super::prune::MAX_QUIET;
use super::*;
use crate::crew::rooms::model::{End, Waiting, MAX_REPLY_BYTES};

const GROUP: &str = "launch";
const CHAT: &str = "a-chat";

fn store() -> (RoomStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    (store, dir)
}

fn target(member: &str) -> Target {
    Target {
        member_id: member.to_string(),
        name: member.to_uppercase(),
        hire: 1,
    }
}

/// Posts `text` for `members` and answers the message and its turns' ids.
fn post(store: &RoomStore, text: &str, members: &[&str], at: i64) -> Vec<String> {
    let targets = members.iter().map(|id| target(id)).collect();
    store
        .post(GROUP, text, &[], targets, None, at)
        .unwrap()
        .iter()
        .map(|entry| entry.id().to_string())
        .collect()
}

/// Takes the queued turn `id` and gives it to the member's chat.
fn run(store: &RoomStore, id: &str) -> Turn {
    let turn = store.claim(id, 5).unwrap().unwrap();
    store.accepted(id, CHAT).unwrap().unwrap();
    turn
}

fn finish(store: &RoomStore, id: &str, end: End) -> Option<Turn> {
    store.finish(id, TurnState::Running, end, 9).unwrap()
}

fn texts(missed: &Missed) -> Vec<&str> {
    let posted = missed.posted.iter();
    posted.map(|posted| posted.text.as_str()).collect()
}

#[test]
fn pages_go_back_from_the_newest_entry() {
    let (store, _dir) = store();
    for text in ["one", "two", "three"] {
        post(&store, text, &[], 1);
    }
    let text_of = |page: &Page| -> Vec<String> {
        page.entries
            .iter()
            .map(|entry| match entry {
                Entry::Message(message) => message.text.clone(),
                Entry::Turn(turn) => turn.id.clone(),
            })
            .collect()
    };
    let newest = store.page(GROUP, None, 2).unwrap();
    assert_eq!(text_of(&newest), ["two", "three"]);
    assert!(newest.has_more);
    let older = store.page(GROUP, Some(newest.entries[0].seq()), 2).unwrap();
    assert_eq!(text_of(&older), ["one"]);
    assert!(!older.has_more);
    assert!(store.page("other", None, 2).unwrap().entries.is_empty());
}

#[test]
fn a_transcript_survives_a_reopen_and_every_change_has_a_newer_rev() {
    let (store, dir) = store();
    let ids = post(&store, "Go", &["ana"], 1);
    let queued = store.turn(&ids[1]).unwrap().unwrap();
    let claimed = run(&store, &ids[1]);
    assert!(claimed.rev > queued.rev);
    let done = finish(&store, &ids[1], End::Done(Some("Done.".to_string()))).unwrap();
    assert!(done.rev > claimed.rev);
    drop(store);

    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let kept = store.turn(&ids[1]).unwrap().unwrap();
    assert_eq!(kept, done);
    assert_eq!(kept.text.as_deref(), Some("Done."));
    assert_eq!(kept.member_name, "ANA");
    assert_eq!((kept.started_at, kept.finished_at), (Some(5), Some(9)));
}

#[test]
fn a_command_sent_again_after_a_reopen_stores_nothing_new() {
    let (store, dir) = store();
    let send = |store: &RoomStore| {
        let targets = vec![target("ana")];
        let sent = store.post(GROUP, "Go", &[], targets, Some("send-1"), 1);
        sent.unwrap()
    };
    let sent = send(&store);
    let first = store.turn(sent[1].id()).unwrap().unwrap();
    store
        .finish(&first.id, TurnState::Queued, End::Stopped, 2)
        .unwrap();
    let again = NewTurn::again(&first, target("ana"), Some("retry-1"));
    let retried = store.queue(&again, 3).unwrap();
    assert_eq!(retried.retry_of.as_ref(), Some(&first.id));
    drop(store);

    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let resent = send(&store);
    assert_eq!(resent.len(), 2);
    assert_eq!(resent[0], sent[0]);
    assert_eq!(resent[1].id(), first.id, "as it is now, without the retry");
    assert_eq!(store.queue(&again, 4).unwrap(), retried);
    let page = store.page(GROUP, None, 10).unwrap();
    assert_eq!(page.entries.len(), 3);
    assert!(store.sent("other", "send-1").unwrap().is_empty());
    assert!(store.sent(GROUP, "retry-1").unwrap().is_empty());
}

#[test]
fn a_taken_turn_has_not_begun_until_there_is_a_place_for_its_agent() {
    let (store, _dir) = store();
    let ids = post(&store, "Go", &["ana"], 1);
    let id = &ids[1];
    assert!(store.begin(id, 2).unwrap().is_none(), "still queued");
    let taken = store.take(id, 3).unwrap().unwrap();
    assert_eq!((taken.state, taken.started_at), (TurnState::Running, None));
    // It may have to go back, so no client is told that anybody works.
    let shown = || {
        let state = |entry: Entry| match entry {
            Entry::Turn(turn) => Some(turn.state),
            Entry::Message(_) => None,
        };
        let page = store.page(GROUP, None, 10).unwrap().entries;
        let sent = store.entries(&ids).unwrap();
        let states = page.into_iter().chain(sent).filter_map(state);
        let running = store.summary(GROUP).unwrap().running;
        (states.collect::<Vec<_>>(), running)
    };
    assert_eq!(shown(), (vec![TurnState::Queued; 2], 0));
    let begun = store.begin(id, 4).unwrap().unwrap();
    assert_eq!(begun.started_at, Some(4));
    assert_eq!(shown(), (vec![TurnState::Running; 2], 1));
    store.requeue(id, Waiting::Busy, 5).unwrap().unwrap();
    let again = store.take(id, 6).unwrap().unwrap();
    assert_eq!(again.started_at, None);
}

#[test]
fn a_turn_that_began_a_new_chat_says_so_unless_it_fails() {
    let (store, _dir) = store();
    let ids = post(&store, "Go", &["ana", "ben"], 1);
    for id in &ids[1..] {
        run(&store, id);
        let told = store.began_new_chat(id).unwrap().unwrap();
        assert_eq!(told.reason.as_deref(), Some(NEW_CHAT));
    }
    let done = finish(&store, &ids[1], End::Done(Some("Here".to_string()))).unwrap();
    assert_eq!(done.reason.as_deref(), Some(NEW_CHAT));
    let failed = finish(&store, &ids[2], End::Failed("turn_failed")).unwrap();
    assert_eq!(failed.reason.as_deref(), Some("turn_failed"));
}

#[test]
fn a_turn_is_taken_once_and_ends_once() {
    let (store, _dir) = store();
    let ids = post(&store, "Go", &["ana"], 1);
    let id = &ids[1];
    assert!(store.claim(id, 2).unwrap().is_some());
    assert!(store.claim(id, 3).unwrap().is_none());
    let waits = store.requeue(id, Waiting::Busy, 6).unwrap().unwrap();
    assert_eq!(waits.state, TurnState::Queued);
    assert_eq!(waits.waiting, Some(Waiting::Busy));
    assert_eq!(waits.started_at, None);
    assert!(store.set_waiting(id, Waiting::Busy).unwrap().is_none());

    assert!(store.claim(id, 4).unwrap().is_some());
    let stopped = finish(&store, id, End::Stopped).unwrap();
    assert_eq!(stopped.waiting, None);
    assert!(finish(&store, id, End::Done(None)).is_none());
    assert!(store.requeue(id, Waiting::Busy, 6).unwrap().is_none());
    assert_eq!(store.turn(id).unwrap().unwrap().state, TurnState::Stopped);
}

#[test]
fn a_long_reply_is_cut_at_a_character() {
    let (store, _dir) = store();
    let ids = post(&store, "Go", &["ana", "ben"], 1);
    run(&store, &ids[1]);
    run(&store, &ids[2]);
    let long = format!("a{}", "é".repeat(MAX_REPLY_BYTES));
    let cut_off = finish(&store, &ids[1], End::Done(Some(long))).unwrap();
    assert!(cut_off.truncated);
    assert_eq!(cut_off.text.unwrap().len(), MAX_REPLY_BYTES - 1);
    let whole = finish(&store, &ids[2], End::Done(Some("Fine".to_string()))).unwrap();
    assert!(!whole.truncated);
}

#[test]
fn a_member_reads_what_it_missed_since_its_last_turn() {
    let (store, _dir) = store();
    post(&store, "Hello all", &[], 1);
    let ana = post(&store, "Ana, draft it", &["ana"], 2).remove(1);
    let turn = run(&store, &ana);
    assert_eq!(
        texts(&store.recent(&turn, CHAT, 20).unwrap()),
        ["Hello all"]
    );
    finish(&store, &ana, End::Done(Some("Here it is".to_string())));

    let ben = post(&store, "Ben, check it", &["ben"], 3).remove(1);
    let turn = run(&store, &ben);
    let missed = store.recent(&turn, CHAT, 20).unwrap();
    assert_eq!(texts(&missed), ["Hello all", "Ana, draft it", "Here it is"]);
    assert_eq!(missed.total, 3);
    assert_eq!(missed.posted[0].member, None);
    assert_eq!(missed.posted[2].member.as_ref().unwrap().name, "ANA");
    let newest = store.recent(&turn, CHAT, 1).unwrap();
    assert_eq!(texts(&newest), ["Here it is"]);
    assert_eq!(newest.total, 3, "it knows that two are left out");
    finish(&store, &ben, End::Done(Some("Looks good".to_string())));

    let ana = post(&store, "Ana, send it", &["ana"], 4).remove(1);
    let later = post(&store, "Then rest", &["ana"], 5).remove(1);
    let turn = run(&store, &ana);
    assert_eq!(
        texts(&store.recent(&turn, CHAT, 20).unwrap()),
        ["Ben, check it", "Looks good"],
        "not its own reply, nor a message it answers next"
    );
    finish(&store, &ana, End::Stopped);
    let turn = run(&store, &later);
    assert_eq!(store.recent(&turn, CHAT, 20).unwrap(), Missed::default());
}

/// The member did all of it, but in a chat that this one took the place of.
#[test]
fn a_new_chat_gets_what_its_member_had_and_said_in_the_old_one() {
    let (store, _dir) = store();
    let first = post(&store, "Draft it", &["ana", "ben"], 1);
    run(&store, &first[1]);
    run(&store, &first[2]);
    finish(&store, &first[2], End::Done(Some("Looks good".to_string())));
    finish(&store, &first[1], End::Done(Some("Here it is".to_string())));
    let again = post(&store, "Send it", &["ana"], 2).remove(1);
    let turn = run(&store, &again);
    let missed = store.recent(&turn, CHAT, 20).unwrap();
    assert_eq!(texts(&missed), ["Looks good"]);

    let missed = store.recent(&turn, "new-chat", 20).unwrap();
    assert_eq!(texts(&missed), ["Draft it", "Looks good", "Here it is"]);
    assert_eq!(missed.total, 3);
    let own: Vec<bool> = missed.posted.iter().map(|posted| posted.is_own).collect();
    assert_eq!(own, [false, false, true]);

    let once_more = store.turn(&first[1]).unwrap().unwrap();
    let once_more = NewTurn::again(&once_more, target("ana"), None);
    let once_more = run(&store, &store.queue(&once_more, 4).unwrap().id);
    let answer = |chat| store.also_asked(&once_more, chat).unwrap()[0].answer;
    assert_eq!(answer(CHAT), Some(Read::Before));
    assert_eq!(answer("new-chat"), Some(Read::NotYet));
}

/// Turns queue, so an answer may be there when the next member starts.
#[test]
fn who_else_was_asked_is_worked_out_when_a_turn_starts() {
    let (store, _dir) = store();
    let ids = post(&store, "Go", &["ana", "ben", "cleo"], 1);
    let asked = |turn: &Turn| -> Vec<(String, Option<Read>)> {
        let asked = store.also_asked(turn, CHAT).unwrap();
        asked.into_iter().map(|a| (a.name, a.answer)).collect()
    };
    let named = |name: &str, answer| (name.to_string(), answer);
    let ana = run(&store, &ids[1]);
    assert_eq!(asked(&ana), [named("BEN", None), named("CLEO", None)]);

    let ben = run(&store, &ids[2]);
    finish(&store, &ids[1], End::Done(Some("Here".to_string())));
    assert_eq!(
        asked(&ben),
        [named("ANA", None), named("CLEO", None)],
        "it came after ben started"
    );
    let cleo = run(&store, &ids[3]);
    let ana_answered = named("ANA", Some(Read::NotYet));
    assert_eq!(asked(&cleo), [ana_answered.clone(), named("BEN", None)]);
    assert_eq!(store.also_asked(&cleo, CHAT).unwrap()[0].turn, ids[1]);

    finish(&store, &ids[2], End::Failed("turn_failed"));
    finish(&store, &ids[3], End::Failed("turn_failed"));
    let again = NewTurn::again(&cleo, target("cleo"), None);
    let again = store.queue(&again, 3).unwrap();
    let again = run(&store, &again.id);
    assert_eq!(
        asked(&again),
        [named("ANA", Some(Read::Before))],
        "read in the first try, and ben never answered"
    );
}

#[test]
fn a_try_is_known_by_the_chat_that_took_it() {
    let (store, _dir) = store();
    let first = post(&store, "Go", &["ana"], 1).remove(1);
    let first = store.claim(&first, 2).unwrap().unwrap();
    assert_eq!(store.tried_in(&first).unwrap(), None);
    finish(&store, &first.id, End::Failed("turn_failed"));
    let retry = |tried: &Turn| {
        let again = NewTurn::again(tried, target("ana"), None);
        store.queue(&again, 3).unwrap()
    };
    let second = retry(&first);
    assert_eq!(store.tried_in(&second).unwrap(), None, "no chat took it");
    run(&store, &second.id);
    finish(&store, &second.id, End::Failed("turn_failed"));
    let third = retry(&second);
    assert_eq!(store.tried_in(&third).unwrap().as_deref(), Some("a-chat"));
    store
        .finish(&third.id, TurnState::Queued, End::Failed("turn_failed"), 4)
        .unwrap();
    let fourth = retry(&third);
    assert_eq!(store.tried_in(&fourth).unwrap().as_deref(), Some("a-chat"));
}

#[test]
fn a_stop_reaches_every_turn_below_and_no_other() {
    let (store, _dir) = store();
    let top = post(&store, "Go", &["ana", "ben"], 1);
    let below = |from: &str| {
        let turn = NewTurn {
            cause: Cause::Handoff,
            from_turn_id: Some(from.to_string()),
            ..NewTurn::on_message(GROUP, &top[0], target("cleo"))
        };
        store.queue(&turn, 2).unwrap().id
    };
    let child = below(&top[1]);
    let grandchild = below(&child);
    let ids = |scope| -> Vec<String> {
        let turns = store.open_turns(scope).unwrap();
        turns.into_iter().map(|turn| turn.id).collect()
    };
    assert_eq!(
        ids(Scope::Turn(&top[1])),
        [top[1].clone(), child.clone(), grandchild]
    );
    assert_eq!(ids(Scope::Request(&top[0])).len(), 4);
    store
        .finish(&child, TurnState::Queued, End::Stopped, 3)
        .unwrap();
    assert_eq!(ids(Scope::Group(GROUP)).len(), 3);
    assert!(store.has_request(&top[0]).unwrap());
    assert!(!store.has_request("nothing").unwrap());
}

#[test]
fn a_summary_shows_the_newest_post_and_who_works() {
    let (store, _dir) = store();
    assert_eq!(store.summary(GROUP).unwrap(), Summary::default());
    let ids = post(&store, "Go", &["ana", "ben"], 1);
    run(&store, &ids[1]);
    let summary = store.summary(GROUP).unwrap();
    assert_eq!(summary.running, 1);
    assert_eq!(summary.last.unwrap().text, "Go");
    finish(&store, &ids[1], End::Done(Some("Ready".to_string())));
    run(&store, &ids[2]);
    finish(&store, &ids[2], End::Done(None));
    let summary = store.summary(GROUP).unwrap();
    assert_eq!(summary.running, 0);
    let last = summary.last.unwrap();
    assert_eq!((last.text.as_str(), last.at), ("Ready", 9));
}

/// Stores `count` old messages nobody answers.
fn fill(store: &RoomStore, count: i64) {
    store
        .db
        .lock()
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO entry (id, rev, kind, group_id, request_id, text, created_at)
             SELECT 'old-' || i, 0, 'message', ?2, 'old-' || i, 'old', 1 FROM n",
            params![count, GROUP],
        )
        .unwrap();
}

#[test]
fn a_message_is_kept_as_long_as_one_of_its_turns() {
    let (store, _dir) = store();
    let ids = post(&store, "Try this", &["ana", "ben"], 1);
    for id in &ids[1..] {
        run(&store, id);
        finish(&store, id, End::Failed("turn_failed"));
    }
    fill(&store, MAX_ENTRIES - 3);

    // Two entries over the cap: the message and its first turn are the oldest.
    post(&store, "New", &["ana"], 2);
    assert!(store.turn(&ids[1]).unwrap().is_none());
    assert!(store.turn(&ids[2]).unwrap().is_some());
    let text = store.message_text(&ids[0]).unwrap();
    assert_eq!(text.as_deref(), Some("Try this"), "for a retry");

    post(&store, "Newer", &[], 3);
    assert!(store.entries(&ids).unwrap().is_empty());
}

/// Adds `count` turns whose member passed on `message`.
fn pass_on(store: &RoomStore, message: &str, count: i64) {
    let sql = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
         INSERT INTO entry (id, rev, kind, group_id, request_id, member_id, member_name, hire,
             cause, state, may_pass, quiet, created_at)
         SELECT ?3 || '-' || i, 0, 'turn', ?2, ?3, 'ana', 'ANA', 1,
             'message', 'done', 1, 1, 1 FROM n";
    let db = store.db.lock();
    db.execute(sql, params![count, GROUP, message]).unwrap();
}

/// People see it on the message.
#[test]
fn a_reaction_stays_when_the_quiet_turns_around_it_go() {
    let (store, _dir) = store();
    fill(&store, 9);
    pass_on(&store, "old-9", MAX_QUIET + 5);
    let react = "UPDATE entry SET reaction = '👍' WHERE id = 'old-9-1'";
    store.db.lock().execute(react, []).unwrap();
    post(&store, "New", &[], 2);
    assert!(store.turn("old-9-1").unwrap().is_some());
    assert!(store.turn("old-9-5").unwrap().is_none());
    assert!(store.turn("old-9-6").unwrap().is_some());
}

/// Nobody sees a quiet turn, so it takes no room from what people wrote.
#[test]
fn quiet_turns_push_no_message_out() {
    let (store, _dir) = store();
    let first = post(&store, "First", &[], 1);
    fill(&store, MAX_ENTRIES - 2);
    pass_on(&store, "old-9", MAX_QUIET + 5);
    pass_on(&store, "old-1", 1);
    let count = |which: &str| -> i64 {
        let sql = format!("SELECT COUNT(*) FROM entry WHERE {which}");
        store
            .db
            .lock()
            .query_row(&sql, [], |row| row.get(0))
            .unwrap()
    };

    post(&store, "New", &[], 2);
    assert_eq!(count("NOT quiet"), MAX_ENTRIES);
    assert_eq!(store.entries(&first).unwrap().len(), 1, "no message goes");
    assert_eq!(count("quiet"), MAX_QUIET, "the oldest of them go");

    post(&store, "Newer", &[], 3);
    post(&store, "Newest", &[], 4);
    assert_eq!(count("NOT quiet"), MAX_ENTRIES);
    assert!(store.entries(&first).unwrap().is_empty());
    assert_eq!(count("request_id = 'old-1'"), 0, "its quiet turn goes too");
    assert_eq!(count("quiet"), MAX_QUIET - 1);
}

#[test]
fn a_full_transcript_drops_its_oldest_finished_entries() {
    let (store, _dir) = store();
    let open = post(&store, "Still open", &["ana"], 1);
    let held = MAX_ENTRIES;
    fill(&store, held);
    let new = post(&store, "New", &[], 2);

    let count = |sql: &str| -> i64 {
        store
            .db
            .lock()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(count("SELECT COUNT(*) FROM entry"), held);
    assert_eq!(count("SELECT COUNT(*) FROM entry WHERE id = 'old-1'"), 0);
    let kept = [open, new].concat();
    assert_eq!(store.entries(&kept).unwrap().len(), 3);
}
