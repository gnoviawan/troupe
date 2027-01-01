//! A job that others work for too: what was handed on stands once, in the card, and only where the
//! job belongs. And the button that leads back to a card that is scrolled away.

use client::ws::Output;
use model::acp::types::ChatMessage;
use model::crew::CrewPage;
use model::workspace::CrewTab;
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::chat_restore_tests::reads;
use crate::composer::Host;
use crate::crew::room_scenes::{asked, turn};
use crate::crew::works_group_scenes::{of_group, rounds};
use crate::crew::works_scenes::{CHAT, at_work};
use crate::crew_groups_tests::{live, says, tells, update};
use crate::tests::{present, runtime_with, tap};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const CARD: &str = "crew-work-beans";
const BUTTON: &str = "crew-apart-work-beans";

fn rects(rt: &Runtime<State>, key: &str) -> Vec<[f32; 4]> {
    rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect).collect()
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    *rects(rt, key).first().unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// Whether the element `key` is drawn once, in the card.
fn is_in_card(rt: &Runtime<State>, key: &str) -> bool {
    let card = rect(rt, CARD);
    let [at] = rects(rt, key)[..] else { return false };
    at[1] >= card[1] && at[1] + at[3] <= card[1] + card[3] + 0.5 && at[0] >= card[0] && at[0] + at[2] <= card[0] + card[2] + 0.5
}

fn drawn(s: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(s, size);
    rt.settle_all();
    rt.frame(0.1);
    rt
}

/// What the app's poll does for the row: the test runtime has none of its own.
fn polls(rt: &mut Runtime<State>) {
    for _ in 0..6 {
        rt.update_if(|s, tx| {
            s.now += 0.1;
            let moved = s.crew_apart_tick(tx);
            s.crew_work_way_tick(tx) || moved
        });
        rt.frame(0.1);
    }
}

/// The app as its window runs it, with its own poll.
fn as_app(s: State, size: (f32, f32)) -> Runtime<State> {
    let mut slot = Some(s);
    let spec = AppSpec { poll: Some(crate::poll), ..AppSpec::new("Troupe", size, State::default, crate::view) };
    App::new(spec).init(move || slot.take().expect("one state")).headless_runtime(size, Env::new(true, 1.0))
}

fn runs(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(0.05);
    }
}

fn scene(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s
}

/// Whether the title of the card is in view.
fn card_shows(rt: &Runtime<State>, size: (f32, f32)) -> bool {
    rects(rt, CARD).first().is_some_and(|card| card[1] >= 0.0 && card[1] < size.1 - 100.0)
}

fn tells_of(s: &mut State, works: &[Value]) {
    s.crew_works_watched(&json!({"works": works}), false);
}

/// Shop team with these entries and no other, of which the computer may have older ones.
fn room(s: &mut State, entries: &[Value], more: bool) {
    for (entries, more) in [(&[][..], false), (entries, more)] {
        s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": entries, "hasMore": more, "canTakeBack": true}), false);
    }
}

/// A press on something that may have to be scrolled to first.
fn press(rt: &mut Runtime<State>, key: &'static str) {
    rt.update(|_, tx| {
        tx.instant();
        tx.scroll_into_view(key);
    });
    rt.settle_all();
    rt.frame(0.1);
    tap(rt, key);
    rt.settle_all();
}

