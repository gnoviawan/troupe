use serde_json::{Value, json};

use super::*;

fn turn(id: &str, seq: i64, over: Value) -> Value {
    let mut value = json!({
        "kind": "turn", "id": id, "seq": seq, "rev": seq, "groupId": "shop-team", "requestId": "m1",
        "memberId": "nina", "memberName": "Nina", "fromTurnId": null, "fromMemberId": null, "fromMemberName": null,
        "cause": "message", "hop": 0, "hopCap": 0, "title": null, "ask": null, "text": null, "truncated": false,
        "state": "running", "waiting": null, "reason": null, "question": null, "canContinue": false, "retryOf": null,
        "chatId": "crew-nina", "chatTurnId": format!("crew-{id}"), "fromChatTurnId": null,
        "createdAt": 1000 + seq, "startedAt": 1000 + seq, "finishedAt": null,
    });
    for (key, new) in over.as_object().expect("fields") {
        value[key] = new.clone();
    }
    value
}

fn handoff(id: &str, seq: i64, from: &str, asker: &str, to: &str, over: Value) -> Value {
    let mut value = turn(id, seq, json!({
        "cause": "handoff", "fromTurnId": from, "fromMemberId": asker.to_lowercase(), "fromMemberName": asker,
        "memberId": to.to_lowercase(), "memberName": to, "hop": 1, "hopCap": 3, "title": format!("{to} works"),
    }));
    for (key, new) in over.as_object().expect("fields") {
        value[key] = new.clone();
    }
    value
}

fn message(id: &str, seq: i64) -> Value {
    json!({"kind": "message", "id": id, "seq": seq, "rev": seq, "groupId": "shop-team", "at": 1000 + seq, "text": "Hi", "mentions": []})
}

fn room(entries: &[Value]) -> Room {
    let mut room = Room::default();
    room.newest(&json!({"groupId": "shop-team", "entries": entries, "hasMore": false}));
    room
}

fn ids(turns: &[&Turn]) -> String {
    turns.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(",")
}

/// Something of the turn waits for the person, if `is`.
fn shows(is: bool) -> Known {
    Known { shows: is, needs: is, ..Known::default() }
}

/// "m:id", "t:id", "c:cap", and "w:ids" and "s:ids" of rows that stand for several, in reading order.
fn shown(reading: &Reading<'_>) -> Vec<String> {
    reading
        .items
        .iter()
        .map(|item| match item {
            Item::Message(m) => format!("m:{}", m.id),
            Item::Turn(t) => format!("t:{}", t.id),
            Item::Chain { cap, .. } => format!("c:{}", cap.id),
            Item::AtWork(turns) => format!("w:{}", ids(turns)),
            Item::Stopped(turns) => format!("s:{}", ids(turns)),
        })
        .collect()
}

fn plan(reading: &Reading<'_>, id: &str) -> Vec<String> {
    reading.plan(id).map(|t| t.id.clone()).collect()
}

fn simple(room: &Room) -> Reading<'_> {
    room.read(false, &BTreeSet::new(), |_| Known::default())
}

#[test]
fn a_newer_copy_wins_and_an_older_one_never_does() {
    let mut room = room(&[message("m1", 1), turn("t1", 2, json!({"rev": 5}))]);
    room.changed(&json!({"entries": [turn("t1", 2, json!({"rev": 7, "state": "done", "text": "Done"}))]}));
    assert_eq!(room.turn("t1").and_then(Turn::said), Some("Done"));
    // The send's own reply, late.
    room.changed(&json!({"entries": [turn("t1", 2, json!({"rev": 3, "state": "queued"}))]}));
    assert_eq!(room.turn("t1").map(|t| t.state), Some(TurnState::Done));
}

#[test]
fn an_older_page_joins_before_what_is_here() {
    let mut room = Room::default();
    room.newest(&json!({"entries": [message("m3", 30), message("m4", 40)], "hasMore": true}));
    assert_eq!(room.oldest_seq(), Some(30));
    room.older(&json!({"entries": [message("m1", 10), message("m2", 20)], "hasMore": false}));
    assert!(!room.has_more);
    assert_eq!(shown(&simple(&room)), ["m:m1", "m:m2", "m:m3", "m:m4"]);
    // A reconnect sends the newest page again: what joins it stays.
    room.newest(&json!({"entries": [message("m2", 20), message("m3", 30), message("m4", 40)], "hasMore": true}));
    assert_eq!(shown(&simple(&room)).len(), 4);
    assert!(!room.has_more, "the first page is here already");
}

#[test]
fn an_old_turn_that_changes_does_not_hide_the_page_it_is_from() {
    let messages = |from: i64, to: i64| (from..=to).map(|n| message(&format!("m{n}"), n)).collect::<Vec<_>>();
    let mut room = Room::default();
    room.newest(&json!({"entries": messages(51, 100), "hasMore": true}));
    room.changed(&json!({"entries": [turn("t5", 5, json!({"rev": 101, "state": "done", "text": "Done at last"}))]}));
    assert_eq!(room.oldest_seq(), Some(51), "entries 6 to 50 are still to be read");
    // The same after a reconnect, whose newest page joins what is here.
    room.newest(&json!({"entries": messages(60, 109), "hasMore": true}));
    assert_eq!(room.oldest_seq(), Some(51));
    let mut older = messages(1, 50);
    older[4] = turn("t5", 5, json!({"rev": 101, "state": "done", "text": "Done at last"}));
    room.older(&json!({"entries": older, "hasMore": false}));
    assert_eq!((room.oldest_seq(), room.has_more), (Some(1), false));
    assert_eq!(shown(&simple(&room)).len(), 109, "each entry once, none skipped");
}

