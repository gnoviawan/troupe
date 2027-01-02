//! What a person reads in a talk with a teammate and in a group's: who said what and when, what
//! they do now, and what fits on the screen.

use model::acp::types::ChatMessage;
use rune::Runtime;
use serde_json::json;

use crate::crew_rooms_tests::{at_work, draft, open_at_work, rect, room_delta, says, scene, turn, update};
use crate::crew_routines_tests::calls;
use crate::tests::{present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)?.label
}

fn right(rect: [f32; 4]) -> f32 {
    rect[0] + rect[2]
}

#[test]
fn copy_is_an_icon_that_turns_into_a_tick() {
    let clipboard = rune::clipboard::memory();
    let mut rt = runtime_with(scene(crew::simple_scene), DESKTOP);
    rt.use_clipboard(&clipboard);
    assert_eq!(label(&rt, "crew-copy-a2").as_deref(), Some("Copy"));
    tap(&mut rt, "crew-copy-a2");
    let words = "Here is a draft. Would you like me to adjust the tone before you send it?";
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(words));
    assert_eq!(label(&rt, "crew-copy-a2").as_deref(), Some("Copied"));
    assert_eq!(label(&rt, "crew-copy-a").as_deref(), Some("Copy"), "only the one that was pressed");
}

#[test]
fn a_persons_copy_stands_left_of_their_bubble() {
    let rt = runtime_with(scene(crew::simple_scene), DESKTOP);
    let words = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Say sorry")));
    let words = words.expect("their words").rect;
    let copy = rect(&rt, "crew-copy-u2");
    assert!(right(copy) <= words[0], "{copy:?} beside {words:?}");
}

#[test]
fn a_phone_shows_copy_only_under_the_last_answer() {
    let rt = runtime_with(scene(crew::simple_scene), PHONE);
    let copy = rect(&rt, "crew-copy-a2");
    assert!(copy[2] >= 44.0 && copy[3] >= 44.0, "a finger hits it: {copy:?}");
    let (glyph, words) = (copy[0] + (copy[2] - 14.0) / 2.0, rect(&rt, "crew-message-a2"));
    assert!((glyph - words[0]).abs() < 0.5, "it starts where the words do: {glyph} under {words:?}");
    for other in ["crew-copy-u", "crew-copy-a", "crew-copy-u2"] {
        assert!(!present(&rt, other), "{other}");
    }
}

/// A long press has it too, so it gives way to what stands under the answer.
#[test]
fn a_phone_shows_copy_only_under_an_answer_with_nothing_after_it() {
    let asks = runtime_with(scene(crew::approval_chat_scene), PHONE);
    assert!(present(&asks, "crew-approval-perm-mia") && present(&asks, "crew-message-a2") && !present(&asks, "crew-copy-a2"));

    let mut rt = runtime_with(scene(crew::simple_scene), PHONE);
    assert!(present(&rt, "crew-copy-a2"));
    let step = json!({"toolCallId": "later", "title": "Label the draft", "status": "completed", "timestamp": 9.0});
    let step = serde_json::from_value(step).expect("a step");
    update(&mut rt, |s| s.session.chat.acp.tool_calls.get_mut("crew-mia").expect("Mia's steps").push(step));
    assert!(present(&rt, "crew-said-later") && !present(&rt, "crew-copy-a2"));
}

#[test]
fn what_they_did_stands_under_their_name_and_over_their_words() {
    let rt = runtime_with(scene(crew::simple_scene), DESKTOP);
    let (block, steps, words) = (rect(&rt, "crew-said-draft"), rect(&rt, "crew-steps-crew-mia-draft"), rect(&rt, "crew-message-a2"));
    assert!(block[1] < steps[1] && steps[1] < words[1], "{block:?} {steps:?} {words:?}");
    assert!((steps[0] - words[0]).abs() < 1.0, "both start under the name: {steps:?} {words:?}");
    let names = rt.elements().iter().filter(|e| !e.exiting && e.path.contains("crew-said-") && e.text.as_deref() == Some("Mia")).count();
    assert_eq!(names, 2, "one name for each answer, none for the steps");
}

