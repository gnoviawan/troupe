//! Hand-offs outside a group's page: when the list is read, and what a member's own chat, Activity
//! and Today show of it.

use client::ws::Output;
use model::crew::CrewPage;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
/// Tall enough for a whole conversation.
const TALL: (f32, f32) = (1440.0, 1800.0);
const READ: &str = "crew_handoffs";
const STEPS: &str = "crew_turn_steps";

fn scene(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s.session.sync.sent.clear();
    s
}

/// Five members, no groups, and a host that has not said yet whether it has hand-offs.
fn on(page: CrewPage) -> State {
    let mut s = scene(crew::group_empty_rail_scene);
    s.crew.open_page(page);
    s
}

/// What the host says of the groups, with the number of changes to its hand-offs.
fn activity(s: &mut State, rev: Option<i64>) {
    let mut state = json!({"groups": []});
    if let Some(rev) = rev {
        state["handoffsRev"] = json!(rev);
    }
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "groups".into(), state });
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains(words)) && !e.exiting)
}

fn top(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element keyed {key}")).rect[1]
}

fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.settle_all();
    rt.frame(0.1);
}

fn nina() -> CrewPage {
    CrewPage::Member { id: "nina".into() }
}

fn shop() -> CrewPage {
    CrewPage::Group { id: "shop-team".into() }
}

#[test]
fn the_list_is_read_where_it_shows_and_again_when_the_host_says_it_changed() {
    for page in [CrewPage::Today, CrewPage::Activity, nina()] {
        let mut s = on(page.clone());
        s.crew_rooms_tick();
        assert!(calls(&s, READ).is_empty(), "{page:?}: the host has not said that it has any");
        activity(&mut s, Some(1));
        s.crew_rooms_tick();
        s.crew_rooms_tick();
        let sent = calls(&s, READ);
        assert_eq!(sent.len(), 1, "{page:?}");
        assert_eq!(sent[0].1, json!({"limit": 100}));
        answer(&mut s, READ, Ok(json!({"turns": []})));
        activity(&mut s, Some(1));
        s.crew_rooms_tick();
        assert_eq!(calls(&s, READ).len(), 1, "{page:?}: nothing changed");
        activity(&mut s, Some(2));
        s.crew_rooms_tick();
        assert_eq!(calls(&s, READ).len(), 2, "{page:?}");
    }
    let mut s = on(CrewPage::Schedule);
    activity(&mut s, Some(1));
    s.crew_rooms_tick();
    assert!(calls(&s, READ).is_empty(), "Schedule shows none");
}

#[test]
fn a_link_that_begins_asks_for_no_hand_offs() {
    let mut s = on(CrewPage::Activity);
    s.begin();
    assert!(calls(&s, READ).is_empty());
}

#[test]
fn an_older_host_is_not_asked_and_its_pages_stay_as_they_were() {
    for page in [CrewPage::Today, CrewPage::Activity, nina()] {
        let mut s = on(page);
        activity(&mut s, None);
        s.crew_rooms_tick();
        assert!(calls(&s, READ).is_empty());
        activity(&mut s, Some(1));
        s.crew_rooms_tick();
        answer(&mut s, READ, Err(("unsupported", "unknown command")));
        activity(&mut s, Some(2));
        s.crew_rooms_tick();
        assert_eq!(calls(&s, READ).len(), 1, "it was asked once");
        let rt = runtime_with(s, DESKTOP);
        assert!(!present(&rt, "crew-activity-hand-offs-failed") && !present(&rt, "crew-today-done-hand-offs-failed"));
    }
}

#[test]
fn a_full_list_is_read_for_the_member_alone_too() {
    let mut s = on(nina());
    activity(&mut s, Some(1));
    s.crew_rooms_tick();
    let turns: Vec<Value> = (0..100).map(|n| json!({"id": format!("t{n}"), "cause": "handoff", "state": "done", "createdAt": n})).collect();
    answer(&mut s, READ, Ok(json!({"turns": turns})));
    s.crew_rooms_tick();
    assert_eq!(calls(&s, READ)[1].1, json!({"memberId": "nina", "limit": 100}));
}

/// A hundred hand-offs of others, so the list is cut, made one a millisecond from `at` on.
fn others(at: i64) -> Vec<Value> {
    (0..100).map(|n| json!({"id": format!("t{n}"), "cause": "handoff", "state": "done", "createdAt": at + n})).collect()
}