#[test]
fn a_page_that_does_not_join_starts_over() {
    let mut room = room(&[message("m1", 1), message("m2", 2)]);
    room.newest(&json!({"entries": [message("m8", 80)], "hasMore": true}));
    assert_eq!(shown(&simple(&room)), ["m:m8"]);
    assert!(room.has_more);
    assert_eq!(room.oldest_seq(), Some(80));
}

#[test]
fn older_work_that_was_still_running_is_read_again() {
    let mut room = room(&[turn("t1", 1, json!({})), message("m2", 2)]);
    room.newest(&json!({"entries": [message("m2", 2)], "hasMore": true}));
    assert_eq!(shown(&simple(&room)), ["m:m2"], "it may have ended meanwhile");
    assert!(room.has_more);
}

fn done(rev: i64, at: i64, text: &str) -> Value {
    json!({"rev": rev, "state": "done", "text": text, "finishedAt": at})
}

/// B, who began later, is done first, and A answers under B.
#[test]
fn answers_stand_in_the_order_in_which_they_were_sent() {
    let mut room = room(&[message("m1", 1), turn("a", 2, json!({})), turn("b", 3, json!({}))]);
    assert_eq!(shown(&simple(&room)), ["m:m1", "w:a,b"]);
    room.changed(&json!({"entries": [turn("b", 3, done(10, 5000, "B"))]}));
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:b", "w:a"], "who works is under it");
    room.changed(&json!({"entries": [{"kind": "message", "id": "m2", "seq": 4, "rev": 11, "at": 6000, "text": "Thanks"}]}));
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:b", "m:m2", "w:a"]);
    room.changed(&json!({"entries": [turn("a", 2, done(12, 7000, "A"))]}));
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:b", "m:m2", "t:a"], "the last one to answer is last");
}

#[test]
fn who_writes_stands_over_who_works_and_what_is_sent_over_who_writes() {
    let words = |turn: &str| json!({"entries": [], "live": [{"turnId": turn, "from": 0, "text": "So"}]});
    let mut room = room(&[message("m1", 1), turn("a", 2, json!({})), turn("b", 3, json!({})), turn("c", 4, json!({}))]);
    room.changed(&words("c"));
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:c", "w:a,b"]);
    room.changed(&words("a"));
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:c", "t:a", "w:b"], "who began to write first keeps the place");
    assert_eq!(room.last_answer().map(|turn| turn.id.as_str()), Some("a"));
    room.changed(&json!({"entries": [turn("a", 2, done(10, 5000, "A"))]}));
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:a", "t:c", "w:b"]);
    assert_eq!(room.last_answer().map(|turn| turn.id.as_str()), Some("c"));
}

/// A writes, uses a tool, and C begins meanwhile: what A writes then comes under C.
#[test]
fn who_writes_again_after_a_tool_stands_under_who_began_meanwhile() {
    let words = |turn: &str, text: &str| json!({"entries": [], "live": [{"turnId": turn, "from": 0, "text": text}]});
    let mut room = room(&[message("m1", 1), turn("a", 2, json!({})), turn("c", 4, json!({}))]);
    for (turn, text) in [("a", "Let me see"), ("a", ""), ("c", "So"), ("a", "I saw it")] {
        room.changed(&words(turn, text));
    }
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:c", "t:a"]);
    assert_eq!(room.last_answer().map(|turn| turn.id.as_str()), Some("a"));
}

/// Who was asked long ago works or answers now, and is on a page that was not read.
#[test]
fn the_newest_page_comes_with_the_older_turns_that_stand_in_it() {
    let messages = |from: i64, to: i64| (from..=to).map(|n| message(&format!("m{n}"), n)).collect::<Vec<_>>();
    let (works, late) = (turn("a", 5, json!({})), turn("b", 6, done(60, 1052, "Late")));
    let page = json!({"entries": messages(51, 53), "hasMore": true, "olderTurns": [works, late]});
    let mut room = Room::default();
    room.newest(&page);
    let talk = ["m:m51", "t:b", "m:m52", "m:m53", "w:a"];
    assert_eq!(shown(&simple(&room)), talk);
    assert_eq!(room.oldest_seq(), Some(51), "entries 1 to 50 are still to be read");

    // What was read stays where it is when the page before it comes, and each is there once.
    let mut older = messages(1, 50);
    (older[4], older[5]) = (works.clone(), late.clone());
    let mut all = room.clone();
    all.older(&json!({"entries": older, "hasMore": false, "olderTurns": []}));
    let all = shown(&simple(&all));
    assert_eq!((all.len(), &all[48..]), (53, &talk.map(str::to_owned)[..]));

    // After a break the host tells of them again, so what was read before is kept.
    room.older(&json!({"entries": messages(49, 50), "hasMore": true, "olderTurns": [works, late]}));
    room.newest(&page);
    assert_eq!(room.oldest_seq(), Some(49));
    assert_eq!(shown(&simple(&room)).len(), 7);
}

