#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Hand-offs on disk: the limits, who is told how they ended, and requests
//! that reached a limit and go on.

use super::*;
use crate::crew::rooms::model::{End, TurnState, Waiting, OWN_HOP_CAP};
use crate::crew::rooms::store::{Late, DB_FILE_NAME, MAX_ENTRIES, MIGRATIONS};
use crate::crew::rooms::works::tests::{by_words, new_work, told};

const GROUP: &str = "launch";

fn store() -> (RoomStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    (store, dir)
}

fn open(dir: &tempfile::TempDir) -> RoomStore {
    RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap()
}

fn target(member: &str) -> Target {
    Target {
        member_id: member.to_string(),
        name: member.to_uppercase(),
        hire: 1,
    }
}

fn run(store: &RoomStore, id: &str) -> Turn {
    store.claim(id, 5).unwrap().unwrap();
    store.accepted(id, "a-chat").unwrap().unwrap()
}

/// A turn of `member` that runs on a person's message.
fn asker(store: &RoomStore, member: &str) -> Turn {
    let entries = store.post(GROUP, "Go", &[], vec![target(member)], None, 1);
    run(store, entries.unwrap()[1].id())
}

fn hand_off_at(store: &RoomStore, asker: &Turn, to: &str, now: i64) -> HandedOff {
    let ask = Ask {
        target: target(to),
        title: "Check",
        message: "Please check",
        chat_turn: "crew-1",
        barred: None,
    };
    store.hand_off(asker, ask, 3, now).unwrap()
}

fn hand_off(store: &RoomStore, asker: &Turn, to: &str) -> HandedOff {
    hand_off_at(store, asker, to, 2)
}

/// A hand-off that is not refused.
fn asked(store: &RoomStore, asker: &Turn, to: &str) -> Turn {
    let handed = hand_off(store, asker, to);
    assert_eq!(handed.refused, None);
    handed.turn.unwrap()
}

fn finish(store: &RoomStore, turn: &Turn, end: End) -> Turn {
    let state = store.turn(&turn.id).unwrap().unwrap().state;
    store.finish(&turn.id, state, end, 9).unwrap().unwrap()
}

fn done(store: &RoomStore, turn: &Turn) {
    finish(store, turn, End::Done(Some("Done.".to_string())));
}

fn ids(turns: &[Turn]) -> Vec<&str> {
    turns.iter().map(|turn| turn.id.as_str()).collect()
}

#[test]
fn a_turn_hands_off_five_times_and_a_request_twelve() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    assert_eq!(store.hand_offs_left(&ana, 3).unwrap(), 5);
    let below: Vec<Turn> = (0..5).map(|_| asked(&store, &ana, "ben")).collect();
    let sixth = hand_off(&store, &ana, "ben");
    assert_eq!(sixth.refused, Some(Refused::TurnCap));
    assert!(sixth.dropped.is_empty(), "the request goes on");
    let row = sixth.turn.unwrap();
    assert_eq!(row.state, TurnState::Refused);
    assert_eq!(row.reason.as_deref(), Some("turn_cap"));
    assert_eq!(row.finished_at, Some(2));

    let first = run(&store, &below[0].id);
    for _ in 0..5 {
        asked(&store, &first, "cleo");
    }
    let second = run(&store, &below[1].id);
    assert_eq!(hand_off(&store, &second, "dan").left, 1);
    assert_eq!(hand_off(&store, &second, "dan").left, 0);
    let last = hand_off(&store, &second, "dan");
    assert_eq!(last.refused, Some(Refused::RequestCap));
    assert_eq!(last.dropped.len(), 3 + 5 + 2, "none of them had started");
    assert!(last.dropped.iter().all(|t| t.state == TurnState::Stopped));

    assert!(store.caps_due().unwrap().is_empty(), "three still run");
    for turn in [&ana, &first, &second] {
        done(&store, turn);
    }
    assert!(store.to_tell().unwrap().is_empty(), "the limit is told");
    let due = store.caps_due().unwrap();
    assert_eq!(ids(&due), [&ana.id]);
    let cap = store.queue_cap(&due[0], Some(target("ana")), 10);
    let cap = cap.unwrap().unwrap();
    assert!(cap.can_continue);
    assert_eq!(
        (cap.cause, cap.hop, cap.from_turn_id.as_ref()),
        (Cause::Cap, 2, None)
    );
    assert!(store.caps_due().unwrap().is_empty());
    let twice = store.queue_cap(&due[0], Some(target("ana")), 10);
    assert_eq!(twice.unwrap(), None);
    let cap = run(&store, &cap.id);
    assert_eq!(store.reported_by(&cap).unwrap().len(), 12);
}