#[test]
fn what_was_handed_on_in_a_round_is_a_row_of_the_card_and_of_nothing_else() {
    for size in [DESKTOP, PHONE] {
        for scene in [crew::group_until_hand_offs_scene as fn(&mut State), crew::group_until_detailed_scene] {
            let mut rt = drawn(live(scene), size);
            assert!(is_in_card(&rt, "crew-group-asked-t-mia") && is_in_card(&rt, "crew-group-asked-t-raka"), "at {size:?}");
            assert!(says(&rt, "Mia: Ask Aceh Highland for prices"), "with the name of who does it");
            assert!(!present(&rt, "crew-group-plan-t-r1") && !tells(&rt, "Handed to Mia"));
            // The second round said nothing, so it is only its row.
            assert!(present(&rt, "crew-group-turn-t-r1") && !present(&rt, "crew-group-turn-t-r2"));
            assert!(!tells(&rt, "finished without a message"));
            // Nobody was asked before it: it is a round of the job.
            assert!(!tells(&rt, "after the replies"));
            assert_eq!(tells(&rt, "round 1 of 10"), rt.state.crew.detailed);
            press(&mut rt, "crew-group-row-t-mia");
            assert!(is_in_card(&rt, "crew-group-opened-t-mia"), "the row opens as in a plan card");
        }
    }
}

/// The texts of the card that read `words`, as they stand.
fn texts(rt: &Runtime<State>, words: &str) -> Vec<[f32; 4]> {
    let card = rect(rt, CARD);
    let in_card = |at: &[f32; 4]| at[1] >= card[1] && at[1] <= card[1] + card[3];
    let found = rt.elements().into_iter().filter(|e| e.text.as_deref() == Some(words) && !e.exiting);
    found.map(|e| e.rect).filter(in_card).collect()
}

#[test]
fn the_rows_of_others_stand_in_line_with_the_parts() {
    for size in [DESKTOP, PHONE] {
        let mut s = live(crew::group_until_hand_offs_scene);
        tells_of(&mut s, &[of_group(&json!({"parts": [{"text": "Aceh Highland", "done": true, "found": "seen"}]}))]);
        let mut entries = rounds();
        entries[3] = asked(4, "t-mia", ("t-r1", "Bima"), "Mia", "Ask Aceh Highland for prices", &json!({"text": "Rp 101.000 per kg."}));
        room(&mut s, &entries, false);
        let rt = drawn(s, size);
        let (part, row) = (texts(&rt, "Aceh Highland")[0], texts(&rt, "Mia: Ask Aceh Highland for prices")[0]);
        assert!((part[0] - row[0]).abs() < 0.6, "the words begin at one line at {size:?}: {part:?} {row:?}");
        let ends: Vec<f32> = texts(&rt, "Done").iter().map(|at| at[0] + at[2]).collect();
        assert!(ends.len() == 2 && (ends[0] - ends[1]).abs() < 1.1, "and so do the ends at {size:?}: {ends:?}");
    }
}

#[test]
fn a_name_inside_another_word_is_not_the_teammates() {
    let mut s = live(crew::group_until_hand_offs_scene);
    let mut entries = rounds();
    entries[3] = asked(4, "t-mia", ("t-r1", "Bima"), "Mia", "Find a roaster in Miami", &json!({"text": "Two of them."}));
    entries[5] = asked(6, "t-raka", ("t-r2", "Bima"), "Raka", "Raka's list of farmers", &json!({"text": "Here it is."}));
    room(&mut s, &entries, false);
    let rt = drawn(s, DESKTOP);
    assert!(says(&rt, "Mia: Find a roaster in Miami") && says(&rt, "Raka's list of farmers"));
}

#[test]
fn what_was_handed_on_in_an_earlier_round_stays_in_the_card_when_the_round_is_folded_away() {
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(live(crew::group_until_rounds_scene), size);
        assert!(is_in_card(&rt, "crew-group-asked-t-raka") && !tells(&rt, "Two of them answered me"), "at {size:?}");
        press(&mut rt, "crew-work-earlier-beans");
        assert!(tells(&rt, "Two of them answered me") && !present(&rt, "crew-group-plan-r1"), "the answer is read, and the row stands once");
        assert!(is_in_card(&rt, "crew-group-asked-t-raka"));
    }
}

