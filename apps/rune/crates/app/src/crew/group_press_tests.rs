//! A card in a teammate's answer in a group: its button sends its words to that group, and what it
//! opens stays open.

use client::link::Status;
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use crate::chat_cards::SETTING;
use crate::crew_rooms_tests::{draft, says, update};
use crate::crew_routines_tests::{answer, calls};
use crate::crew::take_back::LastMessage;
use crate::tests::{present, runtime_with};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "shop-team";
const SEND: &str = "crew_group_send";
const WORDS: &str = "Do the first one";
const CARD: &str = "Two ways.\n\n```openui\nroot = Col([Button(\"Go\", @ToAssistant(\"Do the first one\")), Select($size, [\"Small\", \"Large\"], \"Size\")])\n$size = \"Small\"\n```\n";
const DIALOG: &str = "```openui\nroot = Stack([Button(\"Open\", Action([@Set($open, true)])), Modal(\"Sure?\", $open, [TextContent(\"Inside\"), Button(\"Yes\", Action([@ToAssistant(\"Do the first one\")]))])])\n$open = false\n```\n";

/// The page of the group, where `name` answered with `text`.
fn page(name: &str, text: &str, takes_mark: bool) -> Value {
    let entries = json!([
        {"kind": "message", "id": "m1", "seq": 1, "rev": 1, "at": 1, "text": "How?", "mentions": []},
        {"kind": "turn", "id": "t1", "seq": 2, "rev": 2, "requestId": "m1", "memberId": name.to_lowercase(), "memberName": name,
         "cause": "message", "state": "done", "chatId": format!("crew-{}", name.to_lowercase()), "chatTurnId": "crew-t1",
         "createdAt": 2, "startedAt": 2, "finishedAt": 3, "text": text},
    ]);
    json!({"groupId": GROUP, "entries": entries, "hasMore": false, "canTakeBack": true, "takesFiles": true, "takesNewTopic": true,
           "takesWrittenBy": takes_mark})
}

fn open(page: &Value) -> State {
    let mut s = State::default();
    crew::group_empty_scene(&mut s);
    s.session.status = Status::Live;
    s.set_setting(SETTING, json!(true));
    s.crew_room_watched("group:shop-team", page, false);
    let saved = &mut s.crew_ui.rooms.group_mut(GROUP).saved;
    saved.key = Some("crew/group-draft/shop-team".into());
    saved.stored = Some(String::new());
    s.session.sync.sent.clear();
    s
}

fn drawn(s: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_with(s, size);
    update(&mut rt, |_| {});
    rt
}

fn shown(rt: &Runtime<State>, is: impl Fn(&ElementInfo) -> bool) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && is(e))
}

/// A press, and the ticks of the frames after it.
fn press(rt: &mut Runtime<State>, what: &str) {
    let found = shown(rt, |e| e.text.as_deref() == Some(what) || e.role == "combobox" && e.label.as_deref() == Some(what));
    let [x, y, w, h] = found.unwrap_or_else(|| panic!("{what} is drawn")).rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    for _ in 0..3 {
        update(rt, |s| {
            s.cards_tick(s.now);
        });
    }
}

fn sent(s: &State) -> Vec<Value> {
    calls(s, SEND).into_iter().map(|(_, payload, _)| payload).collect()
}

fn notices(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|toast| toast.title.clone()).collect()
}

#[test]
fn a_press_sends_its_words_to_the_group_and_to_who_drew_it() {
    for size in [DESKTOP, PHONE] {
        let mut s = open(&page("Raka", CARD, true));
        s.crew_ui.rooms.group_mut(GROUP).draft.insert("half a thought");
        let mut rt = drawn(s, size);
        press(&mut rt, "Go");
        assert_eq!(notices(&rt.state), [""; 0]);
        let expected = json!({"groupId": GROUP, "text": WORDS, "mentions": ["raka"], "writtenBy": "ai"});
        assert_eq!(sent(&rt.state), [expected]);
        assert_eq!(draft(&rt.state), "half a thought");

        let posted = json!({"kind": "message", "id": "m2", "seq": 3, "rev": 3, "at": 4, "text": WORDS, "mentions": ["raka"], "writtenBy": "ai"});
        update(&mut rt, |s| answer(s, SEND, Ok(json!({"entries": [posted]}))));
        assert!(says(&rt, WORDS), "it stands in the group");
        assert_eq!(draft(&rt.state), "half a thought");
    }
}