fn read_again(s: &mut State, rev: i64, turns: Vec<Value>) {
    activity(s, Some(rev));
    s.crew_rooms_tick();
    answer(s, READ, Ok(json!({"turns": turns})));
    s.crew_rooms_tick();
}

/// Nina's chat with the three hand-offs of its scene, and what a new list makes of one. Simple says
/// what she did in the group in one line.
fn still_there(turns: Vec<Value>) -> bool {
    let mut s = scene(crew::chat_hand_offs_detailed_scene);
    read_again(&mut s, 2, turns);
    present(&runtime_with(s, TALL), "crew-group-row-t-bima")
}

#[test]
fn a_hand_off_the_host_no_longer_has_leaves_the_chat() {
    assert!(!still_there(Vec::new()), "its group was deleted");
    assert!(!still_there(others(1)), "a list that was cut still has everything made since its oldest one");
    assert!(still_there(others(i64::MAX / 2)), "it says nothing about older ones");
}

#[test]
fn a_new_turn_stays_until_a_list_can_have_it() {
    let retry = json!({
        "kind": "turn", "id": "t-new", "seq": 90, "rev": 90, "memberId": "bima", "memberName": "Bima", "fromMemberId": "nina",
        "fromChatTurnId": "crew-t-nina", "cause": "handoff", "state": "queued", "createdAt": i64::MAX / 2,
    });
    let mut s = scene(crew::chat_hand_offs_scene);
    s.session.status = client::link::Status::Live;
    s.turn_act("member:nina", "t-bima", crew::rooms::Act::Retry);
    answer(&mut s, "crew_turn_retry", Ok(json!({"turn": retry})));
    let there = |s: &State| s.crew_ui.rooms.group("member:nina").expect("her hand-offs").room.turn("t-new").is_some();
    read_again(&mut s, 2, Vec::new());
    assert!(there(&s), "the list was asked for before the turn was made");
    read_again(&mut s, 90, vec![retry]);
    assert!(there(&s));
    read_again(&mut s, 3, Vec::new());
    assert!(!there(&s), "its group was deleted, and the highest number left is lower");
}

/// Nina's chat holds the turn.
fn holds(s: &State, turn: &str) -> bool {
    s.crew_ui.rooms.group("member:nina").expect("her hand-offs").room.turn(turn).is_some()
}

/// The answer to the read number `n` of a test.
fn answer_read(s: &mut State, n: usize, turns: Vec<Value>) {
    let call = calls(s, READ)[n].0;
    s.apply(Output::Reply { call, result: Ok(Some(json!({"turns": turns}))) });
}

fn asked(id: &str, at: i64) -> Value {
    json!({
        "id": id, "rev": 9, "memberId": "bima", "memberName": "Bima", "fromMemberId": "nina", "cause": "handoff", "state": "done",
        "createdAt": at,
    })
}

#[test]
fn an_old_list_of_her_own_does_not_drop_what_was_made_since() {
    let mut s = on(nina());
    read_again(&mut s, 1, others(1_000));
    answer_read(&mut s, 1, Vec::new());
    s.crew_rooms_tick();
    activity(&mut s, Some(2));
    s.crew_rooms_tick();
    answer_read(&mut s, 2, others(1_000).into_iter().skip(1).chain([asked("t-late", 1_200)]).collect());
    s.crew_rooms_tick();
    assert!(holds(&s, "t-late"));
    activity(&mut s, Some(3));
    s.crew_rooms_tick();
    let everyone = calls(&s, READ).iter().rposition(|call| call.1.get("memberId").is_none()).expect("the crew's list");
    answer_read(&mut s, everyone, others(5_000));
    s.crew_rooms_tick();
    assert!(holds(&s, "t-late"), "her list is from before it, and the crew's does not go back that far any more");
}

#[test]
fn of_two_lists_the_one_asked_for_later_knows_more() {
    let mut s = on(nina());
    read_again(&mut s, 1, others(1_000));
    answer_read(&mut s, 1, vec![asked("t-late", 1_200)]);
    s.crew_rooms_tick();
    activity(&mut s, Some(2));
    s.crew_rooms_tick();
    let sent = calls(&s, READ);
    assert!(sent.len() == 4 && sent[2].1.get("memberId").is_none(), "the crew's list, then her own");
    answer_read(&mut s, 3, vec![asked("t-late", 1_200)]);
    s.crew_rooms_tick();
    answer_read(&mut s, 2, others(1_000));
    s.crew_rooms_tick();
    assert!(holds(&s, "t-late"), "the crew's was asked for first and came last");
}