/// The card does not go down with each answer of the others: they come under it.
#[test]
fn who_asks_the_person_stays_where_they_asked() {
    let asks = |t: &Turn| Known { shows: t.id == "a", needs: t.id == "a", asked: (t.id == "a").then_some(4000), pauses: false, ends: false };
    let answered = |t: &Turn| Known { needs: false, ..asks(t) };
    let mut room = room(&[message("m1", 1), turn("a", 2, json!({})), turn("b", 3, json!({})), turn("c", 4, done(9, 3000, "C"))]);
    let read = |room: &Room, know: &dyn Fn(&Turn) -> Known| shown(&room.read(false, &BTreeSet::new(), know));
    assert_eq!(read(&room, &asks), ["m:m1", "t:c", "t:a", "w:b"]);
    room.changed(&json!({"entries": [turn("b", 3, done(10, 5000, "B"))]}));
    assert_eq!(read(&room, &asks), ["m:m1", "t:c", "t:a", "t:b"]);
    assert_eq!(read(&room, &answered), ["m:m1", "t:c", "t:a", "t:b", "w:a"], "their answer stays, and they work on");
    room.changed(&json!({"entries": [turn("a", 2, done(12, 7000, "A"))]}));
    assert_eq!(read(&room, &answered), ["m:m1", "t:c", "t:b", "t:a"]);
}

#[test]
fn who_wrote_and_does_something_else_now_is_at_work_again() {
    let mut room = room(&[message("m1", 1), turn("a", 2, json!({}))]);
    room.changed(&json!({"entries": [], "live": [{"turnId": "a", "from": 0, "text": "So"}]}));
    let pauses = room.read(false, &BTreeSet::new(), |_| Known { pauses: true, ..Known::default() });
    assert_eq!(shown(&pauses), ["m:m1", "t:a", "w:a"]);
}

#[test]
fn a_waiting_turn_is_the_last_of_those_who_are_open() {
    let queued = json!({"state": "queued", "waiting": "busy", "startedAt": null});
    let mut room = room(&[turn("t1", 1, queued), turn("t2", 2, json!({})), message("m2", 5)]);
    assert_eq!(shown(&simple(&room)), ["m:m2", "w:t2,t1"]);
    // Taken, while the host looks for a free place for its agent.
    room.changed(&json!({"entries": [turn("t1", 1, json!({"rev": 9, "state": "running", "startedAt": null}))]}));
    assert_eq!(shown(&simple(&room)), ["m:m2", "w:t2,t1"]);
}

/// Of several turns on one message the newest with a reaction counts.
#[test]
fn a_member_has_one_reaction_on_a_message() {
    let on = |id: &str, seq: i64, name: &str, emoji: &str, quiet: bool| {
        turn(id, seq, json!({"memberId": name.to_lowercase(), "memberName": name, "state": "done", "quiet": quiet, "reaction": emoji}))
    };
    let room = room(&[
        message("m1", 1),
        on("t1", 2, "Mia", "\u{1F525}", true),
        on("t2", 3, "Raka", "\u{1F389}", true),
        on("t3", 4, "Bima", "\u{1F44D}", false),
        on("t4", 5, "Mia", "\u{1F44D}", false),
        on("t5", 6, "Leo", "good", false),
    ]);
    let reactions = |message: &str| room.reactions(message).into_iter().map(|one| (one.emoji, one.names.join(","))).collect::<Vec<_>>();
    let expected = [("\u{1F389}", "Raka"), ("\u{1F44D}", "Bima,Mia")].map(|(emoji, names)| (emoji.to_owned(), names.to_owned()));
    assert_eq!(reactions("m1"), expected, "words are no reaction");
    assert!(reactions("m2").is_empty());
}

/// Who is asked by name has to answer, and the emoji is that answer.
#[test]
fn who_was_asked_by_name_and_only_reacted_has_no_empty_answer() {
    let room = room(&[
        message("m1", 1),
        turn("t1", 2, json!({"state": "done", "finishedAt": 1500, "reaction": "👍"})),
        turn("t2", 3, json!({"memberId": "mia", "memberName": "Mia", "state": "done", "finishedAt": 1600, "text": "On it.", "reaction": "🎉"})),
        message("m2", 4),
        turn("t3", 5, json!({"requestId": "m2", "state": "done", "finishedAt": 1700, "reaction": "👍"})),
    ]);
    for detailed in [false, true] {
        assert_eq!(shown(&room.read(detailed, &BTreeSet::new(), |_| Known::default())), ["m:m1", "m:m2", "t:t2"], "{detailed}");
    }
    assert_eq!((room.reactions("m1").len(), room.reactions("m2").len()), (2, 1));
    assert!(room.only_read("m2") && !room.only_read("m1"));
}

/// The host says that they worked, so the row is there without their chat and after a restart too.
#[test]
fn who_reacted_and_then_worked_without_a_word_keeps_the_row() {
    let over = |id: &str, seq: i64, name: &str, more: Value| {
        let mut turn = turn(id, seq, json!({"memberId": name.to_lowercase(), "memberName": name, "state": "done", "finishedAt": 1000 + seq, "reaction": "👍"}));
        turn.as_object_mut().expect("a turn").extend(more.as_object().expect("fields").clone());
        turn
    };
    let room = room(&[
        message("m1", 1),
        over("t1", 2, "Raka", json!({"worked": true})),
        over("t2", 3, "Mia", json!({})),
        over("t3", 4, "Nina", json!({"worked": true, "mayPass": true, "quiet": true})),
    ]);
    for detailed in [false, true] {
        assert_eq!(shown(&room.read(detailed, &BTreeSet::new(), |_| Known::default())), ["m:m1", "t:t1"], "{detailed}");
    }
    assert_eq!(room.reactions("m1")[0].names, ["Raka", "Mia", "Nina"]);
    assert!(!room.only_read("m1"));
}