#[test]
fn what_a_card_opens_in_a_group_stays_open() {
    let mut rt = drawn(open(&page("Raka", CARD, true)), DESKTOP);
    press(&mut rt, "Size");
    assert!(says(&rt, "Large"), "the list is open");

    let mut rt = drawn(open(&page("Raka", DIALOG, true)), DESKTOP);
    press(&mut rt, "Open");
    assert!(says(&rt, "Sure?"), "the dialog is open");
    press(&mut rt, "Yes");
    assert_eq!(sent(&rt.state).len(), 1, "a button in it sends as one in the card does");
}

const REFUSED: (&str, &str) = ("CREW_WRITE_FAILED", "the disk is full");

fn open_card(takes_mark: bool) -> State {
    open(&page("Raka", CARD, takes_mark))
}

fn live_tick(s: &mut State) {
    let now = s.now;
    s.crew_outbox_tick(now);
}

/// A press whose answer was lost or a refusal.
fn pressed(mut s: State, answered: (&str, &str)) -> State {
    s.press_in_group(GROUP, "raka", WORDS.to_owned(), &mut rune::Tx::default());
    answer(&mut s, SEND, Err(answered));
    s
}

#[test]
fn an_older_computer_is_not_given_the_words_as_the_persons_own() {
    let mut rt = drawn(open_card(false), DESKTOP);
    press(&mut rt, "Go");
    assert!(sent(&rt.state).is_empty());
    let notice = rt.state.toasts.visible().last().expect("a notice").clone();
    assert!(notice.description.is_some_and(|words| words.contains("Update Troupe on your computer")));
}

#[test]
fn a_card_of_somebody_who_left_writes_to_the_group() {
    let mut rt = drawn(open(&page("Leo", CARD, true)), DESKTOP);
    press(&mut rt, "Go");
    assert_eq!(sent(&rt.state)[0]["mentions"], json!([]));
}

#[test]
fn a_button_is_off_where_nobody_can_write() {
    let can = |s: &State, group: &str, member: &str| s.group_takes_press(group, member);
    let mut s = open_card(true);
    assert!(can(&s, GROUP, "raka"));
    assert!(!can(&s, "month-end", "bima"), "its talk is not read yet");
    s.crew_ui.groups.view_only = true;
    assert!(!can(&s, GROUP, "raka"));
    let mut rt = drawn(s, DESKTOP);
    press(&mut rt, "Go");
    assert_eq!((sent(&rt.state).len(), notices(&rt.state).len()), (0, 0));
    press(&mut rt, "Size");
    assert!(says(&rt, "Large"), "what sends nothing still works");

    let mut s = open_card(true);
    let groups = s.crew.groups.iter_mut().filter(|group| group.id == GROUP);
    groups.for_each(|group| group.lead = None);
    assert!(can(&s, GROUP, "raka") && !can(&s, GROUP, "leo"), "nobody would get what a card of Leo says");
}

#[test]
fn words_that_were_refused_come_to_the_box_and_keep_the_mark() {
    let mut s = pressed(open_card(true), REFUSED);
    assert_eq!(draft(&s), format!("Raka {WORDS}"));
    assert!(s.crew_ui.rooms.group(GROUP).is_some_and(|room| room.error.is_some()));
    assert!(s.send_group_message(GROUP));
    let expected = json!({"groupId": GROUP, "text": format!("@Raka {WORDS}"), "mentions": ["raka"], "writtenBy": "ai"});
    assert_eq!(sent(&s)[1], expected);
    answer(&mut s, SEND, Ok(json!({"entries": []})));
    assert_eq!(draft(&s), "");

    // The next message is the person's own.
    s.crew_ui.rooms.group_mut(GROUP).draft.insert("Thanks");
    assert!(s.send_group_message(GROUP));
    assert!(sent(&s)[2].get("writtenBy").is_none());
}