#[test]
fn a_new_turn_of_a_deleted_group_does_not_stay() {
    let mut s = scene(crew::chat_hand_offs_scene);
    s.session.status = client::link::Status::Live;
    s.turn_act("member:nina", "t-bima", crew::rooms::Act::Retry);
    let mut turn = asked("t-new", i64::MAX / 2);
    turn["kind"] = json!("turn");
    turn["groupId"] = json!("shop-team");
    answer(&mut s, "crew_turn_retry", Ok(json!({"turn": turn})));
    assert!(holds(&s, "t-new"));
    read_again(&mut s, 2, Vec::new());
    assert!(!holds(&s, "t-new"), "no list ever had it, and none ever will");
}

#[test]
fn a_deleted_group_has_the_list_read_again() {
    let mut s = on(nina());
    let frame = |s: &mut State, groups: Value| {
        let state = json!({"groups": groups, "handoffsRev": 7});
        s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: "groups".into(), state });
        s.crew_rooms_tick();
    };
    frame(&mut s, json!([{"groupId": "shop-team", "running": 0, "lastAt": 1}]));
    answer(&mut s, READ, Ok(json!({"turns": []})));
    frame(&mut s, json!([{"groupId": "shop-team", "running": 1, "lastAt": 2}, {"groupId": "month-end", "running": 0, "lastAt": 0}]));
    assert_eq!(calls(&s, READ).len(), 1);
    frame(&mut s, json!([{"groupId": "month-end", "running": 0, "lastAt": 0}]));
    assert_eq!(calls(&s, READ).len(), 2, "the number of changes is the same");
}

#[test]
fn a_turn_that_could_not_ask_says_what_to_change() {
    let refused = |member: Option<&str>, group: &str| {
        let mut s = scene(crew::group_failed_scene);
        s.crew.groups.iter_mut().find(|group| group.id == "shop-team").expect("the group").approvals = Some(group.into());
        let raka = s.crew.members.iter_mut().find(|m| m.id == "raka").expect("Raka");
        raka.rest.remove("approvals");
        raka.rest.extend(member.map(|approvals| ("approvals".to_owned(), json!(approvals))));
        let turn = json!({
            "kind": "turn", "id": "t-raka", "seq": 2, "rev": 30, "groupId": "shop-team", "requestId": "m1", "memberId": "raka",
            "memberName": "Raka", "cause": "message", "state": "failed", "reason": "cannot_ask_first", "createdAt": 1,
        });
        let delta = json!({"groupId": "shop-team", "entries": [turn]});
        s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "group:shop-team".into(), delta });
        runtime_with(s, TALL)
    };
    for (member, group, words) in [
        ("ask", "allowAll", "or let Raka act without asking."),
        ("ask", "ask", "or let Raka and Shop team act without asking."),
        ("allowAll", "ask", "or let Shop team act without asking."),
        ("allowAll", "allowAll", "Raka may still have work running for a group that asks. Try again when it is done."),
    ] {
        assert!(says(&refused(Some(member), group), words), "{member}, {group}");
    }
    let unknown = refused(None, "ask");
    assert!(says(&unknown, "couldn't be set to ask you first.") && !says(&unknown, "Give Raka another agent"));
}

#[test]
fn a_reply_that_handed_work_out_has_its_card_under_it() {
    let mut rt = runtime_with(scene(crew::chat_group_gone_scene), TALL);
    let card = top(&rt, "crew-hand-offs-crew-t-nina");
    assert!(top(&rt, "crew-message-a2") < card && card < top(&rt, "crew-hand-off-marker-turn:crew-t-nina-2"));
    for id in ["t-bima", "t-raka", "t-mia"] {
        assert!(present(&rt, &format!("crew-group-asked-{id}")), "{id}");
    }
    assert!(top(&rt, "crew-message-a4") < top(&rt, "crew-hand-offs-invoice"), "work outside a group has one too");
    tap(&mut rt, "crew-group-row-t-invoice");
    assert!(rt.state.crew_ui.rooms.group("member:nina").expect("her hand-offs").open_rows.contains("t-invoice"));
    update(&mut rt, |s| {
        s.crew_rooms_tick();
    });
    let sent = calls(&rt.state, STEPS);
    assert_eq!(sent.len(), 1, "only the row that is open");
    assert_eq!(sent[0].1, json!({"turnId": "t-invoice"}));
}

