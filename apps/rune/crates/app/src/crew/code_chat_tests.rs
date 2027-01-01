//! Every chat of a teammate looks like one product: the same person over each answer, in Crew and in
//! Code, and a message box only where somebody can write.

use client::ws::Output;
use model::acp::window::{HISTORY_TAIL_MESSAGES, MAX_LIVE_WINDOW_MESSAGES};
use model::crew::CrewPage;
use model::workspace::Event;
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::chat_follows_tests::hear;
use crate::chat_restore::RESTORE_WATCHDOG_S;
use crate::chat_restore_tests::{read_of, reads, row};
use crate::crew::apart_scenes::{ASKED, BEFORE, IDEAS};
use crate::crew::code_scenes::group_tab;
use crate::crew::code_tab_scenes::in_code;
use crate::host::Host;
use crate::tests::{present, runtime_with, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const OWN: &str = "crew-bima";
const RAKAS: &str = "shop-raka";
const RUN: &str = "run-sweep";

/// One kind of chat: how it opens in Crew and in Code, whose it is, what they said in it, and
/// whether the person can write in it.
struct Kind {
    crew: fn(&mut State),
    code: fn(&mut State),
    chat: &'static str,
    name: &'static str,
    said: &'static str,
    writes: bool,
}

const KINDS: [Kind; 8] = [
    Kind {
        crew: crew::apart_scene,
        code: crew::apart_code_scene,
        chat: OWN,
        name: "Bima",
        said: "Rp 1.840.000, most of it for the 200 g bags.",
        writes: true,
    },
    Kind {
        crew: |s| apart(s, crew::apart_scene, ASKED),
        code: |s| apart_in_code(s, crew::apart_scene, ASKED),
        chat: ASKED,
        name: "Bima",
        said: "Yes, Toko Rasa paid it on Thursday.",
        writes: false,
    },
    Kind {
        crew: |s| apart(s, crew::apart_earlier_scene, BEFORE),
        code: |s| apart_in_code(s, crew::apart_earlier_scene, BEFORE),
        chat: BEFORE,
        name: "Bima",
        said: "Rp 61.000, with the bag and the label.",
        writes: false,
    },
    Kind {
        crew: |s| apart(s, crew::apart_scene, IDEAS),
        code: |s| apart_in_code(s, crew::apart_scene, IDEAS),
        chat: IDEAS,
        name: "Bima",
        said: "Two invoices are late: 0398 and 0405.",
        writes: false,
    },
    // Their work for a group, over the group's page.
    Kind {
        crew: crew::work_scene,
        code: |s| {
            group_tab(s, crew::work_scene);
            s.open_work(RAKAS, Some("t-raka"));
        },
        chat: RAKAS,
        name: "Raka",
        said: "I have the photo and Bima's cap.",
        writes: false,
    },
    // The same chat by itself.
    Kind {
        crew: |s| apart(s, crew::work_scene, RAKAS),
        code: |s| apart_in_code(s, crew::work_scene, RAKAS),
        chat: RAKAS,
        name: "Raka",
        said: "I have the photo and Bima's cap.",
        writes: false,
    },
    Kind {
        crew: crew::routine_chat_scene,
        code: |s| apart_in_code(s, crew::routine_chat_scene, RUN),
        chat: RUN,
        name: "Mia",
        said: "Here is a draft. Would you like me to adjust the tone before you send it?",
        writes: true,
    },
    Kind {
        crew: crew::apart_left_scene,
        code: |s| apart_in_code(s, crew::apart_left_scene, ASKED),
        chat: ASKED,
        name: "Bima, left the crew",
        said: "Yes, Toko Rasa paid it on Thursday.",
        writes: false,
    },
];

fn apart(s: &mut State, scene: fn(&mut State), chat: &str) {
    scene(s);
    s.open_chat_alone(chat);
}

fn apart_in_code(s: &mut State, scene: fn(&mut State), chat: &str) {
    in_code(s, scene);
    s.open_chat_alone(chat);
}

fn drawn(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    runtime_with(s, size)
}

fn here(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    here(rt).iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// The person over the answers, in the parts of the talk whose key starts with `part`: each name and
/// time there, and whether a face of `side` stands with them.
fn tellers(rt: &Runtime<State>, part: &str, side: f32) -> (Vec<String>, bool) {
    let all: Vec<ElementInfo> = here(rt).into_iter().filter(|e| e.path.contains(part)).collect();
    let time = |words: &str| words.len() == 5 && words.as_bytes()[2] == b':';
    let times = all.iter().filter(|e| e.text.as_deref().is_some_and(time)).count();
    let names: Vec<String> = all.iter().filter_map(|e| e.text.clone()).collect();
    let face = all.iter().any(|e| (e.rect[2] - side).abs() < 0.5 && (e.rect[3] - side).abs() < 0.5);
    (names, face && times > 0)
}

#[test]
fn every_chat_of_a_teammate_has_their_face_their_name_and_a_box_only_to_write_in() {
    for size in [DESKTOP, PHONE] {
        for kind in &KINDS {
            let Kind { chat, name, said, writes, .. } = *kind;
            for (code, scene) in [(false, kind.crew), (true, kind.code)] {
                let at = format!("{chat} of {name}, in Code: {code}, at {size:?}");
                let rt = drawn(scene, size);
                assert_eq!(rt.state.in_crew(), !code, "{at}");
                assert_eq!(rt.state.crew_member_for_chat(chat).is_some(), !code, "who draws it: {at}");
                assert!(says(&rt, said), "{at}");

                let (part, side) = if code { ("speaker-", 20.0) } else { ("crew-said-", 32.0) };
                let (names, face) = tellers(&rt, part, side);
                assert!(names.iter().any(|words| words == name), "{names:?}: {at}");
                assert!(face, "a face and a time: {at}");

                assert_eq!(present(&rt, &format!("composer-dock-{chat}")), writes, "{at}");
                assert_eq!(present(&rt, &format!("work-dock-{chat}")), !writes, "{at}");
                assert_eq!(says(&rt, "You can only read this."), !writes, "{at}");
            }
        }
    }
}

/// Crew's own type, and what was said under the name of who said it.
#[test]
fn crew_reads_the_same_in_every_chat() {
    for (size, type_) in [(DESKTOP, (16.0, 24.0)), (PHONE, (15.0, 22.0))] {
        for Kind { crew, chat, name, said, .. } in &KINDS {
            let rt = drawn(*crew, size);
            let all = here(&rt);
            let words = all.iter().rfind(|e| e.path.contains("crew-said-") && e.text.as_deref().is_some_and(|text| text.contains(*said)));
            let words = words.unwrap_or_else(|| panic!("{said} in {chat}"));
            let style = words.text_style.as_ref().expect("a text style");
            assert_eq!((style.size, style.line_height), type_, "{chat} at {size:?}");
            let over = all.iter().rfind(|e| e.path.contains("crew-said-") && e.text.as_deref() == Some(*name));
            let over = over.expect("the name").rect;
            assert!((over[0] - words.rect[0]).abs() < 1.0 && over[1] < words.rect[1], "{over:?} over {:?}", words.rect);
        }
    }
}

/// Work that is only to read shows its steps, and a press folds them. Crew lets the teammate tell
/// it, and Code names them.
#[test]
fn what_they_did_is_open_where_the_work_is_only_to_read() {
    const STEP: &str = "read Stok!A1:F40";
    for size in [DESKTOP, PHONE] {
        let mut rt = drawn(crew::work_scene, size);
        assert!(says(&rt, "What I did · 2 steps") && says(&rt, STEP));
        tap_settled(&mut rt, "crew-steps-shop-raka-sheet");
        assert!(says(&rt, "What I did · 2 steps") && !says(&rt, STEP));

        let rt = drawn(KINDS[4].code, size);
        assert!(says(&rt, "What Raka did") && !says(&rt, "What I did"));
        // In their own chat the steps are folded.
        let rt = drawn(crew::simple_scene, size);
        assert!(says(&rt, "What I did") && !says(&rt, "Search customer orders"));
    }
}

#[test]
fn a_routines_chat_has_the_teammates_box_with_words_of_its_own() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::routine_chat_scene, size);
        assert!(says(&rt, "Goes to Mia, in this chat") && !says(&rt, "You can only read this."));
        let rt = drawn(crew::routine_chat_closed_scene, size);
        assert!(says(&rt, "This chat was closed. Write to go on.") && !says(&rt, "Mia's chat"));
    }
}