/// With another AI the teammate has a new chat in the group, and the job goes on in that one.
#[test]
fn the_earlier_rounds_stay_folded_away_when_the_teammate_gets_another_ai() {
    let mut s = live(crew::group_until_rounds_scene);
    let mut work = serde_json::to_value(s.crew_ui.works.list.get("beans").expect("the job")).expect("a value");
    (work["chatId"], work["rev"]) = (json!("crew-bima-new"), json!(work["rev"].as_u64().expect("a number") + 1));
    tells_of(&mut s, &[work]);
    let mut rt = drawn(s, DESKTOP);
    assert!(present(&rt, CARD) && !tells(&rt, "Two of them answered me"));
    press(&mut rt, "crew-work-earlier-beans");
    assert!(tells(&rt, "Two of them answered me"));
}

#[test]
fn without_a_card_the_plan_card_has_the_rows() {
    let mut s = live(crew::group_until_hand_offs_scene);
    tells_of(&mut s, &[]);
    let mut rt = drawn(s, DESKTOP);
    assert!(present(&rt, "crew-group-plan-t-r1") && present(&rt, "crew-group-turn-t-r2"));
    // An offer that was left is one line, and has none.
    let left = json!({"turnId": "crew-t-r1", "roundTurns": [], "rounds": 0, "state": "ended", "why": "declined", "answers": []});
    update(&mut rt, |s| tells_of(s, &[of_group(&left)]));
    assert!(present(&rt, CARD) && present(&rt, "crew-group-plan-t-r1"));
    // The answer with the card is on a page that is not read.
    let mut s = live(crew::group_until_hand_offs_scene);
    room(&mut s, &rounds()[2..], true);
    let rt = drawn(s, DESKTOP);
    assert!(!present(&rt, CARD) && present(&rt, "crew-group-plan-t-r1"));
}

#[test]
fn many_that_are_done_are_one_row() {
    let mut entries = rounds();
    entries.extend((7..15).map(|seq| asked(seq, &format!("t-{seq}"), ("t-r1", "Bima"), "Mia", "Ask one more", &json!({"text": "Done."}))));
    let mut s = live(crew::group_until_hand_offs_scene);
    room(&mut s, &entries, false);
    let mut rt = drawn(s, DESKTOP);
    assert!(says(&rt, "9 done by others") && is_in_card(&rt, "crew-group-asked-t-raka"));
    assert!(!present(&rt, "crew-group-asked-t-mia"));
    press(&mut rt, "crew-work-handed-on-beans");
    assert!(is_in_card(&rt, "crew-group-asked-t-mia"));
}

#[test]
fn the_question_about_the_limit_stands_once_and_in_the_talk() {
    let mut entries = rounds();
    entries[2]["canContinue"] = json!(true);
    let mut s = live(crew::group_until_hand_offs_scene);
    room(&mut s, &entries, false);
    let rt = drawn(s, DESKTOP);
    assert_eq!(rects(&rt, "crew-group-continue-t-r1").len(), 1);
    assert!(!is_in_card(&rt, "crew-group-continue-t-r1"));
}

#[test]
fn in_the_own_chat_the_card_has_the_hand_offs_and_the_talk_does_not() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(live(crew::until_hand_offs_scene), size);
        assert!(is_in_card(&rt, "crew-group-asked-t-price") && is_in_card(&rt, "crew-group-asked-t-farmers"), "at {size:?}");
        assert!(!present(&rt, "crew-hand-offs-rest"), "what goes on stands under the talk only without a card");
    }
}

