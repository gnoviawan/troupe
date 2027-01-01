//! What a teammate learned to do: the line under the answer in each kind of chat, what opens under it,
//! Undo and Undo of that, and the sheet of the skill over the talk.

use client::ws::{Command, Output};
use model::crew::CrewPage;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsError, WsWatchName};

use crate::crew::{skill_change as change, skill_followed as followed, skill_invoices as invoices, skills_known as known};
use crate::crew_groups_tests::{live, says, tells, update};
use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::crew_skill_sheet_tests::sheet_open;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const CHAT: &str = "crew-bima";
const LEARNED: &str = "Learned: “Monthly invoices”";
const BACK: &str = "Taken back: “Monthly invoices”";
const LINE: &str = "crew-learned-one-s1";
const ARROW: &str = "crew-learned-one-s1-open";
const UNDO: &str = "crew-learned-undo-s1";
const OPEN: &str = "crew-learned-open-s1";
const ASK: &str = "crew_skill_undo";
const FOLLOWED: &str = "Followed a skill · Monthly invoices";

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    runtime_with(live(scene), size)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

/// Bima's chat, where the turn `u1` changed `fields` of what the scene has.
fn with(fields: Value) -> State {
    let mut s = live(crew::chat_learned_scene);
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &[change("s1", CHAT, "u1", &fields)], &json!({})));
    s
}

fn refuse(rt: &mut Runtime<State>, code: &str, reason: &str) {
    let call = calls(&rt.state, ASK).last().expect("a request on the wire").0;
    let error = WsError { code: code.into(), message: String::new(), details: Some(json!({"reason": reason})) };
    update(rt, |s| s.apply(Output::Reply { call, result: Err(error) }));
}

#[test]
fn what_was_learned_stands_under_its_answer() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::chat_learned_scene, size);
        assert!(says(&rt, LEARNED));
        let (answer, line) = (rect(&rt, "crew-said-a1"), rect(&rt, LINE));
        assert!(answer[1] + answer[3] <= line[1] && line[1] + line[3] <= rect(&rt, "crew-message-turn:u2")[1]);
        for key in [UNDO, ARROW] {
            let press = rect(&rt, key);
            assert!(press[0] + press[2] <= size.0 && (size == DESKTOP || press[3] >= 44.0), "{key} at {size:?}");
        }
    }
    assert!(says(&drawn(crew::code_chat_learned_scene, DESKTOP), LEARNED), "in Code too");
}

#[test]
fn in_a_group_that_keeps_to_itself_the_line_says_where_it_counts() {
    let rt = drawn(crew::group_learned_scene, DESKTOP);
    assert!(says(&rt, "Learned: “Monthly invoices” · only for Shop team"));
}

#[test]
fn the_line_opens_the_steps_and_whose_words_led_to_it() {
    let mut rt = drawn(crew::chat_learned_scene, PHONE);
    assert!(!says(&rt, "Put the total on top."));
    tap(&mut rt, ARROW);
    for words in ["Put the total on top.", "Send nothing on a Sunday.", "Because you wrote: “the total has to be on top”"] {
        assert!(says(&rt, words), "{words}");
    }
    tap(&mut rt, ARROW);
    assert!(!says(&rt, "Put the total on top."));
}

#[test]
fn a_change_says_the_line_and_opens_what_it_was() {
    let rt = drawn(crew::chat_learned_changed_scene, DESKTOP);
    assert!(says(&rt, "Changed “Monthly invoices”: “Put the total on top.”") && says(&rt, "It was “Put the total at the end.”"));
    assert!(says(&rt, "Changed 3 lines of “Monthly invoices”") && says(&rt, "Give each one a number."));
}

#[test]
fn undo_waits_for_the_host_and_can_be_undone() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    tap(&mut rt, UNDO);
    assert_eq!(calls(&rt.state, ASK)[0].1, json!({"changeId": "s1", "undone": true}));
    assert!(says(&rt, LEARNED), "it counts until the host says it does not");
    tap(&mut rt, UNDO);
    assert_eq!(calls(&rt.state, ASK).len(), 1, "one press, one request");

    update(&mut rt, |s| answer(s, ASK, Ok(change("s1", CHAT, "u1", &json!({"rev": 2, "undone": true})))));
    assert!(says(&rt, BACK) && !present(&rt, ARROW));
    tap(&mut rt, UNDO);
    assert_eq!(calls(&rt.state, ASK)[1].1, json!({"changeId": "s1", "undone": false}));
    update(&mut rt, |s| answer(s, ASK, Ok(change("s1", CHAT, "u1", &json!({"rev": 3})))));
    assert!(says(&rt, "Learned again: “Monthly invoices”"));
}

#[test]
fn a_skill_that_is_another_one_since_opens_instead() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    tap(&mut rt, UNDO);
    refuse(&mut rt, "REVISION_CONFLICT", "changedSince");
    assert!(says(&rt, "“Monthly invoices” was changed since.") && !says(&rt, LEARNED) && !present(&rt, UNDO));
    assert!(!says(&rt, "Could not undo it"), "the line says it");
    tap_settled(&mut rt, OPEN);
    assert!(sheet_open(&rt));
}