#[test]
fn a_chat_with_nothing_in_it_says_so_and_offers_nothing() {
    let mut s = State::default();
    crew::apart_scene(&mut s);
    s.session.chat.acp.messages.insert(ASKED.into(), Vec::new());
    s.open_chat_alone(ASKED);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Nothing here yet.") && !present(&rt, "crew-talk-idea-0"));
}

/// A chat of Bima's that is here from its last page on, which is shorter than the window.
fn cut_short() -> State {
    let mut s = State::default();
    crew::apart_scene(&mut s);
    s.session.host = Some(Host::quiet());
    let held = &mut s.session.chat;
    held.loaded.remove(ASKED);
    held.acp.sessions.remove(ASKED);
    held.acp.messages.remove(ASKED);
    s.restore_chat(ASKED);
    let call = read_of(&s, ASKED).expect("its history is read");
    // As many as are read at once, and most of them are thoughts, which nobody sees.
    let last = HISTORY_TAIL_MESSAGES as u64;
    let role = |n: u64| if n == 1 { "user" } else if n == last { "agent" } else { "thought" };
    let messages: Vec<Value> = (1..=last).map(|n| row(&format!("m{n}"), role(n), n)).collect();
    let metadata = json!({"id": ASKED, "crew": true, "agentId": "assistant", "cwd": "/work", "lastSeq": last, "logEpoch": "e1", "turnActive": false});
    hear(&mut s, Output::Reply { call, result: Ok(Some(json!({"metadata": metadata, "messages": messages}))) });
    s.session.chat.loaded.insert(ASKED.to_owned());
    assert!(s.session.chat.acp.history_cut(ASKED) && !s.session.chat.acp.loading_older(ASKED));
    s.open_chat_alone(ASKED);
    s
}