#[test]
fn detailed_says_what_gave_the_newest_answer_and_how_long_a_step_took() {
    for size in [DESKTOP, PHONE] {
        let mut rt = runtime_with(scene(crew::member_detailed_apps_scene), size);
        let runs = |rt: &Runtime<State>| -> Vec<String> {
            let told = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("crew-said-"));
            told.filter(|e| e.text.as_deref().is_some_and(|text| text.contains("Claude Code"))).map(|e| e.path).collect()
        };
        let said = runs(&rt);
        assert!(says(&rt, "· Claude Code · Sonnet 5.5"));
        assert!(said.len() == 1 && said[0].contains("crew-said-orders"), "only the newest answer: {said:?}");
        assert!(says(&rt, "4 s") && says(&rt, "Failed"));

        // Mia got another AI. This chat stays with the one it began with, but nobody can tell which
        // model of it gave this answer.
        update(&mut rt, |s| {
            s.crew_talk_tick(0.0);
            let mia = s.crew.members.iter_mut().find(|m| m.id == "mia").expect("Mia");
            mia.rest.insert("brain".into(), json!({"agentId": "assistant", "model": "large"}));
            s.crew_talk_tick(0.1);
        });
        assert!(runs(&rt).is_empty() && !says(&rt, "large"));
        // The next one is from the AI the chat runs on.
        update(&mut rt, |s| {
            let said = s.session.chat.acp.messages.get_mut("crew-mia").expect("her chat");
            let later = crate::ids::now_ms() + 60_000.0;
            for (id, role, words, at) in [("u3", "user", "Send it.", later), ("a3", "agent", "Sent.", later + 1_000.0)] {
                let row = json!({"id": id, "role": role, "blocks": [{"type": "text", "text": words}], "streaming": false, "timestamp": at});
                said.push(serde_json::from_value(row).expect("a message"));
            }
        });
        assert!(says(&rt, "· Claude Code") && !says(&rt, "large"));
        assert_eq!(runs(&rt).len(), 1);
        update(&mut rt, |s| s.crew.detailed = false);
        assert!(runs(&rt).is_empty(), "Simple has no such words");
    }
}

/// The rows of folded steps are not made, and what they will say is still followed.
#[test]
fn a_step_that_ended_while_it_was_folded_has_its_time_once_it_is_opened() {
    let mut rt = runtime_with(scene(crew::member_doing_scene), DESKTOP);
    assert!(present(&rt, "crew-steps-crew-mia-find") && !present(&rt, "crew-step-crew-mia-find"));
    update(&mut rt, |s| {
        let tools = s.session.chat.acp.tool_calls.get_mut("crew-mia").expect("the steps");
        let find = tools.iter_mut().find(|tool| ui::chat::timeline::tool_id(tool) == "find").expect("the search");
        find.insert("status".into(), json!("completed"));
    });
    tap_settled(&mut rt, "crew-steps-crew-mia-find");
    let mut row = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("crew-step-crew-mia-find"));
    assert!(row.any(|e| e.text.as_deref() == Some("1 min")));
}

#[test]
fn a_teammate_that_works_says_at_what_and_for_how_long() {
    let rt = runtime_with(scene(crew::member_doing_scene), DESKTOP);
    assert!(says(&rt, "Mia is reading Gmail…") && says(&rt, "· 1 min"));
    assert!(!says(&rt, "mcp__") && !says(&rt, "search_messages"));
}

#[test]
fn a_talk_names_its_days_and_where_the_new_begins() {
    let mut s = scene(crew::member_days_scene);
    s.crew_talk_tick(1.0);
    let mut rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Yesterday") && says(&rt, "Today"));
    let (new, answer) = (rect(&rt, "crew-talk-new"), rect(&rt, "crew-message-a2"));
    assert!(rect(&rt, "crew-message-a1")[1] < new[1] && new[1] < answer[1], "{new:?}");
    // Somebody who answers has read it. The scene's last answer is from four minutes past midnight,
    // so in the first minutes of a day the clock says that it is still to come.
    let last = rt.state.session.chat.acp.messages["crew-mia"].last().expect("the last answer").timestamp;
    let said = json!({"id": "u9", "role": "user", "streaming": false, "timestamp": last + 60_000.0, "blocks": [{"type": "text", "text": "Thanks!"}]});
    let said: ChatMessage = serde_json::from_value(said).expect("a message");
    update(&mut rt, |s| {
        s.session.chat.acp.messages.get_mut("crew-mia").expect("Mia's chat").push(said);
        s.crew_talk_tick(2.0);
    });
    assert!(!present(&rt, "crew-talk-new") && says(&rt, "Thanks!"));
}

#[test]
fn a_talk_that_was_read_has_no_line_for_the_new() {
    let mut s = scene(crew::member_days_scene);
    s.crew_ui.talk = Default::default();
    s.crew_talk_tick(1.0);
    assert!(!present(&runtime_with(s, DESKTOP), "crew-talk-new"));
}

