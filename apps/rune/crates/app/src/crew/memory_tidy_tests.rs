//! "Ask Mia to tidy up": when it stands in Memory, that it moves nothing, and what a press does.

use model::crew::CrewPage;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::crew::about_state::AboutTab;
use crate::crew::memory_tidy_scenes::{tidied_scene, tidy_scene};
use crate::crew::rooms::NOT_ANSWERED;
use crate::crew_about_tests::about;
use crate::crew_routines_tests::{answer, calls};
use crate::crew_works_tests::{drawn, place, rect};
use crate::sync::CLOSED;
use crate::tests::{present, tap};

const ASK: &str = "crew_member_memory_tidy";
const READ: &str = "crew_member_memory";
const BUTTON: &str = "crew-memory-tidy";
const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONES: [(f32, f32); 2] = [(390.0, 844.0), (320.0, 640.0)];

fn notes(can_tidy: Option<bool>) -> Value {
    let mut out = json!({"notes": [{"id": "a", "text": "Likes concise replies"}], "file": "MEMORY.md", "truncated": false});
    if let Some(can) = can_tidy {
        out["canTidy"] = json!(can);
    }
    out
}

/// Mia's Memory, read from a host that says this.
fn memory(can_tidy: Option<bool>) -> State {
    let mut s = about();
    s.session.status = client::link::Status::Live;
    s.select_about_tab(AboutTab::Memory);
    s.crew_about_tick(None);
    answer(&mut s, READ, Ok(notes(can_tidy)));
    s.crew_about_tick(None);
    s
}

/// The host sends the list again while the page is open.
fn read_again(s: &mut State, can_tidy: bool) {
    s.crew_ui.memory.stale = true;
    s.crew_about_tick(None);
    answer(s, READ, Ok(notes(Some(can_tidy))));
    s.crew_about_tick(None);
}

/// Another tab, and Memory again.
fn back_to_memory(s: &mut State) {
    s.select_about_tab(AboutTab::Job);
    s.crew_about_tick(None);
    s.select_about_tab(AboutTab::Memory);
    s.crew_about_tick(None);
}

fn stands(s: State, size: (f32, f32)) -> bool {
    present(&crate::tests::runtime_with(s, size), BUTTON)
}

fn disabled(rt: &Runtime<State>) -> bool {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(BUTTON) && !e.exiting).expect("the button").disabled
}

fn notice(s: &State) -> (String, String) {
    let toast = s.toasts.visible().last().expect("a notice");
    (toast.title.clone(), toast.description.clone().unwrap_or_default())
}

#[test]
fn it_stands_only_where_the_host_offers_it() {
    for size in [DESKTOP, PHONES[0], PHONES[1]] {
        assert!(stands(memory(Some(true)), size), "{size:?}");
        assert!(!stands(memory(Some(false)), size), "too few notes, {size:?}");
        assert!(!stands(memory(None), size), "an older host, {size:?}");
    }
}

#[test]
fn a_finger_finds_it_and_it_is_whole() {
    for size in PHONES {
        let rt = drawn(tidy_scene, size);
        let [x, _, width, height] = rect(&rt, BUTTON);
        assert!(height >= 44.0 && x >= 0.0 && x + width <= size.0, "{:?} at {size:?}", rect(&rt, BUTTON));
        place(&rt, "Ask Mia to tidy up");
    }
}

#[test]
fn beside_the_list_it_moves_nothing() {
    let card = |s: State| rect(&crate::tests::runtime_with(s, DESKTOP), "crew-memory-card");
    assert_eq!(card(memory(Some(true))), card(memory(Some(false))));
}

#[test]
fn it_neither_comes_nor_goes_while_the_page_is_open() {
    let mut s = memory(Some(false));
    read_again(&mut s, true);
    assert!(!stands(s, PHONES[0]), "the list would jump under a finger");

    let mut s = memory(Some(false));
    read_again(&mut s, true);
    back_to_memory(&mut s);
    assert!(stands(s, PHONES[0]), "it is there the next time");

    let mut s = memory(Some(true));
    read_again(&mut s, false);
    s.ask_to_tidy("mia");
    assert!(calls(&s, ASK).is_empty(), "there is nothing to tidy any more");
    let rt = crate::tests::runtime_with(s, PHONES[0]);
    assert!(present(&rt, BUTTON) && disabled(&rt), "it keeps its place");
}