#[test]
fn detailed_says_who_was_asked_before_the_words_that_came_after() {
    let rt = runtime_with(scene(crew::chat_hand_offs_detailed_scene), TALL);
    assert!(says(&rt, "Asked Bima") && says(&rt, "“Check the Gayo stock”") && says(&rt, "Answered"));
    assert!(!says(&rt, "1 of 3"), "nobody counts them");
    assert!(top(&rt, "crew-hand-offs-t-bima") < top(&rt, "crew-message-a2"));
    assert!(says(&rt, "What does Gayo Wine cost after 20%?"), "the words of the post show too");
}

#[test]
fn a_row_about_a_group_opens_it_while_it_exists() {
    let rows = [
        ("crew-marker-open-turn:crew-t-price", "From Mia · Shop team"),
        ("crew-marker-open-turn:crew-t-nina", "Shop team"),
        ("crew-marker-open-turn:crew-t-nina-2", "Nina got 3 replies · Shop team"),
    ];
    for (key, words) in rows {
        let mut rt = runtime_with(scene(crew::chat_hand_offs_detailed_scene), TALL);
        assert!(says(&rt, words), "{words}");
        tap(&mut rt, key);
        assert_eq!(rt.state.crew.crew_page, shop(), "{key}");
    }
    let mut s = scene(crew::chat_hand_offs_scene);
    s.crew.groups.clear();
    let rt = runtime_with(s, TALL);
    assert!(present(&rt, "crew-hand-off-marker-turn:crew-t-price") && !present(&rt, "crew-marker-open-turn:crew-t-price"));
}

/// What was said in Shop team, in Nina's own chat.
const IN_THE_GROUP: [&str; 6] = [
    "weekend promo",
    "Rp 116.000",
    "I split it three ways",
    "Check the Gayo stock",
    "46 regulars know",
    "From Mia",
];

#[test]
fn what_was_said_in_a_group_is_one_line_in_the_members_own_chat() {
    for size in [TALL, (390.0, 1800.0)] {
        let mut rt = runtime_with(scene(crew::chat_hand_offs_scene), size);
        for words in IN_THE_GROUP {
            assert!(!says(&rt, words), "{words} is in the group already");
        }
        assert!(says(&rt, "Shop team · 3 answers") && says(&rt, "Sat 19 Dec"));
        assert!(!says(&rt, "19 December"), "the line of the day says it");
        assert!(says(&rt, "Did Toko Rasa pay invoice 0412?") && says(&rt, "Bima keeps the books"), "their own talk stays");
        assert!(top(&rt, "crew-group-run-turn:crew-t-price") < top(&rt, "crew-message-turn:invoice"));
        update(&mut rt, |s| s.crew.detailed = true);
        for words in IN_THE_GROUP {
            assert!(says(&rt, words), "Detailed shows {words}");
        }
        update(&mut rt, |s| s.crew.detailed = false);
        tap(&mut rt, "crew-marker-open-turn:crew-t-price");
        assert_eq!(rt.state.crew.crew_page, shop());
    }
}

#[test]
fn what_was_said_in_a_group_that_is_gone_stays_in_full() {
    let rt = runtime_with(scene(crew::chat_group_gone_scene), TALL);
    for words in IN_THE_GROUP {
        assert!(says(&rt, words), "{words} is nowhere else");
    }
    assert!(!says(&rt, "3 answers"));
}

/// One more message in Nina's chat.
fn say(s: &mut State, id: &str, role: &str, words: &str) {
    let list = s.session.chat.acp.messages.get_mut("crew-nina").expect("Nina's chat");
    let at = list.last().map_or(0.0, |last| last.timestamp) + 60_000.0;
    let blocks = json!([{"type": "text", "text": words}]);
    let message = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": at});
    list.push(serde_json::from_value(message).expect("a message"));
}

