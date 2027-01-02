use super::super::tests::Rig;
use super::*;

fn refuse(rig: &mut Rig, id: u64, message: &str) -> Value {
    let error = json!({ "code": -32602, "message": format!("Invalid params: {message}"), "data": { "sessionId": "ses_9" } });
    let out = rig.agent(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
    out.host.last().unwrap()["error"].clone()
}

#[test]
fn a_missing_session_is_not_found() {
    let mut rig = Rig::new();
    let cwd = rig.cwd();
    for (id, method) in [(2, "session/resume"), (3, "session/load")] {
        rig.host(
            id,
            method,
            json!({ "sessionId": "ses_9", "cwd": cwd, "mcpServers": [] }),
        );
        let error = refuse(&mut rig, id, "session not found: ses_9");
        assert_eq!(error["code"], NOT_FOUND);
        assert_eq!(error["message"], "Session not found: ses_9");
    }
    rig.host(
        4,
        "session/resume",
        json!({ "sessionId": "old", "cwd": cwd, "mcpServers": [] }),
    );
    assert_eq!(refuse(&mut rig, 4, "Invalid session ID")["code"], NOT_FOUND);
}

#[test]
fn other_refusals_stay() {
    let mut rig = Rig::new();
    let cwd = rig.cwd();
    rig.host(
        2,
        "session/resume",
        json!({ "sessionId": "ses_9", "cwd": cwd, "mcpServers": [] }),
    );
    let error = refuse(&mut rig, 2, "session ses_9 does not belong to cwd: /x");
    assert_eq!(error["code"], -32602);
    rig.host(
        3,
        "session/set_config_option",
        json!({ "sessionId": "ses_1", "configId": "model", "value": "mock/m1" }),
    );
    assert_eq!(
        refuse(&mut rig, 3, "model not found: mock/m1")["code"],
        -32602
    );
}

#[test]
fn only_a_prompt_that_did_not_run_is_not_found() {
    let mut rig = Rig::new();
    rig.prompt(2, "hi");
    assert_eq!(
        refuse(&mut rig, 2, "session not found: ses_1")["code"],
        NOT_FOUND
    );
    rig.prompt(3, "hi");
    rig.update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "a" } }));
    assert_ne!(
        refuse(&mut rig, 3, "session not found: ses_1")["code"],
        NOT_FOUND
    );
}

#[test]
fn gone_choices_are_known() {
    assert!(is_gone_choice("Invalid params: model not found: a/b"));
    assert!(is_gone_choice("Invalid params: mode not found: x\n{}"));
    assert!(!is_gone_choice("Invalid params: session not found: ses_1"));
    assert!(!is_gone_choice(
        "Internal error: OpenCode server is unavailable"
    ));
}