#[test]
fn a_hand_off_is_a_row_until_it_says_something() {
    let mut room = room(&[
        message("m1", 1),
        turn("t1", 2, json!({"state": "done", "text": "I split it."})),
        handoff("h2", 4, "t1", "Nina", "Raka", json!({"state": "queued", "startedAt": null})),
        handoff("h1", 3, "t1", "Nina", "Bima", json!({})),
        handoff("h3", 5, "t1", "Nina", "Leo", json!({"state": "refused", "reason": "not_in_group", "startedAt": null})),
    ]);
    let reading = simple(&room);
    assert_eq!(shown(&reading), ["m:m1", "t:t1", "w:h1,h2"], "who works for somebody is at work too");
    assert_eq!(plan(&reading, "t1"), ["h1", "h2"], "in the order they were asked, without the refused one");
    assert_eq!(reading.asked("t1").count(), 3);
    let detailed = room.read(true, &BTreeSet::new(), |_| Known::default());
    assert_eq!(shown(&detailed), ["m:m1", "t:t1", "w:h1,h2"]);
    room.changed(&json!({"entries": [handoff("h1", 3, "t1", "Nina", "Bima", json!({"rev": 9, "state": "done", "text": "14 kg"}))]}));
    let reading = simple(&room);
    assert_eq!(shown(&reading), ["m:m1", "t:t1", "t:h1", "w:h2"]);
    assert_eq!(plan(&reading, "t1"), ["h1", "h2"]);
}

#[test]
fn a_hand_off_that_needs_the_user_shows_by_itself() {
    let room = room(&[turn("t1", 2, json!({})), handoff("h1", 3, "t1", "Nina", "Raka", json!({}))]);
    let reading = room.read(false, &BTreeSet::new(), |t| shows(t.id == "h1"));
    assert_eq!(shown(&reading), ["t:h1", "w:t1"]);
    // One whose asker is on an older page has no row to be in.
    let room = self::room(&[handoff("h1", 3, "t1", "Nina", "Raka", json!({}))]);
    assert_eq!(shown(&simple(&room)), ["w:h1"]);
}

#[test]
fn a_replies_turn_with_nothing_to_say_is_not_there() {
    let replies = |over: Value| {
        let mut value = json!({"cause": "replies", "fromTurnId": "t1"});
        for (key, new) in over.as_object().expect("fields") {
            value[key] = new.clone();
        }
        room(&[turn("r1", 6, value)])
    };
    assert!(simple(&replies(json!({"state": "done"}))).items.is_empty());
    assert!(simple(&replies(json!({"state": "done", "text": "  "}))).items.is_empty());
    assert_eq!(shown(&simple(&replies(json!({"state": "done", "text": "All set."})))), ["t:r1"]);
    assert_eq!(shown(&simple(&replies(json!({"state": "failed"})))), ["t:r1"]);
}

#[test]
fn a_retry_takes_the_place_of_what_failed() {
    let failed = handoff("h1", 3, "t1", "Nina", "Raka", json!({"state": "failed", "reason": "turn_failed"}));
    let again = handoff("h2", 4, "t1", "Nina", "Raka", json!({"retryOf": "h1"}));
    let room = room(&[turn("t1", 2, json!({"state": "done", "text": "Split"})), failed, again]);
    assert_eq!(plan(&simple(&room), "t1"), ["h2"]);
    let room = self::room(&[
        turn("t1", 2, json!({"state": "failed", "reason": "turn_failed"})),
        turn("t2", 3, json!({"retryOf": "t1"})),
    ]);
    assert_eq!(shown(&simple(&room)), ["w:t2"]);
}

fn looped() -> Room {
    room(&[
        message("m1", 1),
        turn("t1", 2, json!({"memberId": "mia", "memberName": "Mia", "state": "done", "text": "@Raka the price?"})),
        handoff("h1", 3, "t1", "Mia", "Raka", json!({"hop": 1, "state": "done", "text": "Ask Bima"})),
        handoff("h2", 4, "h1", "Raka", "Bima", json!({"hop": 2, "state": "done", "text": "Ask Raka"})),
        handoff("h3", 5, "h2", "Bima", "Raka", json!({"hop": 3, "state": "stopped"})),
        handoff("h4", 6, "h3", "Raka", "Mia", json!({"hop": 4, "state": "refused", "reason": "hop_cap", "startedAt": null})),
        turn("c1", 7, json!({"cause": "cap", "state": "done", "text": "I stopped them.", "canContinue": true})),
    ])
}

#[test]
fn a_chain_that_hit_the_limit_is_one_line() {
    let room = looped();
    let reading = simple(&room);
    assert_eq!(shown(&reading), ["m:m1", "t:t1", "c:c1", "t:c1"]);
    let Item::Chain { turns, open, .. } = &reading.items[2] else { panic!("the chain") };
    let words: Vec<String> = turns.iter().map(|t| crate::crew_room_words::asked_words(t)).collect();
    assert_eq!(words, ["Mia asked Raka", "Raka asked Bima", "Bima asked Raka"]);
    assert!(!open);
    assert!(plan(&reading, "t1").is_empty(), "the line stands for its row");
    let opened = room.read(false, &BTreeSet::from(["c1".to_owned()]), |_| Known::default());
    assert_eq!(shown(&opened), ["m:m1", "t:t1", "c:c1", "t:h1", "t:h2", "t:c1"]);
    assert_eq!(plan(&opened, "h2"), ["h3"], "the one that never answered is a row again");
    let detailed = room.read(true, &BTreeSet::new(), |_| Known::default());
    assert!(shown(&detailed).iter().all(|item| !item.starts_with("c:")));
}