/// A job of a group is named in that group and in no other place, whatever chat the host gives.
#[test]
fn a_job_of_a_group_is_told_of_nowhere_else() {
    for size in [DESKTOP, PHONE] {
        // In Bima's own chat, also when the job ran in it, and in Code.
        for scene in [crew::until_hand_offs_scene as fn(&mut State), crew::until_away_scene, crew::code_until_away_scene] {
            let mut s = live(scene);
            tells_of(&mut s, &[at_work(&json!({"groupId": "launch"}))]);
            let mut rt = drawn(s, size);
            polls(&mut rt);
            assert!(!present(&rt, CARD) && !present(&rt, BUTTON) && !tells(&rt, "Five suppliers for Gayo beans"), "at {size:?}");
        }
        // In another group, while Bima works there too.
        for scene in [crew::group_until_hand_offs_scene as fn(&mut State), crew::group_until_away_scene] {
            let mut s = live(scene);
            tells_of(&mut s, &[of_group(&json!({"groupId": "launch"}))]);
            let mut rt = drawn(s, size);
            polls(&mut rt);
            assert!(!present(&rt, CARD) && !present(&rt, BUTTON) && !tells(&rt, "Five suppliers for Gayo beans"), "at {size:?}");
        }
        // And a job of the own chat is not in a group.
        let mut s = live(crew::group_until_away_scene);
        tells_of(&mut s, &[of_group(&json!({"groupId": null}))]);
        let mut rt = drawn(s, size);
        polls(&mut rt);
        assert!(!present(&rt, CARD) && !present(&rt, BUTTON));
    }
}

const AWAY: [fn(&mut State); 4] =
    [crew::until_away_scene, crew::group_until_away_scene, crew::code_until_away_scene, crew::group_until_away_code_scene];

/// The pictures of the scenes are taken while the clock stands still.
#[test]
fn the_button_is_there_from_the_first_drawing_on() {
    for size in [DESKTOP, PHONE] {
        for away in AWAY {
            let mut rt = as_app(scene(away), size);
            for _ in 0..3 {
                rt.frame(0.0);
            }
            assert!(!card_shows(&rt, size), "scrolled away at {size:?}");
            assert!(present(&rt, BUTTON), "at {size:?}");
        }
    }
}

#[test]
fn a_card_out_of_view_has_a_button_that_leads_back_to_it() {
    for size in [DESKTOP, PHONE] {
        for scene in AWAY {
            let mut rt = drawn(live(scene), size);
            polls(&mut rt);
            assert!(says(&rt, "Five suppliers for Gayo beans") && says(&rt, "\u{b7} 2 of 5"), "at {size:?}");
            let count = rects(&rt, "crew-other-work").len();
            assert_eq!(count, 1, "one row for all of it");
            press(&mut rt, BUTTON);
            polls(&mut rt);
            let head = rect(&rt, CARD)[1];
            assert!(head >= 0.0 && head < size.1 - 100.0, "the card's title is in view at {size:?}: {head}");
            assert!(!present(&rt, BUTTON), "and the button has done its work");
        }
    }
}

#[test]
fn the_chats_of_the_row_keep_their_places_when_a_job_comes() {
    let mut rt = drawn(live(crew::until_away_scene), DESKTOP);
    let chats = ["crew-apart-bima-teammates", "crew-apart-bima-ideas"];
    let places = |rt: &Runtime<State>| chats.map(|key| rect(rt, key)[0]);
    polls(&mut rt);
    let with = places(&rt);
    assert!(rect(&rt, BUTTON)[0] > with[1]);
    press(&mut rt, BUTTON);
    polls(&mut rt);
    assert_eq!(places(&rt), with);
}

#[test]
fn what_is_read_stays_where_it_is_when_the_row_comes_and_goes() {
    for size in [DESKTOP, PHONE] {
        let mut s = live(crew::group_until_away_scene);
        // Its card is on a page that was not read, so nothing but the row comes.
        let job = of_group(&json!({"turnId": "crew-t-before", "roundTurns": []}));
        tells_of(&mut s, &[]);
        let mut rt = drawn(s, size);
        polls(&mut rt);
        for _ in 0..4 {
            rt.wheel(size.0 / 2.0, 400.0, 120.0);
            rt.frame(0.016);
        }
        polls(&mut rt);
        let place = |rt: &Runtime<State>| rect(rt, "crew-group-turn-t-plan-10")[1];
        let before = place(&rt);
        update(&mut rt, |s| tells_of(s, &[job]));
        polls(&mut rt);
        assert!(present(&rt, BUTTON) && (place(&rt) - before).abs() <= 1.0, "{before} then {} at {size:?}", place(&rt));
        update(&mut rt, |s| tells_of(s, &[]));
        polls(&mut rt);
        assert!(!present(&rt, BUTTON) && (place(&rt) - before).abs() <= 1.0, "{before} then {} at {size:?}", place(&rt));
    }
}