#[test]
fn a_routine_shows_its_instructions_on_a_press_and_never_the_apps_own_data() {
    let mut s = scene(crew::member_arrived_scene);
    s.crew.detailed = false;
    let mut rt = runtime_with(s, DESKTOP);
    let marker = "crew-routine-marker-turn:routine-r2";
    assert!(rt.elements().iter().any(|e| {
        !e.exiting && e.path.contains(marker) && e.label.as_deref().is_some_and(|l| l.starts_with("Started by the routine “Answer new orders” · "))
    }));
    assert!(says(&rt, "Answer new orders") && !says(&rt, "Started by the routine"));
    assert!(!says(&rt, "Thank the customer") && !says(&rt, "With 1 new item"));
    update(&mut rt, |s| s.crew.detailed = true);
    assert!(says(&rt, "Thank the customer and say when we roast next."));
    assert!(says(&rt, "Order 412: two bags of Toraja, Bu Sinta"));
    assert!(!says(&rt, "What arrived") && !says(&rt, "```") && !says(&rt, "\"id\""));
    tap_settled(&mut rt, "crew-routine-marker-body-turn:routine-r2-open");
    assert!(!says(&rt, "Thank the customer"));
}

/// A long name gives way to the time on a phone, and the sign says that it is a routine.
#[test]
fn the_time_of_a_routine_stays_whole_beside_a_long_name() {
    const MARKER: &str = "crew-routine-marker-turn:routine-r1";
    let widths = ["Sweep", "Morning inbox sweep of every order that came in overnight"].map(|name| {
        let mut s = scene(crew::marker_simple_scene);
        let first = &mut s.session.chat.acp.messages.get_mut("crew-mia").expect("Mia's chat")[0];
        first.blocks = vec![json!({"type": "text", "text": format!("Routine · {name}\nSort the new emails.")})];
        let rt = runtime_with(s, PHONE);
        let row = rect(&rt, MARKER);
        let drawn = rt.elements();
        let part = |words: &str| drawn.iter().find(|e| !e.exiting && e.path.contains(MARKER) && e.text.as_deref().is_some_and(|t| t.starts_with(words))).expect("a part").rect;
        let (name, time) = (part(name), part("· "));
        assert!(right(name) <= time[0] + 0.5 && right(time) <= right(row) + 0.5, "{name:?} {time:?} in {row:?}");
        assert!((name[1] + name[3] / 2.0 - time[1] - time[3] / 2.0).abs() < 1.0, "on one line: {name:?} {time:?}");
        time[2]
    });
    assert!((widths[0] - widths[1]).abs() < 0.5, "{widths:?}");
}

#[test]
fn a_word_that_never_ends_stays_in_the_talk() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(scene(crew::group_long_words_scene), size);
        let talk = rect(&rt, "crew-group-entries");
        let drawn = rt.elements();
        let out = drawn.iter().find(|e| {
            !e.exiting && e.text.is_some() && e.path.contains("crew-group-entries") && (right(e.rect) > right(talk) + 1.0 || e.rect[0] + 1.0 < talk[0])
        });
        assert!(out.is_none(), "{:?} runs out of {talk:?} at {size:?}", out.map(|e| (&e.text, e.rect)));
    }
}

#[test]
fn the_states_of_a_plan_stand_under_each_other() {
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(scene(crew::group_chat_scene), size);
        let drawn = rt.elements();
        let words = drawn.iter().filter(|e| !e.exiting && e.key.as_deref() == Some("word") && e.path.contains("crew-group-plan-t-nina"));
        let words: Vec<[f32; 4]> = words.map(|e| e.rect).collect();
        assert!(words.len() > 1 && words.iter().all(|word| (word[0] - words[0][0]).abs() < 0.5), "{words:?} at {size:?}");
        // The rest of the row is for the title.
        let end = words.iter().copied().map(right).fold(0.0, f32::max);
        let left = right(rect(&rt, "crew-group-plan-t-nina")) - end;
        assert!((left - 12.0).abs() <= 2.0, "{left} px left of the widest at {size:?}");
    }
}

#[test]
fn the_state_of_the_only_job_ends_at_the_cards_edge() {
    for size in [DESKTOP, PHONE] {
        let mut s = scene(crew::group_empty_scene);
        let asked = json!({"cause": "handoff", "hop": 1, "fromTurnId": "t-raka", "fromMemberId": "raka", "fromMemberName": "Raka",
            "memberId": "mia", "memberName": "Mia", "title": "Weekend promo", "ask": "Write it", "state": "done", "finishedAt": 2});
        s.apply(room_delta(&json!([turn("t-raka", 3, &json!({"state": "done", "text": "Mia writes it.", "finishedAt": 1})), turn("t-mia", 4, &asked)])));
        let rt = runtime_with(s, size);
        let card = rect(&rt, "crew-group-plan-t-raka");
        let drawn = rt.elements();
        let word = drawn.iter().find(|e| !e.exiting && e.key.as_deref() == Some("word") && e.path.contains("crew-group-plan-t-raka")).expect("its state").rect;
        let left = right(card) - right(word);
        assert!((left - 12.0).abs() <= 1.5, "{left} px left at {size:?}");
    }
}