#[test]
fn words_that_were_refused_are_offered_over_others_and_keep_the_mark_once_changed() {
    let mut s = open_card(true);
    s.crew_ui.rooms.group_mut(GROUP).draft.insert("My own");
    let mut s = pressed(s, REFUSED);
    assert_eq!(draft(&s), "My own");
    let marked = |s: &State| s.crew_ui.rooms.group(GROUP).is_some_and(|room| room.is_of_ai(&room.draft.text));
    assert!(!marked(&s), "what is offered is not in the message yet");
    s.add_words_back(GROUP);
    assert!(draft(&s).starts_with("My own") && draft(&s).ends_with(WORDS));
    assert!(marked(&s));
    let draft = &mut s.crew_ui.rooms.group_mut(GROUP).draft;
    draft.clear();
    draft.insert("Please do the first one tomorrow");
    assert!(marked(&s), "some of it is left");
    s.crew_ui.rooms.group_mut(GROUP).draft.replace_text("Something else");
    assert!(!marked(&s));
}

/// The host runs a command it was given twice once, so nothing is posted twice.
#[test]
fn a_press_that_the_link_dropped_goes_out_again_as_the_same_one() {
    let mut s = pressed(open_card(true), (crate::sync::CLOSED, "closed"));
    assert_eq!((draft(&s), notices(&s).len()), ("", 0));
    live_tick(&mut s);
    live_tick(&mut s);
    let all = calls(&s, SEND);
    assert_eq!(all.len(), 2);
    assert_eq!((&all[0].1, &all[0].2), (&all[1].1, &all[1].2));
}

#[test]
fn a_press_that_is_taken_back_keeps_the_mark_and_who_gets_it() {
    for pressed in [LastMessage::TakeBack, LastMessage::StopAndEdit(Vec::new())] {
        let mut s = open_card(true);
        let waiting = json!([
            {"kind": "message", "id": "m2", "seq": 3, "rev": 3, "at": 4, "text": WORDS, "mentions": ["raka"], "writtenBy": "ai"},
            {"kind": "turn", "id": "t2", "seq": 4, "rev": 4, "requestId": "m2", "memberId": "raka", "memberName": "Raka",
             "cause": "message", "state": "queued", "createdAt": 4},
        ]);
        s.crew_room_watched("group:shop-team", &json!({"groupId": GROUP, "entries": waiting}), true);
        s.press_last_message(GROUP, &pressed);
        match pressed {
            LastMessage::TakeBack => s.take_back_answered(GROUP, "m2", Ok(Some(json!({"takenBack": true})))),
            _ => s.give_words_back(GROUP),
        }
        assert_eq!(draft(&s), format!("Raka {WORDS}"), "{pressed:?}");
        assert!(s.send_group_message(GROUP));
        assert_eq!(sent(&s)[0]["writtenBy"], "ai");
    }
}

#[test]
fn a_table_of_an_answer_in_a_group_stays_full_window() {
    let mut rt = drawn(open(&page("Raka", "| A | B |\n| - | - |\n| one | two |\n", true)), DESKTOP);
    crate::tests::tap(&mut rt, "table-fullscreen");
    update(&mut rt, |s| {
        s.table_zoom_tick();
    });
    assert!(rt.state.overlays.is_open(ui::markdown::TABLE_ZOOM));
    assert!(present(&rt, "table-fullscreen"));
    update(&mut rt, |s| {
        s.crew.enter(model::crew::CrewPage::Group { id: "month-end".into() });
        s.table_zoom_tick();
    });
    assert!(!rt.state.overlays.is_open(ui::markdown::TABLE_ZOOM), "it closes with its talk");
}
