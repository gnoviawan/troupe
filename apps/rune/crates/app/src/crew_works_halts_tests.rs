//! The card of a job that stands still or waits, its earlier rounds, and that neither moves what the
//! person reads or is about to press.

use client::ws::Output;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{CrewWorkPhase, DeviceAccess, WsError, WsWatchName};

use crate::crew::{until_at_end, until_at_work, until_fourth, until_job, until_still};
use crate::crew_groups_tests::{as_read, live, says, tells, update};
use crate::crew_rooms_tests::{rest, update_in_place};
use crate::crew_works_tests::{CARD, DESKTOP, GO, PHONE, SMALL_PHONE, STOP, asked, drawn, hears, place, rect, with, within};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

type Scene = fn(&mut State);

const LOOK: &str = "crew-work-look-beans";
const EARLIER: &str = "crew-work-earlier-beans";
const CHAT: &str = "crew-bima";
/// Words of the first answer, of the second round and of the last.
const FIRST: &str = "I have two of the five so far";
const SECOND: &str = "Two shops have no prices on their page";
const LAST: &str = "Rp 96.000";
/// What the host wrote to begin a round.
const OPENING: &str = "of 10: Five suppliers";

fn asks_for(scene: Scene, key: &str) -> Value {
    let mut rt = drawn(scene, DESKTOP);
    tap(&mut rt, key);
    let mut asked = asked(&rt.state);
    assert_eq!(asked.len(), 1, "one press on {key}");
    let mut sent = asked.remove(0).1;
    let sent = sent.as_object_mut().expect("what was asked");
    sent.retain(|name, _| name == "answer" || name == "rounds");
    json!(sent)
}

#[test]
fn each_way_to_stand_still_has_its_words_and_its_buttons() {
    let restarted = "Troupe restarted while Bima was working. Bima may have sent something already. Look before you go on.";
    let all: [(Scene, &str, &str, &[(&str, &str)]); 8] = [
        (crew::until_limit_scene, "Keep going?", "10 rounds used. 4 of 5 so far.", &[(GO, "10 more rounds"), (STOP, "Stop here")]),
        (
            crew::until_stuck_scene,
            "Bima is stuck",
            "3 rounds brought nothing new. 4 of 5 so far. The shops that are left show no prices.",
            &[(GO, "Try 5 more rounds"), (STOP, "Stop here")],
        ),
        (
            crew::failures::circle_scenes::until_scene,
            "Bima is stuck",
            "The same step gave the same answer again and again. 4 of 5 so far.",
            &[(GO, "Try 5 more rounds"), (STOP, "Stop here")],
        ),
        (
            crew::until_cannot_scene,
            "It can't be done",
            "There are only four shops that sell Gayo beans by the sack. 4 of 5 so far.",
            &[(GO, "Try anyway"), (STOP, "Stop here")],
        ),
        (
            crew::until_failed_scene,
            "Something went wrong",
            "Two rounds in a row ended with an error. 4 of 5 so far.",
            &[(GO, "Try again"), (STOP, "Stop here")],
        ),
        (crew::until_restarted_scene, "Stands still at 4 of 5", restarted, &[(GO, "Keep going"), (STOP, "Stop here")]),
        (
            crew::until_asks_scene,
            "Needs you: 4 of 5 so far",
            "Bima has a question. Answer below and the work goes on.",
            &[(STOP, "Stop here")],
        ),
        (crew::until_waits_scene, "", "Waiting for the reply from Burni Telong Roasters.", &[(LOOK, "Look now"), (STOP, "Stop")]),
    ];
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        for (scene, line, why, buttons) in all {
            let rt = drawn(scene, size);
            assert!(line.is_empty() || says(&rt, line), "{line} at {size:?}");
            assert!(tells(&rt, why), "{why} at {size:?}");
            let card = rect(&rt, CARD);
            for (key, words) in buttons {
                let button = rect(&rt, key);
                assert!(says(&rt, words), "{words} at {size:?}");
                assert!(button[0] >= card[0] && button[0] + button[2] <= card[0] + card[2], "{words} in the card at {size:?}");
                assert!(size == DESKTOP || button[3] >= 44.0, "a thumb finds {words}");
            }
            assert!(!present(&rt, GO) || rect(&rt, GO)[1] <= rect(&rt, STOP)[1], "what goes on comes first");
        }
    }
}