#[test]
fn a_press_asks_once_and_opens_the_chat() {
    let mut rt = crate::tests::runtime_with(memory(Some(true)), DESKTOP);
    tap(&mut rt, BUTTON);
    let sent = calls(&rt.state, ASK);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, json!({"memberId": "mia"}));
    assert!(sent[0].2.is_some(), "a lost answer does not ask twice");
    rt.state.ask_to_tidy("mia");
    assert_eq!(calls(&rt.state, ASK).len(), 1, "a second press asks nobody");

    let mut s = memory(Some(true));
    s.ask_to_tidy("mia");
    assert!(s.crew_ui.about, "nothing opens before Mia has it");
    answer(&mut s, ASK, Ok(json!({"chatId": "crew-mia"})));
    assert!(!s.crew_ui.about && matches!(&s.crew.crew_page, CrewPage::Member { id } if id == "mia"));
}

#[test]
fn the_answer_takes_nobody_away_from_another_page() {
    let mut s = memory(Some(true));
    s.ask_to_tidy("mia");
    s.select_about_tab(AboutTab::Job);
    answer(&mut s, ASK, Ok(json!({"chatId": "crew-mia"})));
    assert!(s.crew_ui.about && s.crew_ui.about_tab == AboutTab::Job);
}

#[test]
fn a_refusal_is_said_in_plain_words_and_the_page_stays() {
    for (code, title, why) in [
        ("CREW_MEMBER_BUSY", "Mia is at work", "Ask again when Mia is done."),
        ("CREW_CHAT_FAILED", "Could not ask Mia to tidy up", "The chat didn't open. Try again."),
    ] {
        let mut s = memory(Some(true));
        s.ask_to_tidy("mia");
        answer(&mut s, ASK, Err((code, "the member is still working")));
        assert_eq!(notice(&s), (title.to_owned(), why.to_owned()));
        assert!(s.crew_ui.about && s.crew_ui.about_tab == AboutTab::Memory);
        s.ask_to_tidy("mia");
        let sent = calls(&s, ASK);
        assert_eq!(sent.len(), 2, "it can be pressed again");
        assert_ne!(sent[0].2, sent[1].2, "and that is a new request");
    }
}

#[test]
fn a_press_after_a_lost_link_is_the_same_request() {
    let mut s = memory(Some(true));
    s.ask_to_tidy("mia");
    answer(&mut s, ASK, Err((CLOSED, "")));
    assert_eq!(notice(&s).1, NOT_ANSWERED);
    s.ask_to_tidy("mia");
    let sent = calls(&s, ASK);
    assert_eq!((sent.len(), &sent[0].2), (2, &sent[1].2), "Mia may have it already");
}

#[test]
fn a_crew_that_is_only_to_read_asks_nobody() {
    let mut s = memory(Some(true));
    s.crew.read_only = true;
    s.ask_to_tidy("mia");
    assert!(calls(&s, ASK).is_empty());
    assert!(disabled(&crate::tests::runtime_with(s, DESKTOP)));
}

/// As a message of the person it would let Raka change what the person wrote.
#[test]
fn a_tidying_that_failed_is_not_sent_again_as_a_message() {
    let mut s = crate::crew_groups_tests::live(tidied_scene);
    assert!(s.last_turn("crew-raka").is_some_and(|message| message.id == "turn:notes-tidy-1"));
    assert_eq!(s.last_user_blocks("crew-raka"), None);
    let messages = s.session.chat.acp.messages.get_mut("crew-raka").expect("the chat");
    messages.retain(|message| message.id != "turn:notes-tidy-1");
    assert!(s.last_user_blocks("crew-raka").is_some(), "their own message can");
}

#[test]
fn what_was_tidied_stands_under_the_answer_with_an_undo_each() {
    for size in [DESKTOP, PHONES[0], PHONES[1]] {
        let rt = drawn(tidied_scene, size);
        place(&rt, "Changed 3 notes, forgot 5");
        for n in 0..9 {
            assert!(present(&rt, &format!("crew-remembered-undo-t{n}")), "change {n} at {size:?}");
        }
        let was = place(&rt, "It was “The shop's photos are on the shared drive”.");
        assert!(was[0] + was[2] <= size.0, "all of it is on the screen at {size:?}: {was:?}");
    }
}
