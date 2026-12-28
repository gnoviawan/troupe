use rune::{Runtime, TextEdit};
use serde_json::json;

use crate::composer::Host;
use crate::crew_routines_tests::{answer, calls};
use crate::tests::{present, runtime_with, tap};
use crate::{crew, State};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const GROUP: &str = "shop-team";
const CHAT: &str = "crew-mia";
const STOP: &str = "crew_turn_stop";

fn scene(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s.session.sync.sent.clear();
    // The field takes words once there is a host.
    s.session.host = Some(crate::host::Host::quiet());
    s
}

fn drawn(of: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    runtime_with(scene(of), size)
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

fn write(s: &mut State, words: &str) {
    let host = Host::Chat(CHAT.into());
    s.draft_mut(&host).edit = TextEdit::new(words).rich();
    s.composer_send(&host);
}

fn waiting(s: &State) -> usize {
    s.session
        .chat
        .acp
        .prompt_queues
        .get(CHAT)
        .map_or(0, Vec::len)
}

#[test]
fn a_teammates_box_says_what_their_chat_does_with_the_words() {
    let cases: [(fn(&mut State), &str); 3] = [
        (crew::simple_scene, "Goes to Mia"),
        (crew::working_scene, "Mia is working. What you send waits."),
        (
            crew::stopped_scene,
            "Mia's chat was closed. Write to go on.",
        ),
    ];
    for (of, words) in cases {
        assert!(says(&drawn(of, DESKTOP), words), "{words}");
        assert!(says(&drawn(of, PHONE), words), "{words} on a phone");
    }
}

#[test]
fn a_closed_chat_is_one_quiet_line_and_a_failed_one_offers_to_try_again() {
    let rt = drawn(crew::stopped_scene, DESKTOP);
    assert!(!present(&rt, "chat-stopped-crew-mia") && !present(&rt, "chat-error-crew-mia"));
    let rt = drawn(crew::stopped_failed_scene, DESKTOP);
    assert!(says(&rt, "Mia's chat didn't open.") && says(&rt, "Try again"));
    assert!(!says(&rt, "AcpTransportError") && !says(&rt, "Resume"));
}

#[test]
fn a_message_opens_a_chat_that_failed_and_waits_for_it() {
    let mut s = scene(crew::stopped_failed_scene);
    write(&mut s, "Are you there?");
    assert!(s.chat_reopening(CHAT));
    assert_eq!(waiting(&s), 1, "the words are kept until the chat is open");
    assert!(
        !present(&runtime_with(s, DESKTOP), "chat-error-crew-mia"),
        "the old failure is over"
    );
}

#[test]
fn nothing_opens_a_chat_when_nothing_is_written() {
    let mut s = scene(crew::stopped_failed_scene);
    write(&mut s, "  ");
    assert!(!s.chat_reopening(CHAT));
    assert_eq!(waiting(&s), 0);
}

#[test]
fn what_waits_for_a_busy_teammate_can_be_taken_back() {
    let rt = drawn(crew::member_queued_scene, DESKTOP);
    assert!(says(&rt, "2 waiting") && says(&rt, "the grinder arrived in one piece"));
    assert!(rt
        .elements()
        .iter()
        .any(|e| e.label.as_deref() == Some("Take back")));
}

#[test]
fn a_teammates_box_has_no_ai_and_no_connectors() {
    for size in [DESKTOP, PHONE] {
        let rt = drawn(crew::simple_scene, size);
        for part in ["agent", "mode", "connectors"] {
            assert!(
                !present(&rt, &format!("composer-chat-crew-mia-{part}")),
                "{part}"
            );
        }
    }
}

#[test]
fn a_group_and_a_teammate_have_the_same_box_in_the_same_place() {
    for size in [PHONE, DESKTOP] {
        let mia = rect(
            &drawn(crew::simple_scene, size),
            "composer-chat-crew-mia-tray",
        );
        let shop = rect(&drawn(crew::group_empty_scene, size), "crew-group-composer");
        let (mia_ends, shop_ends) = (mia[1] + mia[3], shop[1] + shop[3]);
        assert!(
            (mia_ends - shop_ends).abs() < 1.0,
            "{size:?}: they end at {mia_ends} and {shop_ends}"
        );
        assert!(
            (mia[3] - shop[3]).abs() < 1.5,
            "{size:?}: as tall as each other: {mia:?} {shop:?}"
        );
    }
    let wide = rect(
        &drawn(crew::simple_scene, DESKTOP),
        "composer-chat-crew-mia-tray",
    );
    assert!(
        (wide[2] - 680.0).abs() < 1.5,
        "as wide as her words: {wide:?}"
    );
}

#[test]
fn a_groups_line_follows_the_draft() {
    let mut rt = drawn(crew::group_empty_scene, DESKTOP);
    assert!(says(&rt, "Nina picks who answers"));
    for (who, words) in [("raka", "Goes to Raka"), ("mia", "Goes to Raka and Mia")] {
        rt.update_if(|s, _| {
            s.crew_ui.rooms.group_mut(GROUP).draft.insert("@");
            s.pick_group_mention(GROUP, who);
            true
        });
        rt.frame(0.1);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(words)),
            "{words}"
        );
    }
    assert!(!says(&rt, "picks who answers"));
}

#[test]
fn a_file_for_a_group_is_answered_in_words_until_the_draft_changes() {
    let mut rt = drawn(crew::group_empty_scene, DESKTOP);
    let only = model::crew_box_words::ONLY_WORDS;
    assert!(!says(&rt, only));
    tap(&mut rt, "crew-group-add");
    assert!(says(&rt, only));
    tap(&mut rt, "crew-group-field");
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("Hi".into()),
        mods: rune::Mods::default(),
    });
    rt.frame(0.1);
    assert!(!says(&rt, only));
}

#[test]
fn a_message_nobody_has_read_goes_back_in_the_box() {
    let mut rt = drawn(crew::group_take_back_scene, DESKTOP);
    assert!(says(&rt, "Take it back"));
    tap(&mut rt, "crew-group-stop-all");
    assert_eq!(calls(&rt.state, STOP)[0].1, json!({"requestId": "m9"}));
    let draft = |s: &State| {
        s.crew_ui
            .rooms
            .group(GROUP)
            .expect("the room")
            .draft
            .text
            .clone()
    };
    assert_eq!(draft(&rt.state), "", "not before the host has stopped it");
    answer(&mut rt.state, STOP, Ok(json!({"stopped": 1})));
    assert_eq!(
        draft(&rt.state),
        "Bima order 20 kg of green beans for Tuesday."
    );
}

#[test]
fn words_written_meanwhile_are_not_replaced_by_the_ones_taken_back() {
    let mut rt = drawn(crew::group_take_back_scene, DESKTOP);
    tap(&mut rt, "crew-group-stop-all");
    rt.state
        .crew_ui
        .rooms
        .group_mut(GROUP)
        .draft
        .insert("Something else");
    answer(&mut rt.state, STOP, Ok(json!({"stopped": 1})));
    assert_eq!(
        rt.state
            .crew_ui
            .rooms
            .group(GROUP)
            .expect("the room")
            .draft
            .text,
        "Something else"
    );
}
