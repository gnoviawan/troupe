//! A teammate's question in their own chat: one card among the messages, answered as every chat's
//! question is. Code, and a form of several questions, keep the sheet.

use client::ws::Command;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::crew;
use crate::crew::ask_scenes::questioned;
use crate::crew_approval_guard_tests::{look, wait};
use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::tests::{present, runtime_with, tap};

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (390.0, 844.0)];

fn scene(make: fn(&mut State)) -> State {
    let mut s = State::default();
    make(&mut s);
    s
}

fn sent(rt: &Runtime<State>, want: WsRequestType) -> Vec<Value> {
    let sent = rt.state.session.sync.sent.iter();
    sent.filter_map(|c| match c {
        Command::Call { kind, payload, .. } if *kind == want => Some(payload.clone()),
        _ => None,
    })
    .collect()
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

#[test]
fn a_question_is_a_card_under_the_last_message_and_a_chip_answers_it() {
    for size in SIZES {
        let mut rt = runtime_with(scene(crew::first_chat_scene), size);
        assert!(!present(&rt, "question-q-sari"), "no sheet at {size:?}");
        assert!(!says(&rt, "Agent question"));
        let (hello, card) = (
            rect(&rt, "crew-message-hello"),
            rect(&rt, "crew-chat-question-q-sari"),
        );
        assert!(card[1] >= hello[1] + hello[3], "{card:?} under {hello:?}");
        let chip = rect(&rt, "crew-chat-choice-q-sari-0");
        assert!(
            chip[3] >= if size.0 < 500.0 { 44.0 } else { 32.0 },
            "{chip:?}"
        );
        assert!(
            present(&rt, "composer-chat-crew-sari-tray"),
            "the message box stays"
        );
        tap(&mut rt, "crew-chat-choice-q-sari-1");
        assert_eq!(
            sent(&rt, WsRequestType::AnswerQuestion),
            [json!({"agentId": "assistant", "questionId": "q-sari", "values": ["page"]})]
        );
        assert!(!present(&rt, "crew-chat-question-q-sari"));
    }
}

/// On a phone the hint of the field is read whole, and Send stands under it.
#[test]
fn the_field_of_an_answer_has_a_phones_width_to_itself() {
    let places = |size| {
        let rt = runtime_with(scene(crew::first_chat_scene), size);
        let of = |key: &str| rect(&rt, key);
        (of("crew-chat-question-q-sari"), of("crew-chat-answer-q-sari"), of("crew-chat-answer-send-q-sari"))
    };
    let (card, field, send) = places(SIZES[1]);
    assert!((field[2] - (card[2] - 32.0)).abs() <= 2.5, "{field:?} fills {card:?}");
    assert!(send[1] >= field[1] + field[3] + 8.0 - 0.5, "{send:?} under {field:?}");
    let (_, field, send) = places(SIZES[0]);
    assert!(send[0] >= field[0] + field[2], "{send:?} beside {field:?}");
}

#[test]
fn several_answers_go_out_together_and_skip_goes_on_without_one() {
    for size in SIZES {
        let mut rt = runtime_with(scene(crew::question_scene), size);
        let card = rect(&rt, "crew-chat-question-q-mia");
        for n in 0..3 {
            let chip = rect(&rt, &format!("crew-chat-choice-q-mia-{n}"));
            assert!(
                chip[0] >= card[0] && chip[0] + chip[2] <= card[0] + card[2] + 0.5,
                "chip {n} {chip:?} in {card:?}"
            );
        }
        let (field, send) = (rect(&rt, "crew-chat-answer-q-mia"), rect(&rt, "crew-chat-answer-send-q-mia"));
        assert_eq!(field[3], send[3], "as high as Send at {size:?}");
        assert!(size != SIZES[0] || field[1] == send[1], "beside it, but on a phone over it");
        tap(&mut rt, "crew-chat-choice-q-mia-2");
        assert!(
            sent(&rt, WsRequestType::AnswerQuestion).is_empty(),
            "nothing goes out before Send"
        );
        tap(&mut rt, "crew-chat-answer-send-q-mia");
        assert_eq!(
            sent(&rt, WsRequestType::AnswerQuestion)[0]["values"],
            json!(["free", "none"])
        );

        let mut rt = runtime_with(scene(crew::question_scene), size);
        tap(&mut rt, "crew-chat-answer-skip-q-mia");
        assert_eq!(
            sent(&rt, WsRequestType::AnswerQuestion)[0]["values"],
            Value::Null
        );
    }
}

#[test]
fn what_an_answer_means_is_read_without_a_pointer() {
    for size in SIZES {
        let mut rt = runtime_with(scene(crew::question_explained_scene), size);
        let card = rect(&rt, "crew-chat-question-q-mia");
        assert!(says(
            &rt,
            "Give back the shipping of the late order today, and send him nothing else."
        ));
        let (first, next) = (
            rect(&rt, "crew-chat-choice-q-mia-0"),
            rect(&rt, "crew-chat-choice-q-mia-1"),
        );
        assert!(first[1] + first[3] <= next[1], "each has its own line");
        assert!(next[3] >= 44.0 && next[0] + next[2] <= card[0] + card[2] + 0.5);
        tap(&mut rt, "crew-chat-choice-q-mia-1");
        assert_eq!(
            sent(&rt, WsRequestType::AnswerQuestion)[0]["values"],
            json!(["b"])
        );
    }
}

/// Mia's chat with a form of these questions waiting.
fn form(fields: Value) -> State {
    let mut s = scene(crew::simple_scene);
    let form = json!({"requestId": "el", "agentId": "assistant", "sessionId": "crew-mia", "mode": "form", "message": "", "fields": fields});
    s.session
        .chat
        .acp
        .pending_elicitations
        .insert("el".into(), serde_json::from_value(form).expect("a form"));
    s
}

fn field(name: &str, words: &str) -> Value {
    json!({
        "name": name, "kind": "enum", "title": "Tone", "description": words,
        "options": [{"value": "warm", "label": "Warm"}, {"value": "short", "label": "Short"}],
    })
}

#[test]
fn a_form_of_one_question_is_the_same_card() {
    let own = json!({"name": "tone_custom", "kind": "string"});
    let make = || form(json!([field("tone", "Which tone fits him?"), own]));
    let mut rt = runtime_with(make(), SIZES[0]);
    assert!(says(&rt, "Which tone fits him?") && !present(&rt, "elicitation-el"));
    tap(&mut rt, "crew-chat-choice-el-0");
    assert_eq!(
        sent(&rt, WsRequestType::RespondElicitation),
        [
            json!({"agentId": "assistant", "requestId": "el", "action": "accept", "content": {"tone": "warm"}})
        ]
    );

    let mut s = make();
    *s.session.chat.reader.picks.other("el") = rune::TextEdit::new("Like last time");
    let mut rt = runtime_with(s, SIZES[0]);
    tap(&mut rt, "crew-chat-answer-send-el");
    assert_eq!(
        sent(&rt, WsRequestType::RespondElicitation)[0]["content"],
        json!({"tone_custom": "Like last time"})
    );
}

#[test]
fn a_form_of_two_questions_keeps_the_sheet_and_says_who_asks() {
    let s = form(json!([
        field("tone", "Which tone fits him?"),
        field("sign", "How shall I sign?")
    ]));
    let rt = runtime_with(s, SIZES[0]);
    assert!(present(&rt, "elicitation-el") && !present(&rt, "crew-chat-question-el"));
    assert!(says(&rt, "Mia asks") && !says(&rt, "Agent questions"));
}

#[test]
fn in_code_the_sheet_names_the_teammate() {
    let rt = runtime_with(scene(crew::code_first_chat_scene), SIZES[0]);
    assert!(present(&rt, "question-q-sari"));
    assert!(says(&rt, "Sari asks") && says(&rt, "Answer"));
    assert!(!says(&rt, "Agent question") && !says(&rt, "Submit"));
}

/// Mia's card goes with its yes, and in a talk that fits her question comes to stand where it was.
/// On a phone the talk is held at its end, so the question stays where it was read.
#[test]
fn a_double_click_on_a_request_never_answers_the_question_after_it() {
    for size in SIZES {
        let mut s = scene(crew::approval_chat_scene);
        questioned(&mut s, "crew-mia");
        let mut rt = runtime_with(s, size);
        wait(&mut rt);
        let [x, y, width, height] = rect(&rt, "crew-approval-send-perm-mia");
        let stood = rect(&rt, "crew-chat-question-q-asked");
        tap(&mut rt, "crew-approval-send-perm-mia");
        let mut list = ledger(&rt.state);
        list[0]["state"] = json!("answered");
        list[0]["answer"] = json!({"optionId": "allow", "at": 1, "edited": false});
        rt.update(|s, _| s.apply(requests_frame(list)));
        rt.settle_all();
        rt.frame(0.016);
        look(&mut rt);
        rt.pointer_down(x + width / 2.0, y + height / 2.0);
        rt.pointer_up(x + width / 2.0, y + height / 2.0);
        rt.frame(0.016);
        let answers = |rt: &Runtime<State>| sent(rt, WsRequestType::AnswerQuestion).len();
        assert_eq!(answers(&rt), 0, "the second click: {size:?}");
        let moved = (rect(&rt, "crew-chat-question-q-asked")[1] - stood[1]).abs() > 4.0;
        assert!(moved || size != SIZES[0], "the talk fits in a desktop window");
        if moved {
            tap(&mut rt, "crew-chat-choice-q-asked-0");
            assert_eq!(answers(&rt), 0, "nobody read it there yet: {size:?}");
        }
        wait(&mut rt);
        tap(&mut rt, "crew-chat-choice-q-asked-0");
        assert_eq!(
            sent(&rt, WsRequestType::AnswerQuestion)[0]["values"],
            json!(["bag"])
        );
    }
}