#[test]
fn two_calls_at_once_do_not_both_get_the_last_place() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    for _ in 1..TURN_HAND_OFFS {
        asked(&store, &ana, "ben");
    }
    let refused: Vec<Option<Refused>> = std::thread::scope(|scope| {
        let calls: Vec<_> = (0..2)
            .map(|_| scope.spawn(|| hand_off(&store, &ana, "ben").refused))
            .collect();
        calls.into_iter().map(|call| call.join().unwrap()).collect()
    });
    assert!(refused.contains(&None), "{refused:?}");
    assert!(refused.contains(&Some(Refused::TurnCap)), "{refused:?}");
}

#[test]
fn only_so_many_refused_calls_are_kept() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    let ask = || Ask {
        target: target("eve"),
        title: "Check",
        message: "Please check",
        chat_turn: "crew-1",
        barred: Some(Refused::NotInGroup),
    };
    let kept = (0..20)
        .filter(|_| store.hand_off(&ana, ask(), 3, 2).unwrap().turn.is_some())
        .count();
    assert_eq!(kept, KEPT_REFUSALS as usize);
    assert_eq!(store.hand_offs_left(&ana, 3).unwrap(), 5);
}

/// Hands on from turn to turn until that is refused. Answers the last turn's
/// hop.
fn hand_on(store: &RoomStore, first: &Turn) -> u32 {
    let mut at = first.clone();
    loop {
        let handed = hand_off(store, &at, "ben");
        done(store, &at);
        if let Some(refused) = handed.refused {
            assert_eq!(refused, Refused::HopCap);
            return at.hop;
        }
        at = run(store, &handed.turn.unwrap().id);
    }
}

#[test]
fn a_person_lets_the_members_go_on_once_per_limit() {
    let (store, dir) = store();
    let ana = asker(&store, "ana");
    assert_eq!(hand_on(&store, &ana), 3);
    let cap = store.queue_cap(&ana, Some(target("ana")), 10);
    let cap = run(&store, &cap.unwrap().unwrap().id);
    assert_eq!(store.reported_by(&cap).unwrap().len(), 3);
    done(&store, &cap);

    let go_on = |store: &RoomStore, command| {
        store
            .go_on(&cap, target("ana"), 3, Some(command), 11)
            .unwrap()
    };
    let changed = go_on(&store, "go-1").unwrap();
    assert_eq!(changed.len(), 2);
    let more = &changed[0];
    assert_eq!(
        (more.cause, more.hop, more.hop_cap),
        (Cause::Continue, 3, 6)
    );
    assert_eq!(changed[1].id, cap.id);
    assert!(!changed[1].can_continue);
    assert_eq!(changed[1].state, TurnState::Done);
    assert_eq!(go_on(&store, "go-2"), None);

    let more = run(&store, &more.id);
    assert_eq!(hand_on(&store, &more), 6, "three more and no more");
    assert_eq!(ids(&store.caps_due().unwrap()), [&ana.id]);
    drop(store);
    let store = open(&dir);
    let same = store.went_on(&cap.id, "go-1").unwrap().unwrap();
    assert_eq!(same.id, more.id);
    assert_eq!(store.caps_due().unwrap().len(), 1, "a restart keeps it");
}