/// Words without a name go to Nina there, who leads the group.
#[test]
fn a_question_in_a_group_says_whose_name_the_answer_needs() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::group_until_asks_scene, size);
        assert!(says(&rt, "Bima has a question. Answer with @Bima and the work goes on."), "at {size:?}");
        assert!(tells(&rt, "Does it count?") && !tells(&rt, "Answer below"));
    }
}

/// The way on is the usual question of the talk, and "Stop here" ends the job.
#[test]
fn a_job_whose_teammates_asked_too_often_says_where_it_goes_on() {
    const MORE: &str = "crew-group-continue-t-cap";
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::group_until_asked_often_scene, size);
        assert!(says(&rt, "They asked each other as often as you allow. Say below whether they may go on."), "at {size:?}");
        let card = rect(&rt, CARD);
        assert!(rect(&rt, MORE)[1] >= card[1] + card[3], "the question stands below at {size:?}");
        update(&mut rt, |s| s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly));
        assert!(says(&rt, "They asked each other as often as you allow.") && !tells(&rt, "Say below"));
    }
}

#[test]
fn the_words_that_began_it_stand_whole_beside_the_count() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::until_by_words_scene, size);
        assert!(tells(&rt, "2 of 5 · round 1 of 10") && says(&rt, "You wrote: “Find five suppliers for Gayo beans, with their prices.”"), "at {size:?}");
    }
}

#[test]
fn a_press_asks_for_what_its_words_say() {
    assert_eq!(asks_for(crew::until_limit_scene, GO), json!({"answer": "go_on", "rounds": 10}));
    assert_eq!(asks_for(crew::until_stuck_scene, GO), json!({"answer": "go_on", "rounds": 5}));
    assert_eq!(asks_for(crew::until_cannot_scene, GO), json!({"answer": "go_on"}));
    assert_eq!(asks_for(crew::until_failed_scene, STOP), json!({"answer": "stop"}));
    assert_eq!(asks_for(crew::until_waits_scene, LOOK), json!({"answer": "look_now"}));
    assert_eq!(asks_for(crew::until_waits_scene, STOP), json!({"answer": "stop"}));
}

#[test]
fn what_goes_on_by_itself_can_be_stopped_and_asks_nothing() {
    let limit: Scene = crew::until_ai_limit_scene;
    let paused = "Paused at 4 of 5";
    let all: [(Scene, &str, &str); 2] = [(limit, "4 of 5 · goes on by itself", "4 of 5 · waits"), (crew::until_paused_scene, paused, paused)];
    for (scene, wide, words) in all {
        for (size, words) in [(DESKTOP, wide), (PHONE, words)] {
            let rt = drawn(scene, size);
            assert!(tells(&rt, words) && present(&rt, STOP) && !present(&rt, GO), "{words} at {size:?}");
        }
    }
    assert!(says(&drawn(limit, DESKTOP), "The AI's limit is reached."));
    assert!(tells(&drawn(limit, PHONE), "The AI's limit is reached. Goes on by itself "), "with the time, which has no room in the line");
}

#[test]
fn a_device_that_may_only_look_is_told_and_not_asked() {
    for (scene, line) in [(crew::until_limit_scene as Scene, "Stands still at 4 of 5"), (crew::until_asks_scene, "Needs you: 4 of 5 so far")] {
        let mut s = live(scene);
        s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
        let rt = runtime_with(s, DESKTOP);
        assert!(says(&rt, line) && !tells(&rt, "Answer below") && !tells(&rt, "Keep going?"));
        assert!(!present(&rt, GO) && !present(&rt, STOP));
    }
}