/// A page can be shorter than the window, so nobody has to scroll for the ones before it.
#[test]
fn older_messages_are_read_while_the_top_is_in_view() {
    let mut rt = runtime_with(cut_short(), DESKTOP);
    rt.settle_all();
    rt.frame(0.1);
    assert!(rt.state.session.chat.acp.loading_older(ASKED));
    assert!(says(&rt, "Loading earlier messages"));
}

/// The top stays in view then, and every poll looks at it.
#[test]
fn a_page_that_brings_nothing_is_asked_for_again_only_from_the_top() {
    let mut s = cut_short();
    let pages = |s: &State| reads(s, WsRequestType::GetSessionPayloadBefore).len();
    assert!(s.talk_near_top(ASKED, true));
    assert_eq!(pages(&s), 1);
    let (call, _) = reads(&s, WsRequestType::GetSessionPayloadBefore).pop().expect("the page before");
    let nothing = json!({"metadata": {"id": ASKED, "lastSeq": 50}, "messages": [], "exhausted": false});
    hear(&mut s, Output::Reply { call, result: Ok(Some(nothing)) });
    assert!(s.session.chat.acp.history_cut(ASKED) && !s.session.chat.acp.loading_older(ASKED));
    for now in 1..4 {
        s.crew_talk_tick(f64::from(now));
    }
    assert_eq!(pages(&s), 1, "nobody asked for it again");
    s.talk_near_top(ASKED, false);
    assert!(s.talk_near_top(ASKED, true), "the person came back to the top");
    assert_eq!(pages(&s), 2);
}

#[test]
fn what_was_read_back_goes_once_the_end_is_in_view_again() {
    let mut s = cut_short();
    let long: Vec<Value> = (0..MAX_LIVE_WINDOW_MESSAGES as u64 + 40).map(|n| row(&format!("back-{n}"), "agent", n)).collect();
    s.session.chat.acp.messages.insert(ASKED.into(), serde_json::from_value(json!(long)).expect("messages"));
    let here = |s: &State| s.session.chat.acp.messages[ASKED].len();
    let there_and_back = |s: &mut State| {
        s.talk_at_end(ASKED, false);
        s.talk_at_end(ASKED, true);
    };
    s.crew_ui.talk.near_top = Some(ASKED.into());
    there_and_back(&mut s);
    assert_eq!(here(&s), MAX_LIVE_WINDOW_MESSAGES + 40, "the top is in view too, so it would be read again");
    s.crew_ui.talk.near_top = None;
    there_and_back(&mut s);
    assert_eq!(here(&s), MAX_LIVE_WINDOW_MESSAGES);
}

/// Who only reads a chat still answers what it asks, also when its messages did not come.
#[test]
fn a_chat_that_did_not_open_still_shows_what_it_asks() {
    let asks = |failed: bool| {
        let mut s = State::default();
        crew::apart_asks_scene(&mut s);
        s.open_chat_alone(ASKED);
        s.session.host = Some(Host::quiet());
        let held = &mut s.session.chat;
        held.loaded.remove(ASKED);
        held.acp.sessions.remove(ASKED);
        held.acp.messages.remove(ASKED);
        held.acp.pending_permissions.clear();
        s.restore_chat(ASKED);
        let gives_up = s.now + RESTORE_WATCHDOG_S;
        assert!(!failed || s.restore_tick(gives_up).0);
        s
    };
    let on_its_way = asks(false);
    assert!(on_its_way.crew_ask(ASKED).is_some() && on_its_way.crew_dock_request(ASKED).is_none(), "it will stand in the talk");
    let s = asks(true);
    assert!(s.crew_dock_request(ASKED).is_some(), "over the foot");
    for size in [DESKTOP, PHONE] {
        let rt = runtime_with(asks(true), size);
        assert!(present(&rt, "crew-approval-perm-bima") && says(&rt, "Bima needs you"), "{size:?}");
    }
}