/// Letting the members go on changes the limit turn, not what it said.
#[test]
fn a_limit_message_is_told_to_the_others_once() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    hand_on(&store, &ana);
    let cap = store.queue_cap(&ana, Some(target("ana")), 10);
    let cap = run(&store, &cap.unwrap().unwrap().id);
    let said = "We reached the limit.";
    finish(&store, &cap, End::Done(Some(said.to_string())));
    let reads = |turn: &Turn| {
        let missed = store.recent(turn, "a-chat", 20).unwrap();
        missed.posted.iter().any(|posted| posted.text == said)
    };

    let dan = asker(&store, "dan");
    assert!(reads(&dan));
    done(&store, &dan);
    let changed = store.go_on(&cap, target("ana"), 3, None, 11);
    let changed = changed.unwrap().unwrap();
    assert_eq!(changed[1].id, cap.id);
    let newest = store.summary(GROUP).unwrap().last.unwrap();
    assert_eq!(newest.text, "Done.", "what dan said after it");
    let dan = asker(&store, "dan");
    assert!(!reads(&dan), "dan read it in the turn before");
}

/// The answers come in a turn of their own, which may be the first of a chat.
#[test]
fn a_new_chat_is_told_which_work_the_answers_are_for() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    let to_ben = asked(&store, &ana, "ben");
    let ben = run(&store, &to_ben.id);
    let to_cleo = asked(&store, &ben, "cleo");
    let cleo = run(&store, &to_cleo.id);
    for turn in [&cleo, &ben] {
        done(&store, turn);
    }
    let answers = |asker: &Turn| {
        let turn = store.queue_replies(asker, target(&asker.member_id), 10);
        run(&store, &turn.unwrap().unwrap().id)
    };
    let goes_on_with = |turn: &Turn, chat| {
        let first = store.goes_on_with(turn, chat).unwrap();
        first.map(|first| first.id)
    };
    let to_tell = answers(&ben);
    assert_eq!(goes_on_with(&to_tell, "a-chat"), None);
    assert_eq!(goes_on_with(&to_tell, "new-chat"), Some(ben.id.clone()));
    assert_eq!(goes_on_with(&ben, "new-chat"), None, "it begins the work");

    done(&store, &to_tell);
    done(&store, &ana);
    let to_tell = answers(&ana);
    assert_eq!(goes_on_with(&to_tell, "new-chat"), Some(ana.id.clone()));
    let has_message = |chat| {
        let missed = store.recent(&to_tell, chat, 20).unwrap();
        missed
            .posted
            .iter()
            .any(|posted| posted.id == ana.request_id)
    };
    assert!(!has_message("new-chat"), "it is told apart from the others");
}

/// The turn about a reached limit follows from no single turn.
#[test]
fn a_new_chat_is_told_which_message_reached_the_limit() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    hand_on(&store, &ana);
    let cap = store.queue_cap(&ana, Some(target("ana")), 10);
    let cap = run(&store, &cap.unwrap().unwrap().id);
    assert_eq!(store.goes_on_with(&cap, "a-chat").unwrap(), None);
    let first = store.goes_on_with(&cap, "new-chat").unwrap();
    assert_eq!(first.map(|first| first.request_id), Some(ana.request_id));
    let missed = store.recent(&cap, "new-chat", 20).unwrap();
    let mut posted = missed.posted.iter();
    assert!(
        posted.all(|posted| posted.id != cap.request_id),
        "it is told apart from the others"
    );
}

/// Its asker waits until the last answer is told, also while the member only
/// sums up what others answered.
#[test]
fn who_waits_for_a_turn_is_who_handed_the_work_over() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    assert_eq!(store.waits_for(&ana).unwrap(), None, "a person asked");
    let to_ben = asked(&store, &ana, "ben");
    let ben = run(&store, &to_ben.id);
    assert_eq!(store.waits_for(&ben).unwrap().as_deref(), Some("ana"));
    let to_cleo = asked(&store, &ben, "cleo");
    let cleo = run(&store, &to_cleo.id);
    assert_eq!(store.waits_for(&cleo).unwrap().as_deref(), Some("ben"));
    done(&store, &ana);
    done(&store, &ben);
    done(&store, &cleo);

    let sums_up = tell(&store, &ben);
    assert_eq!(store.waits_for(&sums_up).unwrap().as_deref(), Some("ana"));
    let sums_up = run(&store, &sums_up.id);
    done(&store, &sums_up);
    let told = tell(&store, &ana);
    run(&store, &told.id);
    assert_eq!(store.waits_for(&told).unwrap(), None);
    assert_eq!(store.waits_for(&sums_up).unwrap(), None, "ana was told");
}

