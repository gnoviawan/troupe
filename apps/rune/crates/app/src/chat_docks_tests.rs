//! The bottom of a chat: every card that waits on the user is a card of its own over the composer,
//! in one column and one gap apart, under the agents tray.

use model::acp::Event;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::chat_agents_tray::tests::busy_chat;
use crate::tests::present;

const PERMISSION: &str = "permission-dock-chat-1";
const COMPOSER: &str = "composer-chat-chat-1-card";
const TRAY: &str = "agents-tray-chat-1-card";

pub(crate) fn ask(rt: &mut Runtime<State>, event: Value) {
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value::<Event>(event.clone()).expect("an event"));
        true
    });
    settle(rt);
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        let now = rt.state.now + 0.4;
        rt.frame(now);
    }
}

pub(crate) fn permission() -> Value {
    json!({ "_onPermissionRequest": [{
        "agentId": "agent-1", "sessionId": "chat-1", "requestId": "perm-1",
        "toolCall": { "toolCallId": "call-1", "title": "Run composer tests", "rawInput": { "command": "bun run test src/renderer/components/chat/composer" } },
        "options": [
            { "optionId": "once", "name": "Allow once", "kind": "allow_once" },
            { "optionId": "always", "name": "Always allow", "kind": "allow_always" },
            { "optionId": "no", "name": "Reject", "kind": "reject_once" },
        ],
    }, 5] })
}

pub(crate) fn consent() -> Value {
    json!({ "_onPermissionRequest": [{
        "agentId": "agent-1", "sessionId": "chat-1", "requestId": "host:comu-1",
        "options": [{ "optionId": "allow_session" }, { "optionId": "allow_project" }, { "optionId": "deny" }],
        "_meta": { "termul": { "origin_kind": "comu", "comu": { "appName": "Notes", "appId": "com.apple.Notes", "toolName": "comu_click" } } },
    }, 9] })
}

/// A failed turn, which docks the error notice in the composer.
pub(crate) fn fail_turn(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        session.last_error = Some(Some("Internal error".into()));
        true
    });
    settle(rt);
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
}

fn bottom(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

#[test]
fn a_permission_is_its_own_card_between_the_tray_and_the_composer() {
    let mut rt = busy_chat();
    // The field takes focus once a host is set.
    rt.state.session.host = Some(crate::host::Host::quiet());
    ask(&mut rt, permission());
    let (tray, card, composer) = (rect(&rt, TRAY), rect(&rt, PERMISSION), rect(&rt, COMPOSER));
    assert_eq!(composer[1] - bottom(card), 14.0, "a gap, not a card within the card");
    assert_eq!(card[1] - bottom(tray), 6.0, "the tray sits on whatever is topmost");
    assert_eq!((card[0], card[2]), (composer[0], composer[2]), "one column");
    assert!(!present(&rt, "composer-chat-chat-1-dock"), "nothing docks in the composer");

    let order: Vec<String> = rt.elements().into_iter().filter(|e| e.focusable && !e.exiting).filter_map(|e| e.key).collect();
    let at = |key: &str| order.iter().position(|k| k == key).unwrap_or_else(|| panic!("{key} takes no focus: {order:?}"));
    assert!(at("permission-option-once") < at("composer-chat-chat-1-field"), "Tab reaches the request before the field");
}

#[test]
fn a_notice_stays_in_the_composer_while_a_permission_waits_over_it() {
    let mut rt = busy_chat();
    fail_turn(&mut rt);
    ask(&mut rt, permission());
    let (card, composer, notice) = (rect(&rt, PERMISSION), rect(&rt, COMPOSER), rect(&rt, "composer-chat-chat-1-dock"));
    assert_eq!(composer[1] - bottom(card), 14.0);
    assert!(notice[1] >= composer[1] && bottom(notice) <= bottom(composer), "the notice is part of the composer card");
}

#[test]
fn a_consent_is_placed_as_a_permission_is() {
    let mut rt = busy_chat();
    ask(&mut rt, consent());
    let place = |rt: &Runtime<State>| {
        let (tray, card, composer) = (rect(rt, TRAY), rect(rt, "comu-consent-dock-chat-1"), rect(rt, COMPOSER));
        assert_eq!((card[0], card[2]), (composer[0], composer[2]), "one column");
        (card[1] - bottom(tray), bottom(card), composer[1])
    };
    let (over, end, composer) = place(&rt);
    assert_eq!((over, composer - end), (6.0, 14.0));
    ask(&mut rt, permission());
    let (over, end, _) = place(&rt);
    assert_eq!((over, rect(&rt, PERMISSION)[1] - end), (6.0, 14.0), "the cards stack with the same gap");
}

#[test]
fn a_question_stands_in_the_composers_place_with_a_consent_over_it() {
    let mut rt = busy_chat();
    let composer = rect(&rt, COMPOSER);
    ask(&mut rt, permission());
    ask(
        &mut rt,
        json!({ "_onQuestionRequest": [{
            "agentId": "agent-1", "sessionId": "chat-1", "questionId": "q-1", "question": "Which branch?",
            "options": [{ "value": "main", "label": "main" }, { "value": "dev", "label": "dev" }],
        }, 6] }),
    );
    assert!(!present(&rt, COMPOSER) && !present(&rt, PERMISSION), "one card asks at a time");
    let dock = rect(&rt, "question-dock-chat-1");
    ask(&mut rt, consent());
    let consent = rect(&rt, "comu-consent-dock-chat-1");
    assert_eq!((consent[0], consent[2]), (composer[0], composer[2]), "the composer's column");
    let with = rect(&rt, "question-dock-chat-1");
    assert_eq!(with[3] - dock[3], consent[3] + 14.0, "the same gap to the question");
}

#[test]
fn a_narrow_pane_shows_the_short_placeholder_whole() {
    let mut rt = crate::composer_accounts_tests::claude_chat();
    let shown = |rt: &Runtime<State>, words: &str| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words));
    use ui::composer::view::{PHONE_PLACEHOLDER, PLACEHOLDER};
    assert!(shown(&rt, PLACEHOLDER));
    rt.update_if(|s, _| {
        s.session.composer.widths.insert(crate::composer::Host::Chat("chat-1".into()), 380.0);
        true
    });
    settle(&mut rt);
    assert!(shown(&rt, PHONE_PLACEHOLDER) && !shown(&rt, PLACEHOLDER));
}