#[test]
fn a_turn_that_waits_can_be_skipped() {
    let mut s = scene(crew::group_empty_scene);
    s.apply(room_delta(&json!([turn("t-raka", 3, &json!({"state": "queued", "startedAt": null}))])));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(at_work(&rt, "Raka is next.") && says(&rt, "next") && says(&rt, "Skip"));
    assert_eq!(label(&rt, "crew-group-skip-t-raka").as_deref(), Some("Skip Raka"), "whom, for who cannot see the line");
    tap(&mut rt, "crew-group-skip-t-raka");
    assert_eq!(calls(&rt.state, "crew_turn_stop")[0].1, json!({"turnId": "t-raka"}));
}

#[test]
fn on_a_phone_skip_is_an_icon_at_the_edge_of_the_talk() {
    let mut rt = runtime_with(scene(crew::group_waiting_scene), PHONE);
    open_at_work(&mut rt);
    for id in ["t-raka", "t-bima"] {
        let row = rect(&rt, &format!("crew-group-waits-{id}"));
        let skip = rect(&rt, &format!("crew-group-skip-{id}"));
        assert_eq!(skip[2..], [44.0, 44.0]);
        // The cross itself, 14 px in the middle, ends where the line does.
        assert!((right(skip) - 15.0 - right(row)).abs() < 1.0 && (skip[1] - row[1]).abs() <= 2.0, "{skip:?} in {row:?}");
        assert!(right(skip) <= PHONE.0 && row[3] <= 40.0, "no taller than its words: {row:?}");
    }
    assert_eq!(label(&rt, "crew-group-skip-t-raka").as_deref(), Some("Skip Raka"));
    assert!(!says(&rt, "Skip Raka"));
    tap(&mut rt, "crew-group-skip-t-raka");
    assert_eq!(calls(&rt.state, "crew_turn_stop")[0].1, json!({"turnId": "t-raka"}));
}

#[test]
fn on_a_phone_copy_stands_only_under_words_that_nothing_follows() {
    let copy = |fields: &serde_json::Value| {
        let mut s = scene(crew::group_empty_scene);
        s.apply(room_delta(&json!([turn("t-raka", 3, fields)])));
        present(&runtime_with(s, PHONE), "crew-copy-t-raka")
    };
    assert!(copy(&json!({"state": "done", "text": "Draft for Saturday.", "finishedAt": 2})));
    assert!(!copy(&json!({"state": "stopped", "text": "Draft for", "finishedAt": 2})), "Try again is there");
    assert!(!copy(&json!({"state": "done", "text": "Draft for", "truncated": true, "finishedAt": 2})), "the way to the rest is there");
    let rt = runtime_with(scene(crew::group_remembered_scene), PHONE);
    assert!(!present(&rt, "crew-copy-t-bima"), "what Bima remembered is there");
}

#[test]
fn an_idea_in_an_empty_group_fills_the_box_and_sends_nothing() {
    let mut rt = runtime_with(scene(crew::group_empty_scene), DESKTOP);
    tap_settled(&mut rt, "crew-talk-idea-0");
    assert_eq!(draft(&rt.state), "A post for this week");
    // The next idea takes its place, and what somebody typed themselves stays.
    tap_settled(&mut rt, "crew-talk-idea-1");
    assert_eq!(draft(&rt.state), "What do customers ask most?");
    update(&mut rt, |s| s.crew_ui.rooms.group_mut("shop-team").draft.insert(" Ask Bima"));
    tap_settled(&mut rt, "crew-talk-idea-0");
    assert_eq!(draft(&rt.state), "What do customers ask most? Ask Bima");
    assert!(calls(&rt.state, "crew_group_send").is_empty());
}

#[test]
fn an_idea_in_a_group_nobody_leads_names_who_gets_it() {
    let mut s = scene(crew::group_empty_scene);
    s.crew.groups[0].lead = None;
    let mut rt = runtime_with(s, DESKTOP);
    tap_settled(&mut rt, "crew-talk-idea-0");
    assert!(rt.state.send_group_message("shop-team"));
    let sent = calls(&rt.state, "crew_group_send");
    assert_eq!(sent[0].1, json!({"groupId": "shop-team", "text": "@Raka A post for this week", "mentions": ["raka"]}));
}

#[test]
fn somebody_who_left_keeps_their_words_and_says_so() {
    let rt = runtime_with(scene(crew::group_left_scene), DESKTOP);
    assert!(says(&rt, "Ana, left the crew") && says(&rt, "I still need the key to the van."));
    assert!(!says(&rt, "Nina, left the crew"));
}