#[test]
fn a_limit_that_was_not_told_yet_can_be_lifted_too() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    hand_on(&store, &ana);
    let cap = store.queue_cap(&ana, Some(target("ana")), 10);
    let cap = cap.unwrap().unwrap();
    let changed = store.go_on(&cap, target("ana"), 3, None, 11);
    let changed = changed.unwrap().unwrap();
    assert_eq!(changed[1].state, TurnState::Stopped);
    // After the five that ended at 9 and later.
    assert_eq!(changed[1].finished_at, Some(14));
    assert!(store.claim(&cap.id, 12).unwrap().is_none());
}

#[test]
fn answers_are_told_once_and_all_together() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    let (ben, cleo) = (asked(&store, &ana, "ben"), asked(&store, &ana, "cleo"));
    done(&store, &ana);
    done(&store, &run(&store, &ben.id));
    assert!(store.to_tell().unwrap().is_empty(), "cleo still works");
    finish(&store, &run(&store, &cleo.id), End::Failed("turn_failed"));
    assert_eq!(ids(&store.to_tell().unwrap()), [&ana.id]);

    let queue = || store.queue_replies(&ana, target("ana"), 10).unwrap();
    let replies = queue().unwrap();
    assert_eq!(replies.cause, Cause::Replies);
    assert_eq!(queue(), None);
    assert!(store.to_tell().unwrap().is_empty());
    let claimed = store.claim(&replies.id, 11).unwrap().unwrap();
    assert_eq!(claimed.hop, 1);
    let reported = store.reported_by(&claimed).unwrap();
    assert_eq!(ids(&reported), [&ben.id, &cleo.id]);

    // The chat was busy after all.
    store
        .requeue(&replies.id, Waiting::Busy, 11)
        .unwrap()
        .unwrap();
    assert!(store.reported_by(&claimed).unwrap().is_empty());
    assert!(store.to_tell().unwrap().is_empty(), "it is still queued");
    let running = run(&store, &replies.id);
    let failed = finish(&store, &running, End::Failed("turn_failed"));
    assert!(store.to_tell().unwrap().is_empty());

    // Trying it again tells the same.
    let again = NewTurn::again(&failed, target("ana"), None);
    let again = store.queue(&again, 12).unwrap();
    let again = run(&store, &again.id);
    assert_eq!(store.reported_by(&again).unwrap().len(), 2);
    done(&store, &again);

    // So does an answer that comes from a second try.
    let retry = NewTurn::again(&cleo, target("cleo"), None);
    let retry = store.queue(&retry, 13).unwrap();
    assert_eq!(store.hand_offs_left(&ana, 3).unwrap(), 3, "not counted");
    done(&store, &run(&store, &retry.id));
    let second = queue().unwrap();
    let second = run(&store, &second.id);
    assert_eq!(ids(&store.reported_by(&second).unwrap()), [&retry.id]);
}

/// Queues the replies turn of the one asker that is due.
fn tell(store: &RoomStore, asker: &Turn) -> Turn {
    assert_eq!(ids(&store.to_tell().unwrap()), [&asker.id]);
    let replies = store.queue_replies(asker, target(&asker.member_id), 10);
    replies.unwrap().unwrap()
}