#[test]
fn asking_again_after_the_replies_is_one_chain_too() {
    let room = room(&[
        turn("t1", 2, json!({"state": "done", "text": "Raka?"})),
        handoff("h1", 3, "t1", "Nina", "Raka", json!({"state": "done", "text": "No idea"})),
        turn("r1", 4, json!({"cause": "replies", "fromTurnId": "t1", "state": "done"})),
        handoff("h2", 5, "r1", "Nina", "Raka", json!({"hop": 2, "state": "done", "text": "Still not"})),
        turn("c1", 9, json!({"cause": "cap"})),
    ]);
    let chain: Vec<&str> = room.chain(room.turn("c1").expect("the cap")).iter().map(|t| t.id.as_str()).collect();
    assert_eq!(chain, ["h1", "h2"]);
}

#[test]
fn a_single_hand_off_is_no_chain_and_a_circle_ends() {
    let room = room(&[
        handoff("h1", 3, "t1", "Nina", "Raka", json!({})),
        turn("c1", 9, json!({"cause": "cap"})),
    ]);
    assert!(room.chain(room.turn("c1").expect("the cap")).is_empty());
    let room = self::room(&[
        handoff("h1", 3, "h2", "Nina", "Raka", json!({})),
        handoff("h2", 4, "h1", "Raka", "Nina", json!({"hop": 2})),
        turn("c1", 9, json!({"cause": "cap"})),
    ]);
    assert_eq!(room.chain(room.turn("c1").expect("the cap")).len(), 2);
}

#[test]
fn values_from_a_newer_host_are_safe() {
    let room = room(&[
        json!({"kind": "poll", "id": "p1", "seq": 1}),
        json!({"kind": "turn"}),
        json!(7),
        turn("t1", 2, json!({"state": "thinking", "cause": "magic", "waiting": "moon", "reason": "odd", "question": {"soon": true}})),
    ]);
    let t = room.turn("t1").expect("the turn");
    assert_eq!((t.state, t.cause, t.waiting), (TurnState::Other, Cause::Other, Some(Waiting::Other)));
    assert_eq!(t.question, None);
    assert_eq!(shown(&simple(&room)), ["t:t1"]);
    assert_eq!(room.turns().count(), 1);
}

#[test]
fn a_question_reads_with_its_choices() {
    let question = json!({
        "questionId": "q1", "agentId": "a1", "text": "Which price?", "multiSelect": false, "allowFreeText": true,
        "options": [{"label": "Rp 116.000", "description": "20% off"}, {"label": "Yes", "value": "y"}],
    });
    let room = room(&[turn("t1", 2, json!({"question": question}))]);
    let question = room.turn("t1").and_then(|t| t.question.as_ref()).expect("the question");
    let answers: Vec<&str> = question.options.iter().map(Choice::answer).collect();
    assert_eq!(answers, ["Rp 116.000", "y"]);
    assert!(question.allow_free_text);
}

#[test]
fn stop_is_for_the_newest_request_that_still_works() {
    let room = room(&[
        turn("t1", 1, json!({"requestId": "m1"})),
        turn("t2", 2, json!({"requestId": "m2", "state": "queued", "startedAt": null})),
        turn("t3", 3, json!({"requestId": "m3", "state": "done"})),
    ]);
    assert_eq!(room.running_request(), Some("m2"));
    assert_eq!(self::room(&[message("m1", 1)]).running_request(), None);
}

#[test]
fn scopes_and_steps_read_back() {
    assert_eq!(scope_group(&scope("shop-team")), Some("shop-team"));
    assert_eq!(scope_group(GROUPS_SCOPE), None);
    let steps = parse_steps(&json!({"steps": [{"id": "a", "title": "Read the sheet", "status": "completed", "startedAt": 5, "finishedAt": 905}, 3]}));
    assert_eq!((steps.len(), steps[0].took_ms(), steps[0].open()), (1, Some(900), false));
    assert!(parse_steps(&json!({})).is_empty());
}

#[test]
fn work_below_a_hand_off_is_open_until_the_whole_chain_ended() {
    let done = json!({"state": "done", "finishedAt": 1100});
    let mut entries = vec![
        message("m1", 1),
        turn("lead", 2, done.clone()),
        handoff("bima", 3, "lead", "Nina", "Bima", done.clone()),
        handoff("raka", 4, "bima", "Bima", "Raka", json!({"hop": 2, "state": "queued"})),
        handoff("mia", 5, "bima", "Bima", "Mia", json!({"hop": 2})),
        handoff("other", 6, "lead", "Nina", "Leo", json!({})),
    ];
    let open = |entries: &[Value], id: &str| {
        room(entries).open_below(id).iter().map(|t| t.id.clone()).collect::<Vec<_>>()
    };
    assert_eq!(open(&entries, "bima"), ["mia", "raka"], "who works comes before who waits");
    assert!(open(&entries, "raka").is_empty());

    // Both answered. Bima reads the replies, and may hand on again from there.
    entries[3] = handoff("raka", 4, "bima", "Bima", "Raka", done.clone());
    entries[4] = handoff("mia", 5, "bima", "Bima", "Mia", done.clone());
    let replies = json!({"cause": "replies", "fromTurnId": "bima", "memberId": "bima", "memberName": "Bima"});
    entries.push(turn("again", 7, replies.clone()));
    assert_eq!(open(&entries, "bima"), ["again"]);
    let mut read = replies;
    read["state"] = json!("done");
    entries[6] = turn("again", 7, read);
    entries.push(handoff("deep", 8, "again", "Bima", "Leo", json!({"hop": 3})));
    assert_eq!(open(&entries, "bima"), ["deep"]);
    entries[7] = handoff("deep", 8, "again", "Bima", "Leo", done);
    assert!(open(&entries, "bima").is_empty());
}