/// From the offer to the end, with a title of three lines on a phone.
#[test]
fn the_rows_and_stop_keep_their_places_all_the_way_and_no_line_is_blank() {
    let title = "Five suppliers for Gayo beans that sell by the sack, ship to Bandung before the end of January and show their prices";
    let row = "Koperasi Gayo Mandiri, with prices";
    let later = crate::ids::now_ms() as i64 + 86_400_000;
    let halted = |why: &str| until_still(&json!({"state": "halted", "why": why, "said": "The shops that are left show no prices."}));
    for size in [DESKTOP, PHONE, SMALL_PHONE] {
        let long = |work: Value, rev: usize| with(work, &json!({"goal": title, "rev": rev}));
        let mut rt = drawn(crew::until_offer_scene, size);
        hears(&mut rt, &[long(until_job(&json!({})), 20)]);
        let first = within(&rt, row);
        let mut stop = None;
        let next = [
            until_at_work(&json!({"rounds": 1, "words": "until you have five of them, and do not stop before that"})),
            until_at_work(&json!({"phase": "needs_you"})),
            until_still(&json!({"state": "working", "answers": ["stop"]})),
            until_still(&json!({"state": "waiting", "said": "Waiting for a reply", "nextAt": later, "answers": ["look_now", "stop"]})),
            until_still(&json!({"state": "waiting", "why": "ai_limit", "nextAt": later, "answers": ["stop"]})),
            halted("limit"),
            halted("stuck"),
            halted("cannot"),
            halted("asks"),
            halted("failed"),
            halted("restarted"),
            halted("hand_offs"),
            until_at_end(&[json!({"text": row, "done": true, "found": "seen"})]),
        ];
        for (n, work) in next.into_iter().enumerate() {
            let goes_on = matches!(work["state"].as_str(), Some("working" | "waiting"));
            let what = format!("{} {} at {size:?}", work["state"], work["why"]);
            hears(&mut rt, &[long(work, 21 + n)]);
            assert!((within(&rt, row) - first).abs() < 0.5, "the rows moved: {what}");
            let (named, listed) = (place(&rt, title), place(&rt, row));
            let between = listed[1] - named[1] - named[3];
            assert!(between <= if size == DESKTOP { 51.0 } else { 66.0 }, "{between} between the title and the rows: {what}");
            if goes_on {
                let at = rect(&rt, STOP);
                let at = [at[0], at[1] - rect(&rt, CARD)[1]];
                let was = *stop.get_or_insert(at);
                assert!((at[0] - was[0]).abs() < 0.5 && (at[1] - was[1]).abs() < 0.5, "Stop moved: {what}");
            }
        }
    }
}

/// In a group the answer is narrower than in a chat, and Stop stands beside the line.
#[test]
fn the_line_beside_stop_is_whole_in_a_group_on_the_smallest_phone() {
    let later = crate::ids::now_ms() as i64 + 86_400_000;
    for size in [PHONE, (320.0, 640.0)] {
        let mut rt = drawn(crew::group_until_rounds_scene, size);
        let all = [
            (json!({"rounds": 10}), "4 of 5 · round 10 of 10"),
            (json!({"phase": "free_place"}), "4 of 5 · waits for Bima"),
            (json!({"phase": "your_message"}), "4 of 5 · your message first"),
            (json!({"phase": "last_look"}), "4 of 5 · last check"),
            (json!({"phase": "needs_you"}), "Needs you: 4 of 5 so far"),
            (json!({"state": "waiting", "nextAt": later}), "4 of 5 · waits"),
        ];
        for (rev, (fields, line)) in (20..).zip(all) {
            let in_group = json!({"rev": rev, "groupId": "shop-team", "turnId": "crew-t-bima"});
            hears(&mut rt, &[with(until_fourth(&fields), &in_group)]);
            let at = place(&rt, line);
            assert!(at[0] + at[2] <= rect(&rt, STOP)[0], "{line} beside Stop at {size:?}");
            let shown = rt.elements().into_iter().find_map(|e| e.text.filter(|text| as_read(text) == line)).expect("the line");
            assert!(lines(&shown, at[2]) <= 2, "{line} is cut at {size:?}");
        }
    }
}