#[test]
fn a_card_in_view_an_offer_and_a_job_that_is_over_have_no_button() {
    let mut rt = drawn(live(crew::group_until_hand_offs_scene), DESKTOP);
    polls(&mut rt);
    assert!(present(&rt, CARD) && !present(&rt, "crew-other-work"));
    for state in [json!({"state": "offered", "rounds": 0, "roundTurns": []}), json!({"state": "ended", "why": "done"})] {
        let mut s = live(crew::group_until_away_scene);
        tells_of(&mut s, &[of_group(&state)]);
        let mut rt = drawn(s, DESKTOP);
        polls(&mut rt);
        assert!(!present(&rt, "crew-other-work"), "{state}");
    }
}

#[test]
fn a_job_that_stands_still_says_that_it_needs_the_person() {
    for size in [DESKTOP, PHONE] {
        // The last is of a newer computer, in a state this app has no word for.
        for state in [
            json!({"phase": "needs_you"}),
            json!({"state": "halted", "phase": null, "why": "stuck", "answers": ["go_on", "stop"]}),
            json!({"state": "handed_over", "phase": null, "answers": ["go_on", "stop"]}),
        ] {
            let mut s = live(crew::group_until_away_scene);
            tells_of(&mut s, &[of_group(&state)]);
            let mut rt = drawn(s, size);
            polls(&mut rt);
            let (row, needs) = (rect(&rt, "crew-other-work"), rect(&rt, BUTTON));
            assert!(says(&rt, "Needs you") && needs[0] >= row[0] && needs[0] < row[0] + row[2], "at {size:?}");
        }
    }
}

/// The answer the job began with is on a page that was not read yet.
#[test]
fn the_button_reads_back_to_the_card_or_says_that_it_could_not() {
    let later: Vec<Value> = (20..24).map(|seq| turn(seq, &format!("t-{seq}"), "Nina", &json!({"text": "One more thing."}))).collect();
    let mut s = live(crew::group_until_hand_offs_scene);
    room(&mut s, &later, true);
    let mut rt = drawn(s, DESKTOP);
    polls(&mut rt);
    press(&mut rt, BUTTON);
    polls(&mut rt);
    let reads = |rt: &Runtime<State>| rt.state.crew_ui.rooms.group("shop-team").is_some_and(|room| room.reading_older());
    assert!(reads(&rt) && !present(&rt, CARD));
    // It came.
    let mut all = rounds();
    all.extend(later.clone());
    update(&mut rt, |s| room(s, &all, false));
    polls(&mut rt);
    assert!(present(&rt, CARD) && !present(&rt, BUTTON));

    let mut s = live(crew::group_until_hand_offs_scene);
    room(&mut s, &later, false);
    let mut rt = drawn(s, DESKTOP);
    polls(&mut rt);
    press(&mut rt, BUTTON);
    polls(&mut rt);
    assert!(tells(&rt, "Could not go there"));
}

/// An answer of more than a screen, so the card under it does not show with its beginning.
fn long() -> String {
    (0..120).map(|n| format!("Supplier {n} has not answered yet.")).collect::<Vec<_>>().join("\n\n")
}

/// Bima's chat with that answer, seen from another page.
fn long_chat(s: &mut State) {
    crew::until_away_scene(s);
    let said = s.session.chat.acp.messages.get_mut(CHAT).expect("his chat");
    let first = said.iter_mut().find(|m| m.id == "a1").expect("the answer");
    let row = json!({"id": "a1", "role": "agent", "blocks": [{"type": "text", "text": long()}], "streaming": false, "timestamp": first.timestamp});
    *first = serde_json::from_value::<ChatMessage>(row).expect("a message");
}

