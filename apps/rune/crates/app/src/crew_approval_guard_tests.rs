//! An answer goes to the request that was read, and says yes to no more than its card did. The words
//! of an own version outlive the request they were for.

use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{json, Value};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::composer::Host;
use crate::crew;
use crate::crew::approval_guard::SETTLE_SECS;
use crate::crew_approvals_tests::{ledger, requests_frame};
use crate::tests::{present, runtime_with, tap};
use crate::State;

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (390.0, 844.0)];

fn scene(make: fn(&mut State)) -> State {
    let mut s = State::default();
    make(&mut s);
    s
}

/// The app's look at the cards, which it takes before each frame.
pub(crate) fn look(rt: &mut Runtime<State>) {
    let now = rt.clock();
    rt.update(|s, tx| {
        s.now = now;
        s.crew_approvals_tick(now, tx);
    });
    rt.frame(0.016);
}

pub(crate) fn wait(rt: &mut Runtime<State>) {
    look(rt);
    rt.frame(SETTLE_SECS + 0.1);
    look(rt);
}

/// The requests answered so far, each with its option.
pub(crate) fn answers(s: &State) -> Vec<(String, String)> {
    let word = |payload: &Value, key: &str| payload[key].as_str().unwrap_or_default().to_owned();
    let sent = s.session.sync.sent.iter().filter_map(|c| match c {
        Command::Call {
            kind: WsRequestType::RespondPermission,
            payload,
            ..
        } => Some((word(payload, "requestId"), word(payload, "optionId"))),
        _ => None,
    });
    sent.collect()
}

fn raw_calls(s: &State, want: &str) -> usize {
    let sent = s.session.sync.sent.iter();
    sent.filter(|c| matches!(c, Command::RawCall { kind, .. } if kind == want))
        .count()
}