/// How many lines a phone needs for `words` in `width`. None of them is wider than that.
fn lines(words: &str, width: f32) -> usize {
    let long = |words: &str| rune::text::advance(words, ui::type_::sans(15.0, 400.0, 20.0));
    let (mut count, mut line) = (1, String::new());
    for word in words.split(' ') {
        assert!(long(word) <= width, "{word} has no room in {width}");
        let more = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if long(&more) > width {
            count += 1;
            line = word.to_owned();
        } else {
            line = more;
        }
    }
    count
}

/// Bima's chat with so much after the job that its card is far above the end.
fn long_talk(s: &mut State) {
    crew::until_stopped_scene(s);
    let now = crate::ids::now_ms() as i64;
    let messages = s.session.chat.acp.messages.get_mut(CHAT).expect("the chat");
    for n in 0..40 {
        let (id, role) = if n % 2 == 0 { (format!("turn:n{n}"), "user") } else { (format!("n{n}"), "agent") };
        let row = json!({"id": id, "role": role, "blocks": [{"type": "text", "text": format!("Line {n}")}], "streaming": false, "timestamp": now - 40_000 + n * 1000});
        messages.push(serde_json::from_value(row).expect("a message"));
    }
}

#[test]
fn a_card_above_the_view_changes_its_height_and_the_talk_stays() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(long_talk, size);
        rt.wheel(size.0 * 0.6, 400.0, 240.0);
        rest(&mut rt);
        let shown = rt.elements();
        assert!(shown.iter().filter(|e| e.key.as_deref() == Some(CARD)).all(|e| e.rect[1] + e.rect[3] < 0.0), "the card is above the view");
        let mut read = shown.iter().filter(|e| (200.0..500.0).contains(&e.rect[1])).filter_map(|e| e.text.clone());
        let read = read.find(|words| words.starts_with("Line ")).expect("a line in the view");
        let before = place(&rt, &read)[1];
        let stuck = until_still(&json!({"rev": 20, "why": "stuck", "said": "The shops that are left show no prices."}));
        let frames = [stuck, until_at_work(&json!({"rev": 21})), until_still(&json!({"rev": 22, "state": "ended", "why": "stopped", "answers": ["go_on"]}))];
        for work in frames {
            let state = work["state"].clone();
            update_in_place(&mut rt, |s| {
                s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "works".into(), delta: json!({"works": [work], "removed": []}) });
            });
            let moved = place(&rt, &read)[1] - before;
            assert!(moved.abs() < 1.0, "{moved} on {state} at {size:?}");
        }
    }
}

#[test]
fn the_row_that_opens_the_rounds_stays_under_the_finger() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::until_rounds_scene, size);
        rest(&mut rt);
        let before = rect(&rt, EARLIER)[1];
        for open in [true, false] {
            tap(&mut rt, EARLIER);
            rest(&mut rt);
            assert_eq!(tells(&rt, SECOND), open);
            let moved = rect(&rt, EARLIER)[1] - before;
            assert!(moved.abs() < 1.0, "{moved} at {size:?}, open: {open}");
        }
    }
}

/// What stands under the card goes with it at once, also when only a line comes over the buttons.
#[test]
fn a_press_that_failed_moves_the_talk_in_one_step() {
    let under = |rt: &Runtime<State>| {
        let (card, last) = (rect(rt, CARD), rect(rt, "crew-said-b3"));
        [card[3], last[1] - card[1] - card[3]]
    };
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::until_limit_scene, size);
        rest(&mut rt);
        let before = under(&rt);
        tap(&mut rt, GO);
        let call = asked(&rt.state)[0].0;
        let error = WsError { code: "BUSY".into(), message: String::new(), details: None };
        rt.update_if(|s, _| {
            s.apply(Output::Reply { call, result: Err(error) });
            true
        });
        rt.frame(0.0);
        let first = under(&rt);
        rest(&mut rt);
        let last = under(&rt);
        assert!(last[0] > before[0], "the card says what became of the press at {size:?}");
        assert!((first[0] - last[0]).abs() < 0.5 && (first[1] - last[1]).abs() < 0.5, "{first:?}, then {last:?} at {size:?}");
    }
}