#[test]
fn an_undo_that_did_not_work_says_why_and_the_line_stays() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    tap(&mut rt, UNDO);
    refuse(&mut rt, "VALIDATION_ERROR", "nameTaken");
    assert!(says(&rt, "Could not undo it") && says(&rt, "Bima already has a skill with this name."));
    assert!(says(&rt, LEARNED));

    // The link went while it was on its way: nobody knows, so it can be pressed again.
    tap(&mut rt, UNDO);
    update(&mut rt, |s| answer(s, ASK, Err((CLOSED, ""))));
    assert!(says(&rt, LEARNED));
    tap(&mut rt, UNDO);
    assert_eq!(calls(&rt.state, ASK).len(), 3);
}

#[test]
fn a_device_that_may_only_look_can_read_it_and_not_undo_it() {
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    update(&mut rt, |s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly));
    assert!(says(&rt, LEARNED) && present(&rt, ARROW) && !present(&rt, UNDO));
}

#[test]
fn what_cannot_be_undone_any_more_has_no_undo() {
    let rt = runtime_with(with(json!({"canUndo": false, "added": [], "because": null})), DESKTOP);
    assert!(says(&rt, LEARNED) && !present(&rt, UNDO) && !present(&rt, ARROW));
    assert!(present(&rt, OPEN), "with nothing to open under it, the skill itself opens");
}

#[test]
fn what_a_person_wrote_or_deleted_has_no_line() {
    let person = json!({"from": {"by": "user", "at": 1, "chatId": CHAT, "turnId": "u1"}});
    for fields in [person, json!({"kind": "deleted"}), json!({"kind": "merged"})] {
        assert!(!present(&runtime_with(with(fields), DESKTOP), LINE));
    }
}

#[test]
fn the_skill_opens_over_the_talk_and_goes_with_it() {
    for (scene, size) in [
        (crew::chat_learned_open_scene as fn(&mut State), DESKTOP),
        (crew::chat_learned_open_scene, PHONE),
        (crew::code_chat_learned_scene, DESKTOP),
        (crew::code_chat_learned_scene, PHONE),
    ] {
        let mut rt = drawn(scene, size);
        tap_settled(&mut rt, OPEN);
        assert!(sheet_open(&rt) && tells(&rt, "Loading the skill"), "at {size:?}");
        assert_eq!(calls(&rt.state, "crew_skill_get")[0].1, json!({"memberId": "bima", "skillId": "invoices"}));
        update(&mut rt, |s| assert!(s.close_crew_sheet(), "Back closes it"));
        assert!(!sheet_open(&rt) && present(&rt, LINE));
    }
    let mut rt = drawn(crew::chat_learned_open_scene, DESKTOP);
    tap_settled(&mut rt, OPEN);
    update(&mut rt, |s| s.open_crew_page(CrewPage::Today));
    assert!(!sheet_open(&rt), "it is not over another page");
}

#[test]
fn a_talk_and_today_watch_the_skills_once() {
    let asks = |s: &State| {
        let of = |c: &&Command| matches!(c, Command::Watch { watch: WsWatchName::Crew, scope } if scope == "skills");
        s.session.sync.sent.iter().filter(of).count()
    };
    let mut rt = drawn(crew::chat_learned_scene, DESKTOP);
    update(&mut rt, |s| {
        s.crew_skills_tick();
        s.crew_skills_tick();
    });
    assert_eq!(asks(&rt.state), 1);

    let mut s = live(crew::simple_scene);
    s.open_crew_page(CrewPage::Settings);
    s.crew_skills_tick();
    assert_eq!(asks(&s), 0, "no other page needs them");
    s.open_crew_page(CrewPage::Today);
    s.crew_skills_tick();
    assert_eq!(asks(&s), 1);
}

fn times(rt: &Runtime<State>, words: &str) -> usize {
    rt.elements().iter().filter(|e| e.text.as_deref() == Some(words) && !e.exiting).count()
}

#[test]
fn a_skill_that_was_followed_is_one_row_of_what_they_did() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::chat_followed_scene, size);
        assert_eq!(times(&rt, FOLLOWED), 1);
        assert!(!tells(&rt, "how to do it") && !tells(&rt, "crew_skill"), "the call itself is no second row");
        assert!(rect(&rt, "crew-step-crew-bima-c1")[1] < rect(&rt, "crew-step-crew-bima-c2")[1], "where it was opened");
        assert!(tells(&rt, "3 steps"));
    }
}

#[test]
fn an_ai_that_names_none_of_its_calls_still_followed_a_skill() {
    let mut rt = drawn(crew::chat_followed_scene, DESKTOP);
    update(&mut rt, |s| {
        s.session.chat.acp.tool_calls.get_mut(CHAT).expect("the calls").retain(|call| call["toolCallId"] != "c1");
        s.session.chat.reader.toggle_tool("crew-steps-crew-bima-skill-u2-invoices");
    });
    assert_eq!(times(&rt, FOLLOWED), 1);
    assert!(tells(&rt, "3 steps"));
}