#[test]
fn a_run_of_group_turns_ends_with_the_next_word_said_here() {
    let mut s = scene(crew::chat_hand_offs_scene);
    say(&mut s, "turn:crew-t-more", "user", "Group · Shop team\n\nAnd the poster?");
    say(&mut s, "turn:claude-limit-1", "user", "Troupe moved this chat to Home because Work reached its limit.");
    say(&mut s, "a5", "agent", "The poster is ready.");
    say(&mut s, "turn:crew-t-end", "user", "Group · Month-end\n\nClose the books.");
    s.session.chat.acp.tool_calls.insert("crew-nina".into(), vec![
        serde_json::from_value(json!({"toolCallId": "books", "title": "Read the ledger", "status": "in_progress", "timestamp": 9e15})).expect("a tool"),
    ]);
    let nina = json!({"id": "crew-nina", "agentId": "assistant", "status": "active", "title": null, "activeTurn": true, "openTurnId": "t"});
    s.session.chat.acp.sessions.insert("crew-nina".into(), serde_json::from_value(nina).expect("a session"));
    let rt = runtime_with(s, TALL);
    assert!(present(&rt, "crew-group-run-turn:crew-t-price") && present(&rt, "crew-group-run-turn:crew-t-more"));
    assert!(says(&rt, "Shop team · 1 answer") && !says(&rt, "2 answers"), "a limit in the middle of a turn does not end it");
    assert!(!says(&rt, "poster") && !says(&rt, "Troupe moved this chat"));
    assert!(present(&rt, "crew-group-run-turn:crew-t-end"), "another group has its own line");
    assert!(!says(&rt, "What I did"), "the steps of a group turn are the group's");
    assert!(says(&rt, "Nina is working in Month-end…"));
}

/// Sets whether Nina's turn runs.
fn working(s: &mut State, on: bool) {
    s.session.chat.acp.sessions.get_mut("crew-nina").expect("a session").active_turn = on;
}

#[test]
fn code_has_one_line_for_what_was_said_in_a_group_too() {
    for size in [TALL, (390.0, 1800.0)] {
        let mut rt = runtime_with(scene(crew::code_chat_group_scene), size);
        for words in IN_THE_GROUP {
            assert!(!says(&rt, words), "{words} is in the group already, at {size:?}");
        }
        assert!(says(&rt, "Shop team · 3 answers · 19 December"), "{size:?}");
        assert!(says(&rt, "Did Toko Rasa pay invoice 0412?") && says(&rt, "Bima keeps the books"), "their own talk stays");
        assert!(top(&rt, "crew-group-run-turn:crew-t-price") < top(&rt, "speaker-a4"), "with its speaker");
        assert_eq!(rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with("speaker-"))).count(), 1);
        tap(&mut rt, "crew-marker-open-turn:crew-t-price");
        assert!(rt.state.code_shows_group("shop-team"), "it opens in Code, at {size:?}");
        assert_eq!(rt.state.crew.mode, model::crew::WorkspaceMode::Code);
    }
}

#[test]
fn code_says_where_a_teammate_works_and_folds_what_comes_in() {
    let mut s = scene(crew::code_chat_group_scene);
    working(&mut s, true);
    let mut rt = runtime_with(s, TALL);
    assert!(!says(&rt, "working in"), "the work is for the person here");
    update(&mut rt, |s| {
        say(s, "turn:crew-t-more", "user", "Group · Shop team\n\nAnd the poster?");
        say(s, "a5", "agent", "The poster is ready.");
    });
    assert!(present(&rt, "crew-group-run-turn:crew-t-price") && present(&rt, "crew-group-run-turn:crew-t-more"));
    assert!(!says(&rt, "poster"));
    assert!(says(&rt, "Nina is working in Shop team…"));
    update(&mut rt, |s| {
        working(s, false);
        s.crew.groups.iter_mut().find(|group| group.id == "shop-team").expect("the group").name = "Shop  team".into();
    });
    assert!(!says(&rt, "is working in"));
    assert!(says(&rt, "Shop  team · 1 answer"), "the line has the name of today");
}

#[test]
fn code_shows_in_full_what_was_said_in_a_group_nobody_can_open() {
    let shown = |rt: &Runtime<State>| {
        for words in ["weekend promo", "Rp 116.000", "I split it three ways", "46 regulars know", "From Mia · Shop team"] {
            assert!(says(rt, words), "{words} is nowhere else");
        }
        assert!(!says(rt, "3 answers"));
    };
    let mut rt = runtime_with(scene(crew::code_chat_group_scene), TALL);
    assert!(says(&rt, "3 answers"));
    // The group goes while the chat is on screen, with no new message in it.
    update(&mut rt, |s| s.crew.groups.retain(|group| group.id != "shop-team"));
    shown(&rt);
}