#[test]
fn a_halt_does_not_push_the_row_of_the_rounds_down_its_card() {
    let mut rt = drawn(crew::until_rounds_scene, PHONE);
    let before = rect(&rt, EARLIER)[1] - rect(&rt, CARD)[1];
    hears(&mut rt, &[until_still(&json!({"rev": 20, "why": "failed"}))]);
    assert!(present(&rt, GO));
    assert!((rect(&rt, EARLIER)[1] - rect(&rt, CARD)[1] - before).abs() < 0.5);
}

#[test]
fn the_earlier_rounds_take_no_room_until_they_are_opened() {
    for size in [DESKTOP, PHONE] {
        for scene in [crew::until_rounds_scene as Scene, crew::code_until_rounds_scene, crew::group_until_rounds_scene] {
            let mut rt = drawn(scene, size);
            assert!(says(&rt, "What Bima did · 2 earlier rounds"), "at {size:?}");
            assert!(tells(&rt, LAST) && !tells(&rt, SECOND) && !tells(&rt, "Rp 101.000"));
            assert!(!tells(&rt, OPENING), "the card says it");
            update(&mut rt, |s| s.session.chat.reader.toggle_tool(EARLIER));
            assert!(tells(&rt, SECOND) && tells(&rt, LAST) && !tells(&rt, OPENING));
        }
        let rt = drawn(crew::until_rounds_scene, size);
        assert!(tells(&rt, FIRST), "the answer the job began with is no round");
        let (card, last) = (rect(&rt, CARD), rect(&rt, "crew-said-b3"));
        let gap = last[1] - card[1] - card[3];
        assert!((0.0..=24.0).contains(&gap), "{gap} between the card and the last answer at {size:?}");
    }
}

/// The host names a round when it queues it, long before it says anything.
#[test]
fn the_newest_answer_stays_while_the_next_round_waits_for_its_turn() {
    for size in [DESKTOP, PHONE] {
        for scene in [crew::until_rounds_scene as Scene, crew::code_until_rounds_scene, crew::group_until_rounds_scene] {
            let mut rt = drawn(scene, size);
            let mut of = rt.state.crew_ui.works.list.all()[0].clone();
            for phase in [None, Some(CrewWorkPhase::FreePlace), Some(CrewWorkPhase::YourMessage), Some(CrewWorkPhase::Round)] {
                of.rev += 1;
                of.phase = phase;
                hears(&mut rt, &[json!(of)]);
                assert!(tells(&rt, LAST) && says(&rt, "What Bima did · 2 earlier rounds"), "{phase:?} at {size:?}");
            }
        }
    }
}

/// The card is on an older page, or in the job's own group: nothing here would say what is gone.
#[test]
fn rounds_without_their_card_on_the_page_all_show() {
    for scene in [crew::until_rounds_scene as Scene, crew::code_until_rounds_scene, crew::group_until_rounds_scene] {
        for (rev, away) in [(20, json!({"turnId": "crew-t-older"})), (21, json!({"groupId": "launch"}))] {
            let mut rt = drawn(scene, DESKTOP);
            assert!(!tells(&rt, SECOND));
            let mut job = json!(rt.state.crew_ui.works.list.all()[0]);
            job["rev"] = json!(rev);
            hears(&mut rt, &[with(job, &away)]);
            assert!(!present(&rt, CARD) && tells(&rt, SECOND) && tells(&rt, LAST), "{away}");
        }
    }
}

#[test]
fn what_a_teammate_was_asked_in_a_folded_round_is_folded_with_it() {
    let mut rt = drawn(crew::group_until_rounds_scene, DESKTOP);
    assert!(!tells(&rt, "Two of them answered me"));
    update(&mut rt, |s| s.session.chat.reader.toggle_tool(EARLIER));
    assert!(tells(&rt, "Two of them answered me"));
}