/// Ana asks Ben, who asks Cleo. The host restarts after every step.
#[test]
fn a_chain_is_told_from_its_end_to_its_start() {
    let done = |text: &str| End::Done(Some(text.to_string()));
    let failed = End::Failed("turn_failed");
    let ends = [
        (done("Four"), done("Four are left"), TurnState::Done),
        (failed.clone(), done("Four are left"), TurnState::Done),
        (End::Stopped, done("Four are left"), TurnState::Done),
        (done("Four"), failed, TurnState::Failed),
        (done("Four"), End::Stopped, TurnState::Stopped),
        (done("Four"), End::Done(None), TurnState::Done),
    ];
    for (cleo_ends, ben_ends, told) in ends {
        let (mut store, dir) = store();
        let restart = |store: &mut RoomStore| *store = open(&dir);
        let ana = asker(&store, "ana");
        let ben = asked(&store, &ana, "ben");
        let ben = run(&store, &ben.id);
        let cleo = asked(&store, &ben, "cleo");
        finish(&store, &ben, done("I asked Cleo"));
        finish(&store, &ana, End::Done(None));
        restart(&mut store);
        assert!(store.to_tell().unwrap().is_empty(), "cleo has not started");
        let cleo = run(&store, &cleo.id);
        assert!(store.to_tell().unwrap().is_empty(), "cleo works");
        finish(&store, &cleo, cleo_ends);

        restart(&mut store);
        let to_ben = tell(&store, &ben);
        restart(&mut store);
        assert!(store.to_tell().unwrap().is_empty(), "ben waits");
        let to_ben = run(&store, &to_ben.id);
        assert_eq!(to_ben.hop, 2);
        assert!(store.to_tell().unwrap().is_empty(), "ben sums up");
        let last = ben_ends.clone();
        finish(&store, &to_ben, ben_ends);

        restart(&mut store);
        let to_ana = tell(&store, &ana);
        let to_ana = run(&store, &to_ana.id);
        assert_eq!(to_ana.hop, 2, "the deepest one below it");
        let reported = store.reported_by(&to_ana).unwrap();
        assert_eq!(ids(&reported), [&ben.id]);
        assert_eq!(reported[0].state, told);
        let text = match last {
            End::Done(Some(text)) => text,
            _ => "I asked Cleo".to_string(),
        };
        assert_eq!(reported[0].text, Some(text));
        finish(&store, &to_ana, End::Done(None));
        assert!(store.to_tell().unwrap().is_empty());
    }
}

#[test]
fn two_members_that_asked_each_other_are_both_told() {
    let (store, _dir) = store();
    let first = asker(&store, "ana");
    let ben = run(&store, &asked(&store, &first, "ben").id);
    let second = asked(&store, &ben, "ana");
    done(&store, &first);
    done(&store, &ben);
    done(&store, &run(&store, &second.id));
    let to_ben = tell(&store, &ben);
    done(&store, &run(&store, &to_ben.id));
    let to_ana = tell(&store, &first);
    done(&store, &run(&store, &to_ana.id));
    assert!(store.to_tell().unwrap().is_empty());
}

#[test]
fn answers_wait_when_their_chain_goes_on_again() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    let ben = run(&store, &asked(&store, &ana, "ben").id);
    done(&store, &ana);
    done(&store, &ben);
    let early = tell(&store, &ana);
    // A sub-agent of Ben reported, and he hands on before Ana starts.
    let cleo = asked(&store, &ben, "cleo");
    let early = store.claim(&early.id, 11).unwrap().unwrap();
    assert_eq!(early.state, TurnState::Stopped, "nothing to tell now");
    done(&store, &run(&store, &cleo.id));
    let to_ben = tell(&store, &ben);
    done(&store, &run(&store, &to_ben.id));
    let to_ana = tell(&store, &ana);
    let to_ana = run(&store, &to_ana.id);
    assert_eq!(ids(&store.reported_by(&to_ana).unwrap()), [&ben.id]);
}