#[test]
fn a_renamed_group_keeps_what_was_said_in_it() {
    let mut s = scene(crew::chat_hand_offs_scene);
    s.crew.groups.iter_mut().find(|group| group.id == "shop-team").expect("the group").name = "Toko".into();
    let turn = |id: &str| {
        json!({
            "kind": "turn", "id": id, "seq": 1, "rev": 1, "requestId": "m1", "memberId": "nina", "memberName": "Nina",
            "cause": "message", "state": "done", "createdAt": 1,
        })
    };
    let entries = json!([turn("t-price"), turn("t-nina"), turn("t-nina-2")]);
    let state = json!({"groupId": "shop-team", "entries": entries, "hasMore": false});
    s.crew_room_watched("group:shop-team", &state, false);
    let rt = runtime_with(s, TALL);
    assert!(says(&rt, "Toko · 3 answers"), "the turns say which group it was");
}

#[test]
fn a_limit_outside_a_group_can_be_lifted_in_the_chat() {
    let mut s = scene(crew::chat_hand_offs_scene);
    activity(&mut s, Some(2));
    s.crew_rooms_tick();
    let cap = json!({
        "id": "t-cap", "seq": 9, "rev": 9, "requestId": "t-invoice", "cause": "cap", "state": "done", "canContinue": true,
        "memberId": "nina", "memberName": "Nina", "chatId": "crew-nina", "chatTurnId": "invoice", "createdAt": 1,
    });
    answer(&mut s, READ, Ok(json!({"turns": [cap]})));
    s.crew_rooms_tick();
    let mut rt = runtime_with(s, TALL);
    assert!(says(&rt, "They asked each other 3 times and stopped.") && says(&rt, "Let them try 3 more times"));
    tap(&mut rt, "crew-group-continue-t-cap");
    assert_eq!(calls(&rt.state, "crew_turn_continue")[0].1, json!({"turnId": "t-cap"}));
}

#[test]
fn activity_lists_hand_offs_limits_and_failures() {
    let mut rt = runtime_with(scene(crew::activity_hand_offs_scene), TALL);
    for words in [
        "Nina handed 3 jobs to Bima, Raka and Mia",
        "Shop team · Weekend promo",
        "Nina stopped the back and forth in Shop team after 3 jobs",
        "“The supplier's price list” didn't finish",
    ] {
        assert!(says(&rt, words), "{words}");
    }
    tap(&mut rt, "crew-activity-filter/3");
    assert!(present(&rt, "crew-activity-t-stock-failed") && !present(&rt, "crew-activity-t-bima"));
    tap(&mut rt, "crew-activity-filter/0");
    tap(&mut rt, "crew-activity-open-t-bima");
    assert_eq!(rt.state.crew.crew_page, shop());
}

#[test]
fn done_today_has_a_request_once_all_its_hand_offs_are_done() {
    let mut s = scene(crew::activity_hand_offs_scene);
    s.crew.open_page(CrewPage::Today);
    let mut rt = runtime_with(s, TALL);
    assert!(present(&rt, "crew-today-done-t-bima") && says(&rt, "Nina handed 3 jobs to Bima, Raka and Mia"));
    assert!(!present(&rt, "crew-today-done-t-stock"), "that one failed");
    tap(&mut rt, "crew-today-done-t-bima");
    assert_eq!(rt.state.crew.crew_page, shop());
}

#[test]
fn done_today_tells_the_same_work_in_a_group_and_in_the_own_chat_apart() {
    let at = crate::ids::now_ms() as i64;
    let counted = |id: &str, group: Option<&str>| {
        let mut turn = asked(id, at);
        turn["title"] = json!("Count the beans");
        turn["finishedAt"] = json!(at);
        turn["groupId"] = json!(group);
        turn
    };
    let page = |turns: Vec<Value>| {
        let mut s = scene(crew::activity_hand_offs_scene);
        read_again(&mut s, 2, turns);
        s.crew.open_page(CrewPage::Today);
        runtime_with(s, TALL)
    };
    let rt = page(vec![counted("own", None), counted("one", Some("shop-team")), counted("two", Some("shop-team"))]);
    assert!(present(&rt, "crew-today-done-own") && says(&rt, "Shop team · 2 times"));
    let rt = page(vec![counted("one", Some("shop-team")), counted("two", Some("shop-team"))]);
    assert!(says(&rt, "2 times") && !says(&rt, "Shop team · 2 times"), "one line needs no place");
}

