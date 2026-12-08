use client::ws::Command;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::menu::{Item, Row};
use ui::composer::view::{MenuView, Place};

use crate::composer::Host;
use crate::tests::loaded;

fn sent(s: &crate::State, kind: WsRequestType) -> Vec<Value> {
    s.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: k, payload, ..
            } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn chat_with(rest: &[(&str, Value)]) -> (crate::State, Host) {
    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    let session = s
        .chat
        .acp
        .sessions
        .get_mut("chat-1")
        .expect("the chat's session");
    for (k, v) in rest {
        session.rest.insert((*k).into(), v.clone());
    }
    (s, Host::Chat("chat-1".into()))
}

fn effort() -> Value {
    json!({ "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "high",
        "options": [{ "value": "low", "name": "Low" }, { "value": "medium", "name": "Medium" }, { "value": "high", "name": "High" }] })
}

fn menu(s: &crate::State, host: &Host) -> MenuView {
    s.menu_view(host).expect("the slash menu opens")
}

#[test]
fn the_slash_menu_lists_the_thinking_levels_and_a_pick_sets_the_effort() {
    let (mut s, host) = chat_with(&[("configOptions", json!([effort()]))]);
    s.draft_mut(&host).edit.insert("/");
    let view = menu(&s, &host);
    let section = view
        .sections
        .iter()
        .find(|x| x.heading.as_deref() == Some("Thinking Level"))
        .expect("a Thinking Level section");
    let labels: Vec<&str> = section.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["Low", "Medium", "High"]);
    let selected: Vec<bool> = section.items.iter().map(|i| i.row.selected()).collect();
    assert_eq!(
        selected,
        [false, false, true],
        "the current effort is checked"
    );

    let low = section.items[0].clone();
    let mut tx = rune::Tx::default();
    s.composer_pick(&host, &low, &mut tx);
    assert_eq!(
        s.draft(&host).expect("draft").edit.text,
        "",
        "the / token goes"
    );
    assert!(s.menu_view(&host).is_none(), "the menu closes");
    s.flush_chat();
    assert_eq!(
        sent(&s, WsRequestType::SetConfigOption),
        [
            json!({ "agentId": "agent-1", "sessionId": "chat-1", "configId": "effort", "valueId": "low" })
        ]
    );
}

#[test]
fn a_query_filters_option_rows_by_value_and_option_name() {
    let (mut s, host) = chat_with(&[("configOptions", json!([effort()]))]);
    s.draft_mut(&host).edit.insert("/med");
    let view = menu(&s, &host);
    let labels: Vec<&str> = view
        .sections
        .iter()
        .flat_map(|x| &x.items)
        .map(|i| i.label.as_str())
        .collect();
    assert_eq!(labels, ["Medium"]);
    let (mut s, host) = chat_with(&[("configOptions", json!([effort()]))]);
    s.draft_mut(&host).edit.insert("/effort");
    assert_eq!(
        menu(&s, &host)
            .sections
            .iter()
            .flat_map(|x| &x.items)
            .count(),
        3,
        "the option's name matches all its values"
    );
}

#[test]
fn with_no_config_options_the_slash_menu_lists_the_modes_and_a_pick_sets_the_mode() {
    let modes = json!({ "currentModeId": "ask", "availableModes": [{ "id": "ask", "name": "Ask first" }, { "id": "plan", "name": "Plan" }] });
    let (mut s, host) = chat_with(&[("modes", modes)]);
    s.draft_mut(&host).edit.insert("/");
    let view = menu(&s, &host);
    let section = view
        .sections
        .iter()
        .find(|x| x.heading.as_deref() == Some("Mode"))
        .expect("a Mode section");
    let plan = section
        .items
        .iter()
        .find(|i| i.label == "Plan")
        .cloned()
        .expect("the Plan mode");
    assert!(
        section
            .items
            .iter()
            .any(|i| i.label == "Ask first" && i.row.selected())
    );
    let mut tx = rune::Tx::default();
    s.composer_pick(&host, &plan, &mut tx);
    s.flush_chat();
    assert_eq!(
        sent(&s, WsRequestType::SetMode),
        [json!({ "agentId": "agent-1", "sessionId": "chat-1", "modeId": "plan" })]
    );
}

#[test]
fn config_options_supersede_the_legacy_modes() {
    let modes =
        json!({ "currentModeId": "ask", "availableModes": [{ "id": "ask", "name": "Ask first" }] });
    let (mut s, host) = chat_with(&[("configOptions", json!([effort()])), ("modes", modes)]);
    s.draft_mut(&host).edit.insert("/");
    let headings: Vec<Option<String>> = menu(&s, &host)
        .sections
        .into_iter()
        .map(|x| x.heading)
        .collect();
    assert_eq!(headings, [Some("Thinking Level".to_owned())]);
}

#[test]
fn a_mention_never_lists_option_rows() {
    let (mut s, host) = chat_with(&[("configOptions", json!([effort()]))]);
    s.draft_mut(&host).edit.insert("@");
    let rows: Vec<Item> = menu(&s, &host)
        .sections
        .into_iter()
        .flat_map(|x| x.items)
        .collect();
    assert!(
        rows.iter()
            .all(|i| !matches!(i.row, Row::Config { .. } | Row::Mode { .. }))
    );
}

#[test]
fn the_agent_chip_shows_once_the_agents_are_read_even_with_none_configured() {
    let mut s = loaded();
    let host = Host::Launcher("p-a".into());
    s.composer.agents_read = false;
    s.composer.agents.clear();
    assert!(
        s.selector_spec(&host, Place::Start).is_none(),
        "nothing to draw before the read"
    );
    s.agents_loaded(Some(json!([])));
    let spec = s
        .selector_spec(&host, Place::Start)
        .expect("the chip shows with no agent configured");
    assert_eq!(spec.pill_label, "Agent");
}