#[test]
fn a_group_turns_post_is_told_from_a_persons_message() {
    assert_eq!(chat_marker("Group · Shop team\n\nCount the beans."), Some(("Shop team", "Count the beans.")));
    assert_eq!(chat_marker("Routine · Shop team\n\nCount the beans."), None);
    assert_eq!(chat_marker("Which Group · is it?"), None);
}

#[test]
fn the_messages_come_oldest_first_and_without_the_answers() {
    let room = room(&[message("m2", 20), turn("t1", 2, json!({})), message("m1", 1)]);
    assert_eq!(room.messages().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["m1", "m2"]);
}

#[test]
fn a_message_is_unread_only_while_everybody_it_goes_to_still_waits() {
    let unread = |entries: &[Value]| room(entries).unread_request().map(|m| m.id.clone());
    let waits = |id: &str, seq: i64| turn(id, seq, json!({"state": "queued", "startedAt": null}));
    assert_eq!(unread(&[message("m1", 1), waits("t1", 2), waits("t2", 3)]).as_deref(), Some("m1"));
    assert_eq!(unread(&[message("m1", 1), waits("t1", 2), turn("t2", 3, json!({}))]), None, "one of them reads it");
    assert_eq!(unread(&[message("m1", 1), turn("t1", 2, json!({"state": "done"}))]), None, "it was answered");
    // The host sends a page, which may begin after the message.
    assert_eq!(unread(&[waits("t1", 2)]), None);
}

#[test]
fn a_message_that_was_taken_back_is_gone_and_stays_gone() {
    let entries = [message("m1", 1), message("m2", 2), turn("t2", 3, json!({"requestId": "m2", "state": "queued"}))];
    let mut room = room(&entries);
    // The turns come along as stopped, for an app that does not know what `removed` is.
    let stopped = turn("t2", 3, json!({"requestId": "m2", "rev": 9, "state": "stopped"}));
    let gone = room.changed(&json!({"entries": [stopped], "removed": ["m2", "t2"]}));
    assert_eq!(gone.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["m2"]);
    assert_eq!(shown(&simple(&room)), ["m:m1"]);
    // The reply to the send comes late, or comes again.
    room.changed(&json!({"entries": entries}));
    assert_eq!(shown(&simple(&room)), ["m:m1"]);
    assert_eq!(room.taken_back("m2"), None, "known already");
}

#[test]
fn the_answer_takes_the_waiting_turns_along() {
    let waits = |id: &str, seq: i64| turn(id, seq, json!({"requestId": "m1", "state": "queued", "startedAt": null}));
    let mut room = room(&[message("m1", 1), waits("t1", 2), waits("t2", 3)]);
    assert_eq!(room.taken_back("m1").map(|m| m.id).as_deref(), Some("m1"));
    assert!(room.is_empty());
}

#[test]
fn what_was_taken_back_while_nobody_told_is_missing_in_the_next_page() {
    let mut room = Room::default();
    room.newest(&json!({"entries": [message("m1", 1), message("m2", 2), message("m3", 3)], "hasMore": false}));
    let gone = room.newest(&json!({"entries": [message("m2", 2), message("m3", 3)], "hasMore": false}));
    assert_eq!(gone.len(), 1, "the first one of all");
    let gone = room.newest(&json!({"entries": [message("m3", 3)], "hasMore": true}));
    assert!(gone.is_empty(), "m2 is on an older page");
    let gone = room.newest(&json!({"entries": [message("m2", 2), message("m4", 4)], "hasMore": true}));
    assert_eq!(gone.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["m3"]);
}

#[test]
fn only_a_host_that_says_so_takes_messages_back() {
    let mut room = Room::default();
    room.newest(&json!({"entries": [], "hasMore": false, "canTakeBack": true}));
    assert!(room.can_take_back);
    // The computer went back to an older version.
    room.newest(&json!({"entries": [], "hasMore": false}));
    assert!(!room.can_take_back);
}

/// A sub-agent reported after the turn had ended.
#[test]
fn what_a_member_asks_after_its_turn_shows_at_the_new_entry() {
    let room = room(&[
        message("m1", 1),
        turn("t1", 2, json!({"state": "done", "text": "My helper looks.", "finishedAt": 1500})),
        turn("t2", 3, json!({"follows": "t1", "chatTurnId": "subagent-wake-1"})),
    ]);
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:t1", "w:t2"]);
    let at = |request: Value| -> Vec<&str> {
        let request = serde_json::from_value(request).expect("a request");
        room.turns().filter(|turn| turn.asked_for(&request)).map(|turn| turn.id.as_str()).collect()
    };
    assert_eq!(at(json!({"requestId": "r", "turnId": "crew-t1"})), ["t1"]);
    assert_eq!(at(json!({"requestId": "r", "turnId": "crew-t1", "entryId": "t2"})), ["t2"]);
    assert_eq!(at(json!({"requestId": "r"})), [""; 0]);

    let failed = |over: Value| {
        let mut over = over;
        over["state"] = json!("failed");
        self::room(&[turn("t1", 1, over)]).turn("t1").is_some_and(Turn::can_retry)
    };
    assert!(failed(json!({})));
    for follows in ["t0", ""] {
        assert!(!failed(json!({"follows": follows})), "nobody asked for it");
    }
}