#[test]
fn a_question_asked_after_the_turn_was_done_shows_at_that_turn() {
    let mut s = scene(crew::group_failed_scene);
    let done = |id: &str, seq: i64, at: i64| {
        json!({
            "kind": "turn", "id": id, "seq": seq, "rev": seq + 20, "requestId": "m1", "memberId": "raka", "memberName": "Raka",
            "cause": "message", "state": "done", "text": "Counting.", "chatId": "crew-raka", "createdAt": at, "startedAt": at, "finishedAt": at,
        })
    };
    let delta = json!({"groupId": "shop-team", "entries": [done("t-raka", 2, 5), done("t-raka-2", 9, 9)]});
    s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "group:shop-team".into(), delta });
    s.rail.live.activity.replace(json!({"sessions": {"crew-raka": {"needsYou": true}}})).expect("activity");
    let rt = runtime_with(s, TALL);
    assert!(present(&rt, "crew-group-open-chat-t-raka-2") && says(&rt, "Raka's chat needs you"));
    assert!(!present(&rt, "crew-group-open-chat-t-raka"), "the chat has one place that waits: its last turn");
}

#[test]
fn a_question_the_host_cut_says_where_the_rest_is() {
    let mut s = scene(crew::group_empty_scene);
    let asks = json!({"questionId": "q9", "agentId": "assistant", "text": "Which price", "options": [], "truncated": true});
    let turn = json!({
        "kind": "turn", "id": "t-raka", "seq": 2, "rev": 2, "requestId": "m1", "memberId": "raka", "memberName": "Raka",
        "cause": "message", "state": "running", "chatId": "crew-raka", "createdAt": 1, "startedAt": 1, "question": asks,
    });
    let delta = json!({"groupId": "shop-team", "entries": [turn]});
    s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "group:shop-team".into(), delta });
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Some of this question is only in Raka's chat.") && present(&rt, "crew-group-open-chat-t-raka"));
}

#[test]
fn steps_are_read_again_when_a_turn_that_was_done_went_on() {
    let mut s = scene(crew::group_failed_scene);
    s.crew.detailed = true;
    s.crew_rooms_tick();
    for (call, _, _) in calls(&s, STEPS) {
        s.apply(Output::Reply { call, result: Ok(Some(json!({"steps": []}))) });
    }
    s.session.sync.sent.clear();
    let turn = json!({
        "kind": "turn", "id": "t-raka", "seq": 2, "rev": 30, "requestId": "m1", "memberId": "raka", "memberName": "Raka",
        "cause": "message", "state": "failed", "reason": "host_stopped", "chatId": "crew-raka", "createdAt": 1, "startedAt": 1, "finishedAt": 9,
    });
    let delta = json!({"groupId": "shop-team", "entries": [turn]});
    s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "group:shop-team".into(), delta });
    s.crew_rooms_tick();
    let sent = calls(&s, STEPS);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, json!({"turnId": "t-raka"}));
}

#[test]
fn every_scene_draws_on_a_desktop_and_a_phone() {
    let scenes: [(fn(&mut State), &str); 5] = [
        (crew::chat_hand_offs_scene, "crew-hand-offs-invoice"),
        (crew::chat_group_gone_scene, "crew-hand-offs-crew-t-nina"),
        (crew::chat_hand_offs_detailed_scene, "crew-hand-offs-t-bima"),
        (crew::activity_hand_offs_scene, "crew-activity-t-bima"),
        (crew::code_groups_scene, "crew-rail-group-shop-team"),
    ];
    for (draw, key) in scenes {
        // The rail is in the drawer on a phone.
        for size in [DESKTOP, PHONE].into_iter().take(if key.starts_with("crew-rail") { 1 } else { 2 }) {
            let rt = runtime_with(scene(draw), size);
            assert!(present(&rt, key), "{key} at {size:?}");
        }
    }
}