/// Not what the same message asked of others, nor a job of its own that a
/// teammate goes on with there.
#[test]
fn the_turns_of_a_job_are_all_that_it_led_to() {
    let (store, _dir) = store();
    let both = vec![target("ana"), target("ben")];
    let entries = store.post(GROUP, "Go", &[], both, None, 1).unwrap();
    let ana = run(&store, entries[1].id());
    let ben = run(&store, &asked(&store, &ana, "ben").id);
    let cleo = run(&store, &asked(&store, &ben, "cleo").id);
    done(&store, &cleo);
    done(&store, &ben);
    let late = Late {
        group: GROUP,
        member: target("cleo"),
        follows: Some(&cleo),
        chat: "a-chat",
        chat_turn: "subagent-wake-1",
    };
    let late = store.open_late(late, 9).unwrap();
    let round_of_ben = NewTurn {
        work_id: Some("ben-goes-on".to_string()),
        ..NewTurn::after(&ben, target("ben"), 2, 3)
    };
    store.queue(&round_of_ben, 9).unwrap();

    let first = ana.chat_turn_id.clone().unwrap();
    let job = new_work(told("a-chat", &first, by_words()));
    let turns = store.turns_of_job(&job).unwrap();
    assert_eq!(ids(&turns), [&ana.id, &ben.id, &cleo.id, &late.id]);
}

/// More old messages than a group keeps.
fn fill(store: &RoomStore) {
    let sql = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
         INSERT INTO entry (id, rev, kind, group_id, request_id, text, created_at)
         SELECT 'old-' || i, 0, 'message', ?2, 'old-' || i, 'old', 1 FROM n";
    let db = store.db.lock();
    db.execute(sql, params![MAX_ENTRIES, GROUP]).unwrap();
}

#[test]
fn what_is_still_to_be_told_is_not_pruned() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    let ben = run(&store, &asked(&store, &ana, "ben").id);
    let dan = asker(&store, "dan");
    let mut deep = dan.clone();
    deep.hop = 3;
    let refused = hand_off(&store, &deep, "ben").refused;
    assert_eq!(refused, Some(Refused::HopCap));
    for turn in [&ana, &ben, &dan] {
        done(&store, turn);
    }
    fill(&store);

    let post = || store.post(GROUP, "New", &[], vec![], None, 3).unwrap();
    post();
    assert!(store.turn("old-1").unwrap().is_none());
    assert_eq!(ids(&store.caps_due().unwrap()), [&dan.id]);
    let replies = tell(&store, &ana);
    let replies = run(&store, &replies.id);
    assert_eq!(ids(&store.reported_by(&replies).unwrap()), [&ben.id]);

    done(&store, &replies);
    store.queue_cap(&dan, None, 11).unwrap();
    for _ in 0..10 {
        post();
    }
    for told in [&ana, &ben, &dan] {
        assert!(store.turn(&told.id).unwrap().is_none(), "nothing to tell");
    }
}

#[test]
fn a_turn_put_back_after_the_limit_does_not_run() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    let opening = asked(&store, &ana, "ben");
    store.claim(&opening.id, 5).unwrap().unwrap();
    let mut deep = ana.clone();
    deep.hop = 3;
    let refused = hand_off(&store, &deep, "ben").refused;
    assert_eq!(refused, Some(Refused::HopCap));
    assert!(store.is_capped(&ana.request_id).unwrap());
    let ended = store.requeue(&opening.id, Waiting::Busy, 7);
    let ended = ended.unwrap().unwrap();
    assert_eq!(ended.state, TurnState::Stopped);
    assert_eq!((ended.waiting, ended.finished_at), (None, Some(7)));
    done(&store, &ana);
    assert_eq!(store.caps_due().unwrap().len(), 1);
}

#[test]
fn answers_with_nothing_left_to_tell_do_not_run() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    let ben = asked(&store, &ana, "ben");
    done(&store, &ana);
    done(&store, &run(&store, &ben.id));
    let replies = store.queue_replies(&ana, target("ana"), 10);
    let replies = replies.unwrap().unwrap();
    store.tell_nobody(&ana.id).unwrap();
    // Told by hand: the queued turn only takes what nobody was told.
    let claimed = store.claim(&replies.id, 11).unwrap().unwrap();
    assert_eq!(claimed.state, TurnState::Stopped);
    assert_eq!(claimed.finished_at, Some(11));
}