#[test]
fn stop_names_no_key_while_a_card_waits() {
    let mut rt = busy_chat();
    rt.state.session.host = Some(crate::host::Host::quiet());
    rt.update_if(|s, _| {
        s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").active_turn = true;
        true
    });
    settle(&mut rt);
    let hint = |rt: &Runtime<State>| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("esc to stop"));
    assert!(hint(&rt), "a turn that runs alone");
    ask(&mut rt, permission());
    assert!(!hint(&rt), "a permission");
    let mut rt = busy_chat();
    rt.state.session.host = Some(crate::host::Host::quiet());
    ask(&mut rt, consent());
    assert!(crate::chat_docks::card_waits(&rt.state, "chat-1") && !hint(&rt), "a consent");
}

/// A long command on the smallest phone: what is asked scrolls, the answers and the composer stay.
#[test]
fn a_permission_on_a_short_phone_leaves_the_composer_on_screen() {
    let mut rt = crate::chat_agents_tray::tests::phone_chat((320.0, 568.0));
    rt.state.session.host = Some(crate::host::Host::quiet());
    let mut long = permission();
    long["_onPermissionRequest"][0]["toolCall"]["rawInput"]["command"] = json!("bun run test src/renderer/components/chat/composer ".repeat(12));
    ask(&mut rt, long);
    let whole = |key: &str| {
        let r = rect(&rt, key);
        assert!(r[1] >= 0.0 && bottom(r) <= 568.0, "{key} is on screen: {r:?}");
        r
    };
    let composer = whole(COMPOSER);
    let field = whole("composer-chat-chat-1-field");
    assert!(field[3] >= 24.0, "the field keeps its height: {field:?}");
    for option in ["permission-option-once", "permission-option-no"] {
        assert!(bottom(whole(option)) <= composer[1], "{option} is reachable over the composer");
    }
    let asked = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("permission-asked")).expect("what is asked");
    assert!(asked.scroll_axes[1], "the rest scrolls");
    assert!(rect(&rt, "permission-option-once")[1] >= bottom(asked.rect) + 12.0, "and keeps off the answers");
}

#[test]
fn an_older_chat_offers_only_its_connectors() {
    let mut rt = crate::composer_accounts_tests::claude_chat();
    rt.update_if(|s, _| {
        let chat = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        chat.rest.insert("projectId".into(), json!("__unassigned__"));
        true
    });
    settle(&mut rt);
    let off = |rt: &Runtime<State>, part: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("composer-chat-chat-1-{part}"))).map(|e| e.disabled);
    assert!(rt.state.session.chat.acp.is_older_chat("chat-1"));
    assert_eq!((off(&rt, "add"), off(&rt, "connectors")), (Some(true), Some(false)));
    assert_ne!(off(&rt, "mode"), Some(false));
}
