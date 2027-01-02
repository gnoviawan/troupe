//! Every mix of requests has one that a chat shows, and it can be answered there.

use rune::Runtime;
use serde_json::json;

use super::Ask;
use crate::crew::approval_guard::SETTLE_SECS;
use crate::crew::approval_scenes::request;
use crate::crew::ask_scenes::{brought, for_good, questioned};
use crate::crew_approval_guard_tests::{answers, look, wait};
use crate::crew_approvals_tests::requests_frame;
use crate::tests::{present, runtime_with, tap};
use crate::{crew, State};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// A request: its id, whether the crew's card can answer it, and whether the chat brought it.
type Asked = (&'static str, bool, bool);

/// The requests of one chat, oldest first, and what it shows of them.
const MIXES: [(&[Asked], &str); 12] = [
    (&[], ""),
    (&[("n", true, false)], "card n"),
    (&[("n", true, true)], "card n"),
    (&[("u", false, true)], "prompt u"),
    (&[("u", false, false)], "card u"),
    (&[("u", false, false), ("n", true, false)], "card n"),
    (&[("u", false, false), ("n", true, true)], "card n"),
    (&[("u", false, true), ("n", true, true)], "prompt u"),
    (&[("u", false, true), ("n", true, false)], "prompt u"),
    (&[("n", true, true), ("u", false, true)], "card n"),
    (&[("u", false, false), ("v", false, true)], "prompt v"),
    (&[("u", false, false), ("v", false, false)], "card u"),
];

/// Where a chat of the crew is read, with its id and whose it is.
const PLACES: [(fn(&mut State), &str, &str); 3] = [
    (crew::approval_chat_scene, "crew-mia", "mia"),
    (crew::code_approval_scene, "crew-mia", "mia"),
    (crew::work_waiting_scene, "shop-raka", "raka"),
];

fn mixed(
    (scene, chat, member): (fn(&mut State), &str, &str),
    mix: &[Asked],
    question: bool,
) -> State {
    let mut s = State::default();
    scene(&mut s);
    s.session.chat.acp.pending_permissions.clear();
    let mut list = Vec::new();
    for (n, (id, answerable, from_chat)) in mix.iter().enumerate() {
        let ago = 30 - n as u64;
        let tool = "mcp__gmail__send_reply";
        let entry = request(
            id,
            member,
            chat,
            ago,
            "Send the reply",
            tool,
            "gmail",
            None,
            None,
        );
        let entry = if *answerable { entry } else { for_good(entry) };
        if *from_chat {
            brought(&mut s, &entry, &json!({"to": "budi@tokorasa.example"}));
        }
        list.push(entry);
    }
    let list = json!({"requests": list});
    s.crew_ui.approvals.apply(&list).expect("a list");
    if question {
        questioned(&mut s, chat);
    }
    s.session.sync.sent.clear();
    s
}

fn asks(s: &State, chat: &str) -> String {
    match s.crew_ask(chat) {
        None => String::new(),
        Some(Ask::Card(r)) => format!("card {}", r.request_id),
        Some(Ask::Prompt(p)) => format!("prompt {}", p.request_id),
    }
}

/// The cards and prompts on screen.
fn drawn(rt: &Runtime<State>) -> Vec<String> {
    let mut found = Vec::new();
    for e in rt.elements().iter().filter(|e| !e.exiting) {
        for id in ["n", "u", "v"] {
            match e.key.as_deref() {
                Some(key) if key == format!("crew-approval-{id}") => {
                    found.push(format!("card {id}"));
                }
                Some(key) if key == format!("permission-{id}") => {
                    found.push(format!("prompt {id}"));
                }
                _ => {}
            }
        }
    }
    found
}

fn sent(id: &str, option: &str) -> Vec<(String, String)> {
    vec![(id.to_owned(), option.to_owned())]
}

#[test]
fn a_chat_shows_one_request_and_each_of_its_buttons_works() {
    for (place, (mix, want)) in PLACES
        .into_iter()
        .flat_map(|place| MIXES.map(|mix| (place, mix)))
    {
        let s = mixed(place, mix, false);
        assert_eq!(asks(&s, place.1), want, "{mix:?}");
        let mut rt = runtime_with(s, DESKTOP);
        let on_screen: Vec<&str> = [want].into_iter().filter(|w| !w.is_empty()).collect();
        assert_eq!(drawn(&rt), on_screen, "{} {mix:?}", place.1);
        wait(&mut rt);
        match want {
            "card n" => {
                tap(&mut rt, "crew-approval-send-n");
                assert_eq!(answers(&rt.state), sent("n", "allow"), "{mix:?}");
            }
            "prompt u" | "prompt v" => {
                tap(&mut rt, "permission-option-always");
                let id = want.trim_start_matches("prompt ");
                assert_eq!(answers(&rt.state), sent(id, "always"), "{mix:?}");
                assert!(
                    !drawn(&rt).contains(&format!("card {id}")),
                    "answered, so it does not ask again"
                );
            }
            // Its answers are not here, so it has no button at all.
            "card u" => {
                assert!(present(&rt, "crew-approval-no-answers-u"));
                assert!(!present(&rt, "crew-approval-send-u"));
                assert!(!present(&rt, "crew-approval-open-u"));
            }
            _ => {}
        }
    }
}

#[test]
fn a_request_keeps_its_place_beside_a_question() {
    for (n, (place, (mix, want))) in PLACES
        .into_iter()
        .flat_map(|place| MIXES.map(|mix| (place, mix)))
        .enumerate()
    {
        let size = if n % 2 == 0 { DESKTOP } else { PHONE };
        let rt = runtime_with(mixed(place, mix, true), size);
        let on_screen: Vec<&str> = [want].into_iter().filter(|w| !w.is_empty()).collect();
        assert_eq!(drawn(&rt), on_screen, "{} {mix:?} at {size:?}", place.1);
        let asked = [
            present(&rt, "crew-chat-question-q-asked"),
            present(&rt, "question-q-asked"),
        ];
        assert!(asked[0] != asked[1], "one question: {asked:?}");
    }
}

#[test]
fn a_card_over_a_question_is_answered_there() {
    // Over the question's sheet in Code, and over its card in the talk in Crew.
    for place in [PLACES[1], PLACES[2]] {
        let mut rt = runtime_with(mixed(place, &[("n", true, true)], true), DESKTOP);
        wait(&mut rt);
        tap(&mut rt, "crew-approval-send-n");
        assert_eq!(answers(&rt.state), sent("n", "allow"), "{}", place.1);
    }
}

#[test]
fn the_card_comes_after_the_prompt_and_says_nothing_of_it() {
    for scene in [
        crew::own_answers_scene as fn(&mut State),
        crew::code_own_answers_scene,
    ] {
        for size in [DESKTOP, PHONE] {
            let mut s = State::default();
            scene(&mut s);
            let mut rt = runtime_with(s, size);
            assert!(present(&rt, "permission-perm-sheet"));
            assert!(!present(&rt, "crew-approval-perm-mia"));
            assert!(present(&rt, "crew-approval-after-perm-sheet"));
            wait(&mut rt);
            tap(&mut rt, "permission-option-never");
            assert!(present(&rt, "crew-approval-perm-mia"));
            assert!(!present(&rt, "crew-approval-after-perm-mia"));
            wait(&mut rt);
            tap(&mut rt, "crew-approval-send-perm-mia");
            let mut both = sent("perm-sheet", "never");
            both.extend(sent("perm-mia", "allow"));
            assert_eq!(answers(&rt.state), both, "{size:?}");
        }
    }
}

/// In Crew the request with the AI's own answers has the teammate's head, its no is not red, and it
/// shows no JSON. In Code it is the card every chat has.
#[test]
fn a_request_with_the_ais_own_answers_is_the_teammates_in_crew() {
    let scenes = [(crew::own_answers_scene as fn(&mut State), true), (crew::code_own_answers_scene, false)];
    for size in [DESKTOP, PHONE] {
        for (scene, in_crew) in scenes {
            let mut s = State::default();
            scene(&mut s);
            let rt = runtime_with(s, size);
            let all = rt.elements();
            let said = |words: &str| all.iter().find(|e| !e.exiting && e.text.as_deref() == Some(words));
            assert_eq!((said("Mia asks").is_some(), said("Approval needed").is_some()), (in_crew, !in_crew), "{size:?}");
            let red = rt.state.tokens().colors.destructive;
            let ink = said("Never allow").expect("the AI's own no").text_color;
            assert_eq!(ink == Some(red), !in_crew, "{size:?}");
            assert!(present(&rt, "permission-always-note"));
            assert_eq!(present(&rt, "permission-arguments"), !in_crew, "the JSON of the call: {size:?}");
        }
    }
}

#[test]
fn a_double_click_on_the_card_does_not_answer_the_prompt_that_takes_its_place() {
    let mix = [("n", true, true), ("u", false, true)];
    let mut rt = runtime_with(mixed(PLACES[1], &mix, false), DESKTOP);
    wait(&mut rt);
    tap(&mut rt, "crew-approval-send-n");
    let mut u = request(
        "u",
        "mia",
        "crew-mia",
        29,
        "Send the reply",
        "mcp__gmail__send_reply",
        "gmail",
        None,
        None,
    );
    u = for_good(u);
    rt.update(|s, _| s.apply(requests_frame(json!([u]))));
    rt.frame(0.016);
    look(&mut rt);
    assert_eq!(drawn(&rt), ["prompt u"]);
    rt.state.now = rt.clock();
    tap(&mut rt, "permission-option-always");
    assert_eq!(answers(&rt.state), sent("n", "allow"), "too early");
    rt.state.now = rt.clock() + SETTLE_SECS;
    tap(&mut rt, "permission-option-always");
    assert_eq!(answers(&rt.state).len(), 2);
}

#[test]
fn a_turn_in_a_group_puts_a_request_it_can_answer_first() {
    let mut s = State::default();
    crew::group_approval_scene(&mut s);
    let turn = s.crew_ui.approvals.requests[0].turn_id.clone();
    let chat = s.crew_ui.approvals.requests[0].session_id.clone();
    let tool = "mcp__gmail__send_reply";
    let entry = |id: &str, ago: u64| {
        let mut entry = request(
            id,
            "raka",
            &chat,
            ago,
            "Send the reply",
            tool,
            "gmail",
            None,
            None,
        );
        entry["turnId"] = json!(turn);
        entry
    };
    let list = json!([for_good(entry("u", 9)), entry("n", 2)]);
    s.apply(requests_frame(list));
    s.session.sync.sent.clear();
    let mut rt = runtime_with(s, DESKTOP);
    assert_eq!(drawn(&rt), ["card n"]);
    wait(&mut rt);
    tap(&mut rt, "crew-approval-send-n");
    assert_eq!(answers(&rt.state), sent("n", "allow"));
    let left = json!([for_good(entry("u", 9))]);
    rt.update(|s, _| s.apply(requests_frame(left)));
    rt.frame(0.016);
    assert_eq!(drawn(&rt), ["card u"]);
    assert!(
        present(&rt, "crew-approval-open-u"),
        "the chat has its answers"
    );
}