fn at(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// The words of an element. Those of a link are held together, which nobody sees.
fn text(rt: &Runtime<State>, key: &str) -> String {
    at(rt, key).text.unwrap_or_default().replace('\u{a0}', " ")
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    at(rt, key).label.unwrap_or_default()
}

/// The ledger with request `id` in another state.
fn now(s: &State, id: &str, state: &str, answer: Value) -> Value {
    let mut list = ledger(s);
    for r in list.as_array_mut().expect("a list") {
        if r["requestId"] == id {
            r["state"] = json!(state);
            r["answer"] = answer.clone();
        }
    }
    list
}

fn hear(rt: &mut Runtime<State>, list: Value) {
    rt.update(|s, _| s.apply(requests_frame(list)));
    rt.frame(0.016);
}

fn allowed() -> Value {
    json!({"optionId": "allow", "at": 1, "edited": false})
}

#[test]
fn a_yes_on_today_saves_no_rule_whatever_the_switch_in_the_chat_says() {
    for size in SIZES {
        let mut rt = runtime_with(scene(crew::approval_chat_scene), size);
        tap(&mut rt, "crew-approval-rule-switch-perm-mia");
        assert!(rt.state.crew_ui.approval.rule_on.contains("perm-mia"));
        rt.update(|s, _| s.open_crew_page(model::crew::CrewPage::Today));
        rt.settle_all();
        rt.frame(0.016);
        assert!(!present(&rt, "crew-approval-rule-perm-mia"), "no switch");
        tap(&mut rt, "crew-approval-send-perm-mia");
        assert_eq!(raw_calls(&rt.state, "crew_rule_from_request"), 0);
        assert_eq!(
            answers(&rt.state),
            [("perm-mia".to_owned(), "allow".to_owned())]
        );
    }
}

#[test]
fn a_chat_asks_for_the_oldest_first_and_says_how_many_wait() {
    for size in SIZES {
        let mut rt = runtime_with(scene(crew::approval_two_scene), size);
        // The newer one's id sorts first.
        assert!(present(&rt, "crew-approval-perm-mia"));
        assert!(!present(&rt, "crew-approval-perm-invoice"));
        assert!(!present(&rt, "permission-perm-invoice"));
        assert_eq!(
            text(&rt, "crew-approval-after-perm-mia"),
            "1 more after this"
        );

        let mut list = ledger(&rt.state);
        let mut newer = list[0].clone();
        newer["requestId"] = json!("perm-a");
        newer["createdAt"] = json!(crate::ids::now_ms() as u64);
        list.as_array_mut().expect("a list").push(newer);
        hear(&mut rt, list);
        assert!(present(&rt, "crew-approval-perm-mia"), "the card stays");
        assert_eq!(
            text(&rt, "crew-approval-after-perm-mia"),
            "2 more after this"
        );
    }
}

#[test]
fn a_double_click_never_answers_the_request_that_comes_next() {
    for size in SIZES {
        let mut rt = runtime_with(scene(crew::approval_two_scene), size);
        wait(&mut rt);
        tap(&mut rt, "crew-approval-send-perm-mia");
        let list = now(&rt.state, "perm-mia", "answered", allowed());
        hear(&mut rt, list);
        look(&mut rt);
        assert!(present(&rt, "crew-approval-perm-invoice"));
        assert!(!present(&rt, "crew-approval-after-perm-invoice"));
        tap(&mut rt, "crew-approval-send-perm-invoice");
        tap(&mut rt, "crew-approval-reject-perm-invoice");
        assert_eq!(answers(&rt.state).len(), 1, "nobody read it yet: {size:?}");
        wait(&mut rt);
        tap(&mut rt, "crew-approval-reject-perm-invoice");
        assert_eq!(
            answers(&rt.state)[1],
            ("perm-invoice".to_owned(), "reject".to_owned())
        );
    }
}

#[test]
fn a_double_click_on_edit_sends_nothing() {
    let mut rt = runtime_with(scene(crew::approval_chat_scene), SIZES[0]);
    wait(&mut rt);
    tap(&mut rt, "crew-approval-edit-perm-mia");
    look(&mut rt);
    tap(&mut rt, "crew-approval-edit-send");
    assert_eq!(raw_calls(&rt.state, "crew_request_edit"), 0);
    wait(&mut rt);
    tap(&mut rt, "crew-approval-edit-send");
    assert_eq!(raw_calls(&rt.state, "crew_request_edit"), 1);
}

#[test]
fn a_group_turn_shows_one_request_at_a_time() {
    let mut s = scene(crew::group_approval_scene);
    let mut list = ledger(&s);
    let turn = s.crew_ui.approvals.requests[0].turn_id.clone();
    list[0]["turnId"] = json!(turn);
    let mut newer = list[0].clone();
    newer["requestId"] = json!("perm-a");
    newer["createdAt"] = json!(crate::ids::now_ms() as u64);
    list.as_array_mut().expect("a list").push(newer);
    s.apply(requests_frame(list));
    let rt = runtime_with(s, SIZES[0]);
    assert!(present(&rt, "crew-approval-perm-raka"));
    assert!(!present(&rt, "crew-approval-perm-a"));
    assert_eq!(
        text(&rt, "crew-approval-after-perm-raka"),
        "1 more after this"
    );
}

#[test]
fn the_card_stands_as_it_was_until_the_host_has_the_answer() {
    for make in [
        crew::approval_chat_scene as fn(&mut State),
        crew::code_approval_scene,
    ] {
        let mut rt = runtime_with(scene(make), SIZES[0]);
        assert!(present(&rt, "crew-approval-facts-perm-mia"));
        tap(&mut rt, "crew-approval-send-perm-mia");
        assert_eq!(answers(&rt.state).len(), 1);
        assert!(present(&rt, "crew-approval-perm-mia"));
        assert!(present(&rt, "crew-approval-facts-perm-mia"), "all of it");
        assert!(!present(&rt, "permission-perm-mia"));
        let list = now(&rt.state, "perm-mia", "answered", allowed());
        hear(&mut rt, list);
        assert!(!present(&rt, "crew-approval-perm-mia"));
    }
}

/// Mia's chat with an own version half written. The message box has `typed` in it.
fn writing(typed: &str) -> State {
    let mut s = scene(crew::approval_edit_scene);
    let host = Host::Chat("crew-mia".into());
    let saved = &mut s.session.composer.saved.by_host;
    saved.insert(host.clone(), Default::default());
    s.draft_mut(&host).edit = rune::TextEdit::new(typed);
    let edit = rune::TextEdit::new("Halo Pak Budi, ongkir gratis ya.");
    s.crew_ui.approval.edits.insert("perm-mia".into(), edit);
    s.session.chat.acp.pending_permissions.remove("perm-mia");
    s
}

fn in_the_box(s: &State) -> &str {
    let draft = s.draft(&Host::Chat("crew-mia".into()));
    draft.map(|d| d.edit.text.as_str()).unwrap_or_default()
}

#[test]
fn a_request_that_ends_says_so_and_leaves_the_words_in_the_message_box() {
    let phone = json!({"optionId": "allow", "at": 1, "deviceId": "other", "deviceName": "Dina's phone", "edited": false});
    let ends = [
        ("expired", Value::Null, "No longer waiting"),
        ("answered", phone, "Allowed to send · from Dina's phone"),
    ];
    for (state, answer, says) in ends {
        for (typed, all) in [
            ("", "Halo Pak Budi, ongkir gratis ya."),
            ("Oh, and", "Oh, and\n\nHalo Pak Budi, ongkir gratis ya."),
        ] {
            let mut s = writing(typed);
            let list = now(&s, "perm-mia", state, answer.clone());
            s.apply(requests_frame(list));
            assert_eq!(in_the_box(&s), all);
            let mut rt = runtime_with(s, SIZES[1]);
            let line = label(&rt, "crew-approval-result-perm-mia");
            let want = format!("{says}. Your version is in the message box: ");
            assert!(line.starts_with(&want), "{line}");
            rt.update(|s, _| s.open_crew_page(model::crew::CrewPage::Today));
            rt.settle_all();
            rt.frame(0.016);
            let line = label(&rt, "crew-approval-result-perm-mia");
            assert!(line.contains("in the message box of Mia's chat"), "{line}");
        }
    }
}

#[test]
fn words_that_were_the_answer_or_the_draft_itself_are_not_kept() {
    let mut s = writing("");
    s.crew_approval_edit_submit("perm-mia");
    let edited = json!({"optionId": "reject", "at": 1, "edited": true, "followUp": "queued"});
    let list = now(&s, "perm-mia", "answered", edited);
    s.apply(requests_frame(list));
    assert_eq!(in_the_box(&s), "", "Mia gets them already");

    let mut s = writing("");
    s.crew_approval_edit_open("perm-mia");
    let list = now(&s, "perm-mia", "expired", Value::Null);
    s.apply(requests_frame(list));
    assert_eq!(in_the_box(&s), "", "nobody changed a word");
}

/// The link drops with the version on it, before or after the host's yes. The list that comes over
/// the new one says that Mia has it, so it does not go to the message box, where Send would give it
/// to Mia twice.
#[test]
fn an_edited_answer_whose_link_dropped_is_not_put_in_the_message_box() {
    let edited = json!({"optionId": "reject", "at": 1, "edited": true, "followUp": "queued"});
    for heard in [false, true] {
        let mut s = writing("");
        s.crew.host = Some(s.host_switcher.active_host_id.clone());
        if heard {
            // The chat is open, so the card stands with its field until the list comes.
            let mut open = scene(crew::approval_edit_scene);
            let prompt = open.session.chat.acp.pending_permissions.remove("perm-mia");
            let prompts = &mut s.session.chat.acp.pending_permissions;
            prompts.insert("perm-mia".into(), prompt.expect("the prompt"));
        }
        let list = now(&s, "perm-mia", "answered", edited.clone());
        s.crew_approval_edit_submit("perm-mia");
        let call = s.session.sync.last_call();
        let closed = WsError {
            code: crate::sync::CLOSED.into(),
            message: String::new(),
            details: None,
        };
        let result = if heard { Ok(None) } else { Err(closed) };
        if heard {
            s.apply(Output::Reply { call, result });
            s.begin();
        } else {
            s.begin();
            s.apply(Output::Reply { call, result });
        }
        s.apply(requests_frame(list));
        assert_eq!(in_the_box(&s), "", "heard: {heard}");
        assert!(!s.crew_ui.approval.kept.contains("perm-mia"));
    }

    // Another device's version is not this one, so these words are still the user's.
    let mut s = writing("");
    let list = now(&s, "perm-mia", "answered", edited);
    s.apply(requests_frame(list));
    assert_eq!(in_the_box(&s), "Halo Pak Budi, ongkir gratis ya.");
}

#[test]
fn a_command_away_from_its_chat_never_passes_for_the_whole_one() {
    for (make, id) in [
        (
            crew::approval_command_today_scene as fn(&mut State),
            "perm-bima",
        ),
        (crew::command_group_scene, "perm-raka"),
    ] {
        for size in SIZES {
            let mut s = scene(make);
            let turn = s.crew_ui.approvals.requests[0].turn_id.clone();
            let mut list = ledger(&s);
            let missing = format!("crew-approval-missing-{id}");
            let rt = runtime_with(scene(make), size);
            assert_eq!(
                text(&rt, &missing),
                "This is only part of the command. Read all of it"
            );
            assert!(present(&rt, &format!("crew-approval-open-{id}")));

            // An older host drops the folder of the program and says nothing.
            list[0]["turnId"] = json!(turn);
            list[0]["title"] = json!("deploy now");
            list[0]["preview"] = json!(r#"[{"fieldBytes":7,"value":"[text: 17 bytes]"}]"#);
            s.apply(requests_frame(list));
            let rt = runtime_with(s, size);
            assert_eq!(
                text(&rt, &missing),
                "This may not be all of it. See the rest"
            );
        }
    }
}

#[test]
fn a_comment_stands_on_its_card_once() {
    for size in SIZES {
        let rt = runtime_with(scene(crew::approval_comment_scene), size);
        let words = text(&rt, "crew-approval-preview-perm-mia");
        let all = rt.elements();
        let same = all.iter().filter(|e| {
            let text = e.text.as_deref().unwrap_or_default();
            !e.exiting && text.contains(&words)
        });
        assert_eq!(same.count(), 1, "{words}");
        assert!(present(&rt, "crew-approval-facts-perm-mia"), "the order");
    }
}

#[test]
fn the_answers_stay_inside_the_card_on_a_narrow_phone() {
    for make in [
        crew::approval_unseen_scene as fn(&mut State),
        crew::approval_chat_scene,
        crew::group_approval_scene,
    ] {
        let rt = runtime_with(scene(make), (360.0, 800.0));
        let drawn = rt.elements();
        let named = |start: &str| {
            let found = drawn.iter().filter(|e| {
                !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(start))
            });
            found.collect::<Vec<_>>()
        };
        let no = named("crew-approval-reject-perm-");
        assert_eq!(no.len(), 1, "one card has buttons");
        let id = no[0].key.as_deref().expect("a key");
        let id = id.trim_start_matches("crew-approval-reject-");
        let [x, _, width, _] = at(&rt, &format!("crew-approval-{id}")).rect;
        for start in ["send", "edit", "reject"] {
            for button in named(&format!("crew-approval-{start}-{id}")) {
                let [left, _, wide, _] = button.rect;
                assert!(
                    left >= x && left + wide <= x + width,
                    "{start} runs off the card of {id}: {:?}",
                    button.rect
                );
            }
        }
    }
}

/// A teammate's own chat, in Crew and in Code: what lands over the card does not glide, and half a
/// second later a press counts.
#[test]
fn a_request_in_a_teammates_own_chat_takes_a_press_soon_after_an_answer_landed_over_it() {
    for make in [crew::approval_chat_scene as fn(&mut State), crew::code_approval_scene] {
        for size in SIZES {
            let mut rt = runtime_with(scene(make), size);
            wait(&mut rt);
            rt.update_if(|s, _| {
                let blocks = json!([{"type": "text", "text": "One line of an answer.\n\n".repeat(30)}]);
                let long = json!({"id": "long", "role": "agent", "blocks": blocks, "streaming": false, "timestamp": 0.0});
                let messages = s.session.chat.acp.messages.get_mut("crew-mia").expect("Mia's chat");
                messages.insert(0, serde_json::from_value(long).expect("a message"));
                true
            });
            let until = rt.clock() + 0.5;
            while rt.clock() < until {
                look(&mut rt);
            }
            tap(&mut rt, "crew-approval-send-perm-mia");
            assert_eq!(answers(&rt.state).len(), 1, "{size:?}");
        }
    }
}