#[test]
fn a_stopped_turn_is_told_nothing_but_its_asker_is() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    let ben = asked(&store, &ana, "ben");
    let ben = run(&store, &ben.id);
    let cleo = asked(&store, &ben, "cleo");
    done(&store, &ana);

    store.forget(Scope::Turn(&ben.id)).unwrap();
    for turn in [&ben, &cleo] {
        finish(&store, turn, End::Stopped);
    }
    assert_eq!(ids(&store.to_tell().unwrap()), [&ana.id]);
    store.forget(Scope::Request(&ana.request_id)).unwrap();
    assert!(store.to_tell().unwrap().is_empty());
}

#[test]
fn a_stopped_request_does_not_tell_its_limit() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    hand_on(&store, &ana);
    assert_eq!(store.caps_due().unwrap().len(), 1);
    store.forget(Scope::Request(&ana.request_id)).unwrap();
    assert!(store.caps_due().unwrap().is_empty());
}

#[test]
fn hand_offs_are_paged_from_the_newest() {
    let (store, _dir) = store();
    let ana = asker(&store, "ana");
    let made: Vec<Turn> = [(1, "ben"), (2, "ben"), (2, "cleo"), (3, "ben")]
        .into_iter()
        .map(|(at, to)| hand_off_at(&store, &ana, to, at).turn.unwrap())
        .collect();
    let page = |member, before, limit| -> Vec<String> {
        let turns = store.hand_offs(member, before, limit).unwrap();
        turns.into_iter().map(|turn| turn.id).collect()
    };
    let id = |at: usize| made[at].id.clone();
    assert_eq!(page(None, None, 1), [id(3)]);
    let newest = page(None, None, 2);
    assert_eq!(newest, [id(3), id(2), id(1)], "both of that time");
    assert_eq!(page(None, Some(2), 2), [id(0)]);
    assert_eq!(page(Some("cleo"), None, 50), [id(2)]);
    assert_eq!(page(Some("ana"), None, 50).len(), 4, "she asked");

    let rev = store.hand_offs_rev().unwrap();
    done(&store, &ana);
    assert_eq!(store.hand_offs_rev().unwrap(), rev);
    run(&store, &made[0].id);
    assert!(store.hand_offs_rev().unwrap() > rev);
}

#[test]
fn a_turn_of_the_members_own_chat_is_kept_while_it_asks() {
    let (store, dir) = store();
    assert_eq!(store.own_turn("ana-chat", "t-1").unwrap(), None);
    let own = store
        .open_own_turn(target("ana"), "ana-chat", "t-1", OWN_HOP_CAP, 4)
        .unwrap();
    assert!(own.is_own());
    assert_eq!(own.request_id, own.id);
    assert_eq!((own.state, own.started_at), (TurnState::Running, Some(4)));
    let ben = asked(&store, &own, "ben");
    assert_eq!((ben.group_id.as_ref(), ben.hop_cap), (None, 3));
    drop(store);

    let store = open(&dir);
    assert_eq!(store.own_turn("ana-chat", "t-1").unwrap(), Some(own));
    assert_eq!(store.own_turn("ben-chat", "t-1").unwrap(), None);
}

/// Stores the message `id` and ben's answer to it without the columns that
/// came after the first schema.
fn write_as_an_older_host(db: &Connection, id: &str, text: &str) {
    db.execute_batch("UPDATE room_rev SET value = value + 2")
        .unwrap();
    db.execute(
        "INSERT INTO entry (id, rev, kind, group_id, request_id, text, created_at)
         SELECT ?1, value - 1, 'message', ?2, ?1, ?3, 1 FROM room_rev",
        params![id, GROUP, text],
    )
    .unwrap();
    db.execute(
        "INSERT INTO entry (id, rev, kind, group_id, request_id, text, created_at,
             member_id, member_name, hire, cause, state, finished_at)
         SELECT ?1 || '-turn', value, 'turn', ?2, ?1, ?3 || ', says ben', 1,
             'ben', 'BEN', 1, 'message', 'done', 2 FROM room_rev",
        params![id, GROUP, text],
    )
    .unwrap();
}