#[test]
fn a_turn_says_what_it_waits_for() {
    let waits = |what: Value| {
        let room = room(&[turn("t1", 1, json!({"state": "queued", "waiting": "busy", "waitsFor": what}))]);
        room.turn("t1").expect("the turn").waits_for.clone()
    };
    assert_eq!(waits(json!("host")), Some(WaitsFor::Host));
    let shop = CrewPlace::Group { id: "shop".into() };
    assert_eq!(waits(json!({"place": {"kind": "group", "id": "shop"}})), Some(WaitsFor::Place(Some(shop))));
    // Somewhere else, also when a newer host names a place this client does not know.
    for elsewhere in [Value::Null, json!({"kind": "moon"})] {
        assert_eq!(waits(json!({"place": elsewhere})), Some(WaitsFor::Place(None)));
    }
    for newer in [json!("moon"), Value::Null] {
        assert_eq!(waits(newer), None);
    }
    let working = |value: Value| {
        let room = room(&[turn("t1", 1, json!({"state": "queued", "waiting": "busy", "waitsFor": "host", "working": value}))]);
        room.turn("t1").expect("the turn").working
    };
    assert_eq!((working(json!(6)), working(json!("many"))), (Some(6), None));
    let waits = json!({"state": "queued", "waiting": "busy", "waitsFor": {"place": {"kind": "group", "id": "shop"}}});
    let mut apps = waits.clone();
    apps["appsWait"] = json!(true);
    for (turn_fields, apps_wait) in [(waits, false), (apps, true)] {
        let room = room(&[turn("t1", 1, turn_fields)]);
        assert_eq!(room.turn("t1").expect("the turn").apps_wait, apps_wait);
    }
}

#[test]
fn a_picture_alone_has_no_words_of_the_persons() {
    let file = json!({"id": "f1", "name": "label.png", "mimeType": "image/png", "size": 2048});
    let of = |fields: Value| {
        let mut message = message("m1", 1);
        for (key, value) in fields.as_object().expect("fields") {
            message[key] = value.clone();
        }
        let mut room = Room::default();
        room.newest(&json!({"entries": [message], "hasMore": false, "takesFiles": true}));
        room
    };
    let alone = of(json!({"text": "1 picture", "files": [file], "onlyFiles": true}));
    assert!(alone.takes_files);
    let message = alone.message("m1").expect("the message");
    assert_eq!(message.text, "", "the host wrote them, for older clients");
    assert!(message.files[0].is_picture());

    let written = of(json!({"text": "1 picture", "files": [file]}));
    assert_eq!(written.message("m1").expect("the message").text, "1 picture");
    let older = of(json!({"text": "Hi"}));
    assert!(older.message("m1").expect("the message").files.is_empty());

    let mut room = Room::default();
    room.newest(&json!({"entries": []}));
    assert!(!room.takes_files, "an older computer does not say so");
}

#[test]
fn a_message_keeps_where_it_was_written() {
    let from = |id: &str, seq: i64, via: Value| {
        let mut row = message(id, seq);
        row["via"] = via;
        row
    };
    let room = room(&[message("m1", 1), from("m2", 2, json!("telegram")), from("m3", 3, json!({"kind": "telegram"}))]);
    let kept: Vec<Option<&str>> = room.messages().iter().map(|m| m.via.as_deref()).collect();
    assert_eq!(kept, [None, Some("telegram"), None], "a value nobody here can read loses no message");
}

#[test]
fn a_message_says_which_routine_posted_it() {
    let by = |id: &str, seq: i64, routine: Value| {
        let mut row = message(id, seq);
        row["routine"] = routine;
        row
    };
    let rows = [by("a", 1, json!({"id": "plan", "name": "Plan for the week", "runId": "run-1"})), by("b", 2, json!("later"))];
    let room = room(&rows);
    let runs: Vec<Option<&str>> = room.messages().iter().map(|m| m.routine.as_ref().map(|by| by.run_id.as_str())).collect();
    assert_eq!(runs, [Some("run-1"), None], "one this app cannot read hides no message");
}

#[test]
fn a_room_says_where_topics_begin_and_whether_it_takes_one() {
    let begins = |id: &str, seq: i64| {
        let mut message = message(id, seq);
        message["newTopic"] = json!(true);
        message
    };
    let topics = |room: &Room| -> Vec<String> { room.messages().iter().filter(|m| m.new_topic).map(|m| m.id.clone()).collect() };
    let mut room = Room::default();
    room.newest(&json!({"entries": [message("m1", 1), begins("m2", 2), message("m3", 3)], "hasMore": false, "takesNewTopic": true}));
    assert!(room.takes_new_topic);
    assert_eq!(topics(&room), ["m2"]);
    room.changed(&json!({"entries": [begins("m4", 4)]}));
    assert_eq!(topics(&room), ["m2", "m4"]);

    room.newest(&json!({"entries": [message("m1", 1)], "hasMore": false}));
    assert!(!room.takes_new_topic, "an older computer does not say so");
    assert!(topics(&room).is_empty());
}