/// All of a turn that ran while the link was down arrives at once and has one time here. The use has
/// the time of the computer Bima works on.
#[test]
fn a_skill_that_was_followed_stands_between_the_message_and_its_answer() {
    for named in [true, false] {
        let mut s = live(crew::chat_followed_scene);
        let acp = &mut s.session.chat.acp;
        let now = crate::ids::now_ms();
        for (message, seq) in acp.messages.get_mut(CHAT).expect("the chat").iter_mut().zip([1.0, 2.0, 3.0, 7.0]) {
            (message.seq, message.timestamp) = (Some(seq), now);
        }
        let calls = acp.tool_calls.get_mut(CHAT).expect("the calls");
        for (call, seq) in calls.iter_mut().zip([4, 5, 6]) {
            call.insert("seq".into(), json!(seq));
            call.insert("timestamp".into(), json!(now));
        }
        calls.retain(|call| named || call["toolCallId"] != "c1");
        if !named {
            s.session.chat.reader.toggle_tool("crew-steps-crew-bima-skill-u2-invoices");
        }
        let rt = runtime_with(s, DESKTOP);
        let skill = if named { "crew-step-crew-bima-c1" } else { "crew-step-crew-bima-skill-u2-invoices" };
        let places = ["crew-message-turn:u2", skill, "crew-step-crew-bima-c2", "crew-message-a2"].map(|key| rect(&rt, key)[1]);
        assert!(places.is_sorted(), "{places:?}, named: {named}");
        assert_eq!(times(&rt, FOLLOWED), 1);
    }
}

/// The clock of the computer they work on is ahead, so the use of the first turn has a time after
/// everything else that was said.
#[test]
fn a_call_that_opened_no_skill_keeps_its_own_words() {
    let mut rt = drawn(crew::chat_followed_scene, DESKTOP);
    let other = json!({"lastUses": [followed("u1", 1)]});
    update(&mut rt, |s| s.crew_skills_watched(&known(&[invoices(&json!({}))], &[], &other)));
    assert!(says(&rt, "Looked up how to do it"), "the use of another turn is not this one's");
    let places = ["crew-message-a1", "crew-steps-crew-bima-skill-u1-invoices", "crew-message-turn:u2"].map(|key| rect(&rt, key)[1]);
    assert!(places.is_sorted(), "{places:?}");
}

#[test]
fn in_a_group_the_steps_have_it_too() {
    let mut s = live(crew::group_detailed_scene);
    s.crew_skills_watched(&known(&[invoices(&json!({}))], &[], &json!({"lastUses": [followed("crew-t-bima", 1)]})));
    let mut rt = runtime_with(s, (1440.0, 1400.0));
    update(&mut rt, |s| {
        s.crew_ui.rooms.group_mut("shop-team").open_rows.insert("t-bima".to_owned());
    });
    assert!(says(&rt, FOLLOWED));
}

#[test]
fn while_they_write_it_down_the_talk_says_so() {
    let rt = drawn(crew::chat_learning_scene, PHONE);
    assert!(says(&rt, "Bima is writing down how to do it…"));
}

/// The computer says so with the next list, and nobody had to press Undo to hear it.
#[test]
fn a_line_whose_skill_was_changed_later_keeps_what_was_learned_and_has_no_undo() {
    let old = change("s1", CHAT, "u1", &json!({"canUndo": false}));
    let over = |skills: &[Value], newer: Vec<Value>| {
        let mut s = live(crew::chat_learned_scene);
        s.crew_skills_watched(&known(skills, &[vec![old.clone()], newer].concat(), &json!({})));
        runtime_with(s, DESKTOP)
    };
    let told = |newer: Vec<Value>| over(&[invoices(&json!({}))], newer);
    let mut rt = told(vec![change("s2", CHAT, "u2", &json!({"kind": "changed", "rev": 2, "added": ["Give each one a number."]}))]);
    assert!(says(&rt, "Learned: “Monthly invoices” · changed since") && !present(&rt, UNDO));
    assert!(present(&rt, "crew-learned-undo-s2"), "the newest one has it");
    tap(&mut rt, ARROW);
    assert!(says(&rt, "Because you wrote: “the total has to be on top”"));
    assert_eq!(rt.elements().iter().filter(|e| e.key.as_deref() == Some(OPEN)).count(), 1);
    tap_settled(&mut rt, OPEN);
    assert!(sheet_open(&rt));

    let rt = told(vec![change("s2", CHAT, "u2", &json!({"skillId": "numbers", "rev": 2}))]);
    assert!(says(&rt, LEARNED), "a change of another skill is no reason");
    let many = (2..22).map(|rev| change(&format!("s{rev}"), CHAT, "u9", &json!({"kind": "changed", "rev": rev}))).collect();
    assert!(says(&told(many), LEARNED), "nothing so old can be taken back in any case");
    let person = json!({"by": "user", "at": 1});
    let rt = over(&[], vec![change("s2", CHAT, "u2", &json!({"kind": "deleted", "rev": 2, "from": person}))]);
    assert!(says(&rt, LEARNED) && !present(&rt, UNDO) && !present(&rt, OPEN), "it was not changed, it is gone");
}