/// The owner goes back to an older host for a day.
#[test]
fn what_an_older_host_wrote_after_the_upgrade_is_told() {
    let (store, dir) = store();
    done(&store, &asker(&store, "ana"));
    drop(store);
    let db = Connection::open(dir.path().join(DB_FILE_NAME)).unwrap();
    write_as_an_older_host(&db, "later", "While away");
    drop(db);

    let store = open(&dir);
    let ana = asker(&store, "ana");
    let missed = store.recent(&ana, "a-chat", 20).unwrap();
    let told: Vec<_> = missed.posted.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(told, ["While away", "While away, says ben"]);
    assert_eq!(missed.total, 2);
}

#[test]
fn a_store_from_before_hand_offs_is_upgraded() {
    let dir = tempfile::tempdir().unwrap();
    let db = Connection::open(dir.path().join(DB_FILE_NAME)).unwrap();
    db.execute_batch(MIGRATIONS[0]).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    write_as_an_older_host(&db, "old", "Hi");
    drop(db);

    let store = open(&dir);
    assert_eq!(store.message_text("old").unwrap().as_deref(), Some("Hi"));
    let ana = asker(&store, "ana");
    let missed = store.recent(&ana, "a-chat", 20).unwrap();
    let told: Vec<_> = missed.posted.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(told, ["Hi", "Hi, says ben"], "nothing from before is lost");
    asked(&store, &ana, "ben");
    assert_eq!(store.delete_group(GROUP).unwrap(), 5);
    let requests: i64 = store
        .db
        .lock()
        .query_row("SELECT COUNT(*) FROM request", [], |row| row.get(0))
        .unwrap();
    assert_eq!(requests, 0);
}

/// Clients put what a group says in this order.
#[test]
fn whatever_ends_a_turn_it_ends_after_all_that_ended_before_it() {
    const LATE: i64 = 50_000;
    let (store, _dir) = store();
    let dan = asker(&store, "dan");
    let ended = store.finish(&dan.id, TurnState::Running, End::Passed, LATE);
    let mut times = vec![ended.unwrap().unwrap().finished_at];

    // A limit drops what waits, and refuses what reached it.
    let ana = asker(&store, "ana");
    let to_ben = asked(&store, &ana, "ben");
    store.claim(&to_ben.id, 5).unwrap().unwrap();
    asked(&store, &ana, "cleo");
    let mut deep = ana.clone();
    deep.hop = 3;
    let handed = hand_off(&store, &deep, "ben");
    times.extend(handed.dropped.iter().map(|turn| turn.finished_at));
    times.push(handed.turn.unwrap().finished_at);
    // What is put back after that does not run.
    let back = store.requeue(&to_ben.id, Waiting::Busy, 7);
    times.push(back.unwrap().unwrap().finished_at);
    times.push(finish(&store, &ana, End::Passed).finished_at);
    // Somebody lifts the limit before it was told.
    let cap = store.queue_cap(&ana, Some(target("ana")), 10);
    let cap = cap.unwrap().unwrap();
    let changed = store.go_on(&cap, target("ana"), 3, None, 11);
    times.push(changed.unwrap().unwrap()[1].finished_at);
    // Answers with nothing left to tell.
    let eve = asker(&store, "eve");
    let ben = asked(&store, &eve, "ben");
    done(&store, &eve);
    done(&store, &run(&store, &ben.id));
    let replies = store.queue_replies(&eve, target("eve"), 10);
    let replies = replies.unwrap().unwrap();
    store.tell_nobody(&eve.id).unwrap();
    times.push(store.claim(&replies.id, 11).unwrap().unwrap().finished_at);

    // The messages to Ana and to Eve have a time of their own between these, and so
    // have the ends of Eve and Ben.
    let expected = [0, 2, 3, 4, 5, 6, 10].map(|after| Some(LATE + after));
    assert_eq!(times, expected);
}
