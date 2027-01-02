use super::*;
use crate::acp::vendor::opencode::tests::{options, Rig};

/// What the host got, in short.
fn seen(out: &Out) -> Vec<String> {
    out.host
        .iter()
        .map(|frame| {
            let update = &frame["params"]["update"];
            match text(update, "sessionUpdate") {
                Some("current_mode_update") => format!("mode={}", text(update, "currentModeId").unwrap()),
                Some("config_option_update") => {
                    format!("option={}", mode_of(list(update, "configOptions")).unwrap())
                }
                Some(other) => other.to_string(),
                None => "reply".to_string(),
            }
        })
        .collect()
}

fn set_option(rig: &mut Rig, id: u64, option: &str, value: &str) {
    rig.host(id, "session/set_config_option", json!({ "sessionId": "ses_1", "configId": option, "value": value }));
}

fn only_options(mode: &str) -> Value {
    json!({ "configOptions": options(mode)["configOptions"] })
}

#[test]
fn a_mode_switch_moves_the_option_too() {
    let mut rig = Rig::new();
    rig.host(2, "session/set_mode", json!({ "sessionId": "ses_1", "modeId": "plan" }));
    assert_eq!(seen(&rig.reply(2, json!({}))), ["option=plan", "reply"]);
    // The next model switch reports the same mode: nothing more to tell.
    set_option(&mut rig, 3, "model", "mock/m1");
    assert_eq!(seen(&rig.reply(3, only_options("plan"))), ["reply"]);
}

#[test]
fn an_option_switch_moves_the_mode_too() {
    let mut rig = Rig::new();
    set_option(&mut rig, 2, "mode", "plan");
    assert_eq!(seen(&rig.reply(2, only_options("plan"))), ["mode=plan", "reply"]);
}

#[test]
fn a_refused_switch_tells_nothing() {
    let mut rig = Rig::new();
    rig.host(2, "session/set_mode", json!({ "sessionId": "ses_1", "modeId": "nope" }));
    let out = rig.agent(crate::acp::vendor::fail(json!(2), -32602, "no"));
    assert_eq!(seen(&out), ["reply"]);
}

#[test]
fn a_switch_by_opencode_reaches_both_views_once() {
    let mut rig = Rig::new();
    assert_eq!(seen(&rig.update(options_update(list(&options("plan"), "configOptions")))), ["option=plan", "mode=plan"]);
    assert!(rig.update(mode_update("plan")).host.is_empty());
    assert_eq!(seen(&rig.update(mode_update("build"))), ["option=build", "mode=build"]);
}

#[test]
fn the_option_update_keeps_the_other_options() {
    let mut rig = Rig::new();
    let mut moved = only_options("build");
    moved["configOptions"][0]["currentValue"] = json!("mock/m2");
    set_option(&mut rig, 2, "model", "mock/m2");
    rig.reply(2, moved);
    rig.host(3, "session/set_mode", json!({ "sessionId": "ses_1", "modeId": "plan" }));
    let out = rig.reply(3, json!({}));
    assert_eq!(out.host[0]["params"]["update"]["configOptions"][0]["currentValue"], "mock/m2");
}

#[test]
fn an_older_opencode_gets_the_legacy_view() {
    let mut rig = Rig::new();
    let cwd = rig.cwd();
    rig.host(2, "session/new", json!({ "cwd": cwd, "mcpServers": [] }));
    let mut opened = only_options("build");
    opened["sessionId"] = json!("ses_2");
    let out = rig.reply(2, opened);
    assert_eq!(out.host[0]["result"]["modes"], options("build")["modes"]);

    let out = rig.host(3, "session/set_mode", json!({ "sessionId": "ses_2", "modeId": "plan" }));
    assert_eq!(out.agent[0]["method"], "session/set_config_option");
    assert_eq!(out.agent[0]["params"], json!({ "sessionId": "ses_2", "configId": "mode", "value": "plan" }));
    let out = rig.reply(3, only_options("plan"));
    assert_eq!(seen(&out), ["option=plan", "reply"]);
    assert_eq!(out.host[1]["result"], json!({}));
}
