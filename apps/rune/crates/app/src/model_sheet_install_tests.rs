//! An agent that is not installed, picked in the phone launcher's model sheet: the pick starts
//! the install, the sheet shows it running, and a failure says so and offers Install again.

use client::ws::Output;
use rune::Runtime;
use serde_json::json;
use troupe_protocol::ws::WsError;

use crate::State;
use crate::composer::Host;
use crate::composer_selector_setup::tests::{AGY, agents_writes, install_calls, with_install_required};
use crate::tests::{present, tap};

const BUTTON: &str = "model-sheet-install-acp-registry:agy-test";
const FAILED: &str = "Failed to install Agy Test: disk full";

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.update_if(|s, tx| crate::poll(s, 0.0, tx));
        rt.frame(0.1);
    }
}

/// The phone launcher with its sheet's "Add provider" open.
fn providers() -> (Runtime<State>, Host) {
    let (mut s, host) = with_install_required();
    s.open_new_chat(None, None, "test");
    let mut rt = Runtime::new(s, crate::view, (390.0, 844.0), rune::Env::new(true, 1.0));
    settle(&mut rt);
    rt.update_if(|s, _| {
        s.open_model_sheet(&host);
        true
    });
    settle(&mut rt);
    tap(&mut rt, "model-sheet-tab-more");
    settle(&mut rt);
    (rt, host)
}

/// Picks the agent to install in the list, and returns the install's call.
fn pick(rt: &mut Runtime<State>) -> u64 {
    tap(rt, &format!("model-sheet-more-{AGY}"));
    settle(rt);
    let installs = install_calls(&rt.state);
    assert_eq!(installs.len(), 1, "the pick starts the install");
    assert_eq!(installs[0].1, json!({ "agentId": "agy-test" }));
    installs[0].0
}

/// The install button's words and whether it takes a press.
fn button(rt: &Runtime<State>) -> (String, bool) {
    let button = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(BUTTON)).expect("the install button");
    (button.label.unwrap_or_default(), !button.disabled)
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn answer(rt: &mut Runtime<State>, call: u64, result: Result<serde_json::Value, &str>) {
    let result = result.map(Some).map_err(|m| WsError { code: "failed".into(), message: m.into(), details: None });
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result });
        true
    });
    settle(rt);
}

#[test]
fn a_pick_in_the_phone_launcher_installs_the_agent_and_selects_it() {
    let (mut rt, host) = providers();
    let call = pick(&mut rt);
    assert_eq!(button(&rt), ("Installing…".to_owned(), false), "the sheet shows it running");

    answer(&mut rt, call, Ok(json!({ "command": "/bin/agy", "args": [] })));
    assert!(!present(&rt, BUTTON), "installed: nothing left to press while its config is saved");
    assert_ne!(rt.state.shown_agent_id(&host).as_deref(), Some(AGY), "not before its config is saved");
    let write = agents_writes(&rt.state).last().expect("the config's write").0;
    answer(&mut rt, write, Ok(json!({ "revision": 4 })));
    assert!(rt.state.draft(&host).is_some_and(|d| d.selector.view.is_none()), "back to its models");
    assert_eq!(rt.state.shown_agent_id(&host).as_deref(), Some(AGY));
    assert!(shows(&rt, "Agy Test installed"));
}

#[test]
fn a_failed_install_says_so_over_the_phone_sheet_and_offers_it_again() {
    let (mut rt, host) = providers();
    let call = pick(&mut rt);
    answer(&mut rt, call, Err("disk full"));
    assert!(shows(&rt, FAILED));
    assert_eq!(button(&rt), ("Install Agy Test".to_owned(), true));
    assert_ne!(rt.state.shown_agent_id(&host).as_deref(), Some(AGY));

    tap(&mut rt, BUTTON);
    settle(&mut rt);
    assert_eq!(install_calls(&rt.state).len(), 2, "the button tries again");
    assert_eq!(button(&rt), ("Installing…".to_owned(), false));
}

#[test]
fn a_failed_save_after_the_install_keeps_the_phone_on_the_agent_and_offers_it_again() {
    let (mut rt, _) = providers();
    let call = pick(&mut rt);
    answer(&mut rt, call, Ok(json!({ "command": "/bin/agy", "args": [] })));
    let write = agents_writes(&rt.state).last().expect("the config's write").0;
    answer(&mut rt, write, Err("disk full"));
    assert!(shows(&rt, FAILED));
    assert_eq!(button(&rt), ("Install Agy Test".to_owned(), true));
}