/// A phone's header names the teammate and has the ways on in its menu, so no card is over the chat.
#[test]
fn a_phone_has_the_ways_of_the_card_in_the_headers_menu() {
    let mut rt = drawn(crew::code_working_scene, PHONE);
    assert!(present(&rt, "phone-member-face") && !present(&rt, "code-crew-card-mia") && !present(&rt, "code-crew-card-state"));
    tap_settled(&mut rt, "phone-more-button");
    assert!(says(&rt, "About Mia") && says(&rt, "Open in Crew"));
    tap_settled(&mut rt, "more-open-in-crew");
    assert!(rt.state.in_crew() && rt.state.crew.crew_page == CrewPage::Member { id: "mia".into() });

    // Work that is only to read leads to who does it, and has a way of its own to their chat.
    let mut rt = drawn(KINDS[1].code, PHONE);
    tap_settled(&mut rt, "phone-more-button");
    assert!(says(&rt, "About Bima") && !present(&rt, "more-open-in-crew"));
    // Nothing opens somebody who left.
    let mut rt = drawn(KINDS[7].code, PHONE);
    tap_settled(&mut rt, "phone-more-button");
    assert!(!present(&rt, "more-about-member"));
}

#[test]
fn a_phone_says_over_the_chat_only_what_is_unusual() {
    assert!(!present(&drawn(crew::code_working_scene, PHONE), "code-crew-card-state"));
    let rt = drawn(crew::code_unasked_scene, PHONE);
    assert!(says(&rt, "Without asking"));
    let line = here(&rt).into_iter().find(|e| e.key.as_deref() == Some("code-crew-card-state")).expect("the line").rect;
    assert!(line[3] <= 36.5, "one line: {line:?}");
}

/// In half a window the card has two lines, however many tags there are: who it is with the ways on,
/// then what they run on.
#[test]
fn the_card_never_takes_three_lines() {
    let mut s = State::default();
    crew::code_activity_narrow_scene(&mut s);
    for raka in s.crew.members.iter_mut().filter(|m| m.id == "raka") {
        raka.name = "Raka from the roastery".into();
        raka.rest.insert("mcpServers".into(), json!(["gmail", "sheets"]));
    }
    let mut rt = runtime_with(s, (1024.0, 768.0));
    rt.settle_all();
    rt.frame(0.1);
    let at = |key: &str| here(&rt).into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    let (card, tags) = (at("code-crew-card-raka"), at("code-crew-card-tags"));
    let (about, more) = (at("code-crew-card-about-button"), at("code-crew-card-more-raka"));
    assert!(card[3] < 90.0 && tags[3] < 24.5, "two lines: {card:?} {tags:?}");
    assert!((about[1] - more[1]).abs() < 1.0 && about[1] + about[3] <= tags[1] && more[0] + more[2] <= card[0] + card[2], "{about:?} {more:?}");
    let asks = at("crew-asks-tag");
    assert!(asks[2] > 24.0 && asks[0] + asks[2] <= card[0] + card[2] - 11.5, "the last one stays in the card: {asks:?} {card:?}");
    // "About" keeps its name for who points at it or cannot see it.
    let label = here(&rt).into_iter().find(|e| e.key.as_deref() == Some("code-crew-card-about-button")).and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("About Raka from the roastery"));
}

/// A tab that comes back has no layout yet, so its pane tells how wide the card is.
#[test]
fn the_card_has_its_place_in_the_first_frame_of_a_tab_that_comes_back() {
    let mut s = State::default();
    crew::code_group_beside_scene(&mut s);
    let leaf = model::workspace::leaves(s.session.workspace.root())[0].clone();
    let chat = leaf.active_tab_id.clone().expect("Mia's chat");
    s.session.workspace.step(Event::SetActivePane(leaf.id.clone()));
    s.open_group_here("month-end");
    let front = |s: &mut State, tab: &str| {
        s.session.workspace.step(Event::SetActiveTab(leaf.id.clone(), tab.to_owned()));
    };
    let group = model::workspace::leaves(s.session.workspace.root())[0].active_tab_id.clone().expect("the group");
    assert_ne!(group, chat);
    front(&mut s, &chat);

    let mut rt = runtime_with(s, (1024.0, 768.0));
    let settle = |rt: &mut Runtime<State>| {
        rt.settle_all();
        rt.frame(0.1);
    };
    settle(&mut rt);
    // The card, its second line, and the talk under it.
    let talk = ui::chat::scroll_key("crew-mia");
    let places = |rt: &Runtime<State>| {
        let at = |key: &str| here(rt).into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect);
        [at("code-crew-card-mia"), at("code-crew-card-tags"), at(&talk)]
    };
    let before = places(&rt);
    assert!(before.iter().all(Option::is_some), "two lines: {before:?}");
    rt.update_if(|s, _| {
        front(s, &group);
        true
    });
    settle(&mut rt);
    assert_eq!(places(&rt), [None; 3]);
    rt.update_if(|s, _| {
        front(s, &chat);
        true
    });
    rt.frame(0.016);
    assert_eq!(places(&rt), before);
}