#[test]
fn a_message_says_when_an_ai_wrote_it() {
    let by = |id: &str, seq: i64, who: Value| {
        let mut message = message(id, seq);
        message["writtenBy"] = who;
        message
    };
    let mut room = Room::default();
    let entries = [message("m1", 1), by("m2", 2, json!("ai")), by("m3", 3, json!({"kind": "program"})), by("m4", 4, Value::Null)];
    room.newest(&json!({"entries": entries, "hasMore": false, "takesWrittenBy": true}));
    assert!(room.takes_written_by);
    let of_ai: Vec<bool> = room.messages().iter().map(|message| message.of_ai()).collect();
    assert_eq!(of_ai, [false, true, true, false], "a writer that this app does not know is not the person");
}

/// Nina, Raka and Mia hear the message.
fn heard(over: [Value; 3]) -> Room {
    let who = [("t1", "Nina"), ("t2", "Raka"), ("t3", "Mia")];
    let turns = who.into_iter().zip(over).enumerate().map(|(n, ((id, name), over))| {
        let mut value = turn(id, 2 + n as i64, json!({"memberId": name.to_lowercase(), "memberName": name, "mayPass": true}));
        for (key, new) in over.as_object().expect("fields") {
            value[key] = new.clone();
        }
        value
    });
    room(&[message("m1", 1)].into_iter().chain(turns).collect::<Vec<_>>())
}

fn quiet(rev: i64) -> Value {
    json!({"rev": rev, "state": "done", "finishedAt": 1900, "quiet": true})
}

#[test]
fn those_who_decide_are_one_row_at_the_end() {
    let mut room = heard([json!({}), json!({}), json!({"state": "queued", "startedAt": null})]);
    assert_eq!(shown(&simple(&room)), ["m:m1", "w:t1,t2,t3"]);
    // A later message does not leave them behind in the middle of the talk.
    room.changed(&json!({"entries": [message("m2", 9)]}));
    assert_eq!(shown(&simple(&room)), ["m:m1", "m:m2", "w:t1,t2,t3"]);
}

#[test]
fn who_begins_to_write_asks_or_needs_something_has_a_row() {
    let mut room = heard([json!({}), json!({}), json!({})]);
    room.changed(&json!({"entries": [], "live": [{"turnId": "t2", "from": 0, "text": "Two"}]}));
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:t2", "w:t1,t3"]);
    let needs = room.read(false, &BTreeSet::new(), |t| shows(t.id == "t3"));
    assert_eq!(shown(&needs), ["m:m1", "t:t3", "t:t2", "w:t1"]);
}

#[test]
fn of_three_who_heard_it_one_answers_and_nothing_else_is_left() {
    let mut room = heard([json!({}), json!({}), json!({})]);
    let answer = turn("t2", 3, json!({"rev": 12, "mayPass": true, "state": "done", "text": "90 bags", "finishedAt": 1800, "saidRev": 12}));
    let pass = |id: &str, seq: i64| {
        let mut value = turn(id, seq, json!({"mayPass": true}));
        for (key, new) in quiet(10 + seq).as_object().expect("fields") {
            value[key] = new.clone();
        }
        value
    };
    room.changed(&json!({"entries": [pass("t1", 2), answer, pass("t3", 4)]}));
    assert_eq!(shown(&simple(&room)), ["m:m1", "t:t2"]);
    assert_eq!(shown(&room.read(true, &BTreeSet::new(), |_| Known::default())), ["m:m1", "t:t2"], "nor in Detailed");
    assert_eq!(room.turns().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["t2"]);
    assert!(room.turn("t1").is_none() && room.running_request().is_none());
}

#[test]
fn a_quiet_turn_never_shows_whatever_is_said_about_it() {
    let room = heard([quiet(9), quiet(9), quiet(9)]);
    assert_eq!(shown(&room.read(true, &BTreeSet::new(), |_| shows(true))), ["m:m1"]);
}

/// The host takes a message back while nobody has read it.
#[test]
fn who_read_a_message_and_said_nothing_has_read_it() {
    let waits = || json!({"state": "queued", "startedAt": null});
    let let_go = || json!({"state": "done", "startedAt": null, "finishedAt": 1900, "quiet": true});
    let unread = |over| heard(over).unread_request().map(|m| m.id.clone());
    assert_eq!(unread([waits(), let_go(), waits()]).as_deref(), Some("m1"));
    assert_eq!(unread([waits(), quiet(9), waits()]), None);
    // Nothing of it comes back with what the host still says of them.
    let mut room = heard([waits(), let_go(), waits()]);
    assert!(room.taken_back("m1").is_some());
    room.changed(&json!({"entries": [turn("t2", 3, json!({"rev": 99, "state": "done", "text": "Late"}))]}));
    assert!(room.is_empty());
}

#[test]
fn those_who_were_stopped_while_they_decided_are_one_row() {
    let stopped = || json!({"state": "stopped", "finishedAt": 1900});
    let room = heard([stopped(), stopped(), json!({"state": "stopped", "finishedAt": 1900, "text": "Half"})]);
    assert_eq!(shown(&simple(&room)), ["m:m1", "s:t1,t2", "t:t3"]);
    assert_eq!(shown(&simple(&heard([stopped(), quiet(9), quiet(9)]))), ["m:m1", "t:t1"], "one alone is a turn");
}