#[test]
fn a_press_on_the_job_elsewhere_leads_to_its_card_and_not_to_the_answer() {
    for size in [DESKTOP, PHONE] {
        let mut s = scene(long_chat);
        s.crew.enter(CrewPage::Today);
        let mut rt = as_app(s, size);
        runs(&mut rt);
        update(&mut rt, |s| s.open_job("beans"));
        runs(&mut rt);
        assert_eq!(rt.state.crew.crew_page, CrewPage::Member { id: "bima".into() });
        assert!(card_shows(&rt, size), "in Crew at {size:?}");
    }
}

#[test]
fn a_press_in_code_leads_to_the_card_too() {
    let mut talk = rounds();
    talk[1] = turn(2, "t-bima", "Bima", &json!({"text": long()}));
    talk.extend((7..12).map(|seq| turn(seq, &format!("t-{seq}"), "Nina", &json!({"text": long()}))));
    for size in [DESKTOP, PHONE] {
        let mut s = scene(crew::group_until_away_code_scene);
        room(&mut s, &talk, false);
        s.open_code_page(CrewTab::Activity);
        let mut rt = as_app(s, size);
        runs(&mut rt);
        assert!(!present(&rt, CARD));
        update(&mut rt, |s| s.open_job("beans"));
        runs(&mut rt);
        assert!(card_shows(&rt, size), "in the group's tab at {size:?}");

        // A teammate's chat opens when the computer answered.
        let mut s = live(crew::code_until_away_scene);
        s.open_code_page(CrewTab::Activity);
        let mut rt = as_app(s, size);
        runs(&mut rt);
        update(&mut rt, |s| s.open_job("beans"));
        runs(&mut rt);
        assert!(!present(&rt, CARD));
        let (call, _) = reads(&rt.state, WsRequestType::CrewMemberOpenChat).pop().expect("his chat is asked for");
        let opened = Some(json!({"memberId": "bima", "chatId": CHAT}));
        update(&mut rt, |s| s.apply(Output::Reply { call, result: Ok(opened) }));
        runs(&mut rt);
        assert!(card_shows(&rt, size), "in his chat at {size:?}");
    }
}

fn ends(rt: &Runtime<State>, talk: &str) -> bool {
    rt.scroll_at_bottom(&ui::chat::scroll_key(talk)).expect("a talk that scrolls")
}

#[test]
fn what_is_sent_stands_at_the_end_after_the_way_to_a_card() {
    let (in_crew, in_code): (fn(&mut State), fn(&mut State)) = (crew::until_away_scene, crew::code_until_away_scene);
    for scene_of in [in_crew, in_code] {
        for size in [DESKTOP, PHONE] {
            let mut rt = as_app(live(scene_of), size);
            runs(&mut rt);
            update(&mut rt, |s| s.open_job("beans"));
            runs(&mut rt);
            assert!(card_shows(&rt, size) && !ends(&rt, CHAT), "they look at the card at {size:?}");
            let host = Host::Chat(CHAT.into());
            rt.update(|s, _| {
                s.draft_mut(&host).edit.insert("And on Monday?");
                s.composer_send(&host);
            });
            // A jump: no way through the talk is drawn.
            for _ in 0..4 {
                rt.frame(0.016);
            }
            assert!(rt.state.draft(&host).is_none_or(|draft| draft.edit.text.is_empty()), "it went out");
            assert!(ends(&rt, CHAT), "at {size:?}");
            runs(&mut rt);
            assert!(ends(&rt, CHAT), "and it stays there at {size:?}");
        }
    }
}

#[test]
fn what_is_sent_in_a_group_stands_at_the_end_after_the_way_to_a_card() {
    for size in [DESKTOP, PHONE] {
        let mut rt = as_app(live(crew::group_until_away_scene), size);
        runs(&mut rt);
        update(&mut rt, |s| s.open_job("beans"));
        runs(&mut rt);
        let talk = model::crew_rooms::scope("shop-team");
        assert!(card_shows(&rt, size) && !ends(&rt, &talk), "they look at the card at {size:?}");
        update(&mut rt, |s| s.crew_ui.rooms.group_mut("shop-team").draft.insert("And on Monday?"));
        // A jump: `tap` draws two frames.
        tap(&mut rt, "crew-group-send");
        assert!(ends(&rt, &talk), "at {size:?}");
    }
}