#[test]
fn what_the_person_wrote_between_two_rounds_always_shows() {
    let between: Scene = |s| {
        crew::until_rounds_scene(s);
        let messages = s.session.chat.acp.messages.get_mut(CHAT).expect("the chat");
        let at = messages.iter().position(|m| m.id == "turn:crew-r2").expect("the second round");
        let when = messages[at].timestamp - 2.0;
        for (n, (id, role, words)) in [("turn:mine", "user", "Leave out Medan, please."), ("answer", "agent", "Medan is out.")].into_iter().enumerate() {
            let row = json!({"id": id, "role": role, "blocks": [{"type": "text", "text": words}], "streaming": false, "timestamp": when + n as f64});
            messages.insert(at + n, serde_json::from_value(row).expect("a message"));
        }
    };
    let rt = drawn(between, DESKTOP);
    assert!(tells(&rt, "Leave out Medan") && tells(&rt, "Medan is out.") && !tells(&rt, SECOND) && !tells(&rt, "Rp 101.000"));
}

#[test]
fn detailed_shows_every_round_with_what_began_it() {
    let mut rt = drawn(crew::until_rounds_scene, DESKTOP);
    update(&mut rt, |s| s.crew.detailed = true);
    assert!(tells(&rt, SECOND) && tells(&rt, "Round 2 of 10") && !present(&rt, EARLIER));
}

#[test]
fn a_request_of_a_round_stands_once_and_not_in_the_card() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::until_needs_yes_scene, size);
        assert!(says(&rt, "Needs you: 2 of 5 so far"));
        let shown = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("crew-approval-place-perm-price") && !e.exiting).count();
        assert_eq!(shown, 1);
        let (card, request) = (rect(&rt, CARD), rect(&rt, "crew-approval-place-perm-price"));
        assert!(request[1] >= card[1] + card[3], "under the card at {size:?}");
        assert!(tells(&rt, SECOND) && says(&rt, "What Bima did · 1 earlier round"), "the last answer there is stays");
    }
}

/// Told in words, a job begins while its first answer is still written.
#[test]
fn one_mark_turns_for_one_work() {
    const TURNS: &str = "turns";
    let queued = |rev: u64, of: &Value| with(until_at_work(&json!({"phase": null, "rounds": 0})), &with(of.clone(), &json!({"rev": rev})));
    let own = json!({});
    let mut rt = drawn(crew::until_between_scene, DESKTOP);
    assert!(present(&rt, TURNS), "nothing else says that it goes on");
    update(&mut rt, |s| s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").active_turn = true);
    assert!(!present(&rt, TURNS), "the talk says that Bima works");
    let mut rt = drawn(crew::until_working_scene, DESKTOP);
    hears(&mut rt, &[queued(20, &own)]);
    assert!(!present(&rt, TURNS));
    let group = json!({"groupId": "shop-team", "turnId": "crew-t-bima"});
    let mut rt = drawn(crew::group_until_rounds_scene, DESKTOP);
    hears(&mut rt, &[queued(20, &group)]);
    assert!(!present(&rt, TURNS), "his turn runs in the group");
    let mut rt = drawn(crew::group_until_asks_scene, DESKTOP);
    hears(&mut rt, &[queued(20, &group)]);
    assert!(present(&rt, TURNS));
}

/// The finger is on Stop while the words beside it change.
#[test]
fn stop_stays_where_it_is_while_the_rounds_go_on() {
    let at = |rt: &Runtime<State>| {
        let stop = rect(rt, STOP);
        [stop[0], stop[1]]
    };
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::until_working_scene, size);
        rest(&mut rt);
        let before = at(&rt);
        for (rev, fields) in (20..).zip([json!({"rounds": 4}), json!({"phase": "needs_you"}), json!({"phase": null}), json!({"phase": "last_look"})]) {
            let work = with(until_at_work(&fields), &json!({"rev": rev}));
            update_in_place(&mut rt, |s| {
                s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: "works".into(), delta: json!({"works": [work], "removed": []}) });
            });
            let now = at(&rt);
            assert!((now[0] - before[0]).abs() < 0.5 && (now[1] - before[1]).abs() < 1.0, "{now:?} for {before:?} on {fields} at {size:?}");
        }
    }
}