/// Bima's chat with his job near its end: `after` questions and answers stand under the card.
fn job_near_the_end(after: usize) -> State {
    let mut s = scene(crew::until_away_scene);
    let said = s.session.chat.acp.messages.get_mut(CHAT).expect("his chat");
    let begun = said[0].timestamp;
    said.rotate_left(2);
    let under = said.split_off(said.len() - 2 - after * 2);
    let (under, job) = under.split_at(after * 2);
    said.extend(job.iter().chain(under).cloned());
    for (n, message) in said.iter_mut().enumerate() {
        message.timestamp = begun + n as f64 * 60_000.0;
    }
    s
}

#[test]
fn a_card_that_shows_at_the_end_does_not_take_the_talk_off_it() {
    // The card stands in the upper half, from where its middle would be a way up.
    let upper = |rt: &Runtime<State>| {
        let talk = rect(rt, &format!("chat-transcript-{CHAT}"));
        rects(rt, CARD).first().is_some_and(|card| card[1] > talk[1] + 8.0 && card[1] < talk[1] + talk[3] * 0.45)
    };
    let mut seen = 0;
    for after in 0..5 {
        let mut rt = as_app(job_near_the_end(after), DESKTOP);
        runs(&mut rt);
        assert!(ends(&rt, CHAT), "a talk opens at its end");
        if !upper(&rt) {
            continue;
        }
        seen += 1;
        update(&mut rt, |s| s.open_job("beans"));
        runs(&mut rt);
        assert!(ends(&rt, CHAT), "with {after} answers under it");
        update(&mut rt, |s| {
            let said = s.session.chat.acp.messages.get_mut(CHAT).expect("his chat");
            let last = said.last_mut().expect("an answer");
            let row = json!({"id": last.id, "role": "agent", "blocks": [{"type": "text", "text": long()}], "streaming": true, "timestamp": last.timestamp});
            *last = serde_json::from_value::<ChatMessage>(row).expect("a message");
        });
        runs(&mut rt);
        assert!(ends(&rt, CHAT), "and it follows the answer that grows");
    }
    assert!(seen > 0, "one of them has the card in the upper half");
}

/// Who went elsewhere, or waited for long, is not moved when they read the chat later.
#[test]
fn the_way_to_a_card_ends() {
    let mut s = scene(crew::until_away_scene);
    s.crew.enter(CrewPage::Today);
    let mut rt = as_app(s, DESKTOP);
    runs(&mut rt);
    rt.update(|s, _| {
        s.open_job("beans");
        s.open_crew_page(CrewPage::Activity);
    });
    runs(&mut rt);
    update(&mut rt, |s| s.open_member_here("bima"));
    runs(&mut rt);
    assert!(present(&rt, BUTTON) && !card_shows(&rt, DESKTOP), "they went elsewhere");

    let mut s = scene(crew::until_away_scene);
    let said = s.session.chat.acp.messages.remove(CHAT).expect("his chat");
    s.session.chat.loaded.remove(CHAT);
    s.crew.enter(CrewPage::Today);
    let mut rt = as_app(s, DESKTOP);
    runs(&mut rt);
    update(&mut rt, |s| s.open_job("beans"));
    runs(&mut rt);
    rt.frame(11.0);
    assert!(!tells(&rt, "Could not go there"), "the page says itself that it waits");
    update(&mut rt, |s| {
        s.session.chat.acp.messages.insert(CHAT.into(), said);
        s.session.chat.loaded.insert(CHAT.into());
    });
    runs(&mut rt);
    assert!(present(&rt, BUTTON) && !card_shows(&rt, DESKTOP), "it came too late");
}
