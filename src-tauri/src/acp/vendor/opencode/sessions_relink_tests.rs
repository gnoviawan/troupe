use super::*;
use crate::acp::vendor::opencode::tests::{init_result, options, Rig};

async fn rig(agent: &str, dir: &Path) -> (Rig, Arc<SessionPersistence>) {
    let store = SessionPersistence::open(dir.join("store")).await.unwrap();
    (on(agent, &store), store)
}

fn on(agent: &str, store: &Arc<SessionPersistence>) -> Rig {
    let mut rig = Rig::bare(Launch {
        agent_id: agent.into(),
        store: Some(store.clone()),
        ..Default::default()
    });
    rig.host(0, "initialize", json!({ "protocolVersion": 1 }));
    rig.reply(0, init_result("2.7.0"));
    rig
}

fn resume(rig: &mut Rig, id: u64) -> Value {
    let cwd = rig.cwd();
    rig.host(
        id,
        "session/resume",
        json!({ "sessionId": "ses_old", "cwd": cwd }),
    )
    .agent
    .remove(0)
}

fn relinked(rig: &mut Rig, agent: &str, summary: Option<&str>) {
    let shared = shared(agent).unwrap();
    let fresh = Fresh {
        summary: summary.map(str::to_string),
        mode: None,
    };
    let armed = shared.arm("ses_old", fresh.clone());
    let sent = resume(rig, 1);
    assert_eq!(sent["method"], "session/new");
    assert!(sent["params"].get("sessionId").is_none());
    assert_eq!(sent["params"]["mcpServers"], json!([]));
    let mut opened = options("build");
    opened["sessionId"] = json!("ses_new");
    let out = rig.reply(1, opened);
    drop(armed);
    let reply = out.host.iter().find(|f| f["id"] == 1).unwrap();
    assert!(reply["result"].get("sessionId").is_none());
    assert_eq!(shared.take_made("ses_old"), Some(fresh));
}

fn prompt(rig: &mut Rig, id: u64, words: &str) -> Value {
    rig.host(
        id,
        "session/prompt",
        json!({ "sessionId": "ses_old", "prompt": [{ "type": "text", "text": words }] }),
    )
    .agent
    .remove(0)["params"]
        .clone()
}

#[tokio::test]
async fn ids_are_swapped_both_ways() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rig, store) = rig("relink-a", dir.path()).await;
    assert_eq!(resume(&mut rig, 9)["method"], "session/resume");
    relinked(&mut rig, "relink-a", None);
    assert_eq!(prompt(&mut rig, 2, "ses_old")["sessionId"], "ses_new");
    let out = rig.agent(json!({ "jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": "ses_new",
        "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "ses_new" } } } }));
    let got = &out.host[0]["params"];
    assert_eq!(got["sessionId"], "ses_old");
    assert_eq!(got["update"]["content"]["text"], "ses_new");
    let live = crate::acp::vendor::opencode::live("relink-a").unwrap();
    assert_eq!(live.root("ses_new").as_deref(), Some("ses_old"));

    let mut later = on("relink-b", &store);
    assert_eq!(resume(&mut later, 1)["params"]["sessionId"], "ses_new");
    let saved = read(&store.root().join(FILE));
    assert_eq!(saved["ses_old"].session, "ses_new");
    forget(&store, "ses_old");
    assert!(read(&store.root().join(FILE)).is_empty());
    drop(later);
    assert!(shared("relink-b").is_none());
}

#[tokio::test]
async fn the_summary_goes_until_a_turn_took_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rig, store) = rig("relink-c", dir.path()).await;
    relinked(&mut rig, "relink-c", Some("SUMMARY"));
    let carries = |params: &Value| {
        list(params, "prompt")
            .iter()
            .any(|b| b["text"] == "SUMMARY" && b["annotations"]["audience"] == json!(["assistant"]))
    };
    assert!(carries(&prompt(&mut rig, 2, "hi")));
    rig.reply(2, json!({ "stopReason": "cancelled" }));
    assert!(carries(&prompt(&mut rig, 3, "hi")));
    rig.reply(3, json!({ "stopReason": "end_turn" }));
    assert!(!carries(&prompt(&mut rig, 4, "hi")));
    assert_eq!(link_of(&store, "ses_old").unwrap().summary, None);
}

#[test]
fn a_compaction_carries_no_summary() {
    let mut params = json!({ "prompt": [{ "type": "text", "text": "/compact" }] });
    assert!(!add_summary(&mut params, "S"));
}

#[tokio::test]
async fn a_request_taken_back_opens_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rig, _) = rig("relink-d", dir.path()).await;
    drop(shared("relink-d").unwrap().arm("ses_old", Fresh::default()));
    assert_eq!(resume(&mut rig, 1)["method"], "session/resume");
}

fn answer(rig: &mut Rig, asked: &Value, body: Value) -> Out {
    let mut frame = body;
    frame["jsonrpc"] = json!("2.0");
    frame["id"] = asked["id"].clone();
    rig.agent(frame)
}

#[tokio::test]
async fn a_host_reopen_leaves_a_model_that_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rig, _) = rig("relink-e", dir.path()).await;
    let mut stale = options("build");
    stale["configOptions"][0]["currentValue"] = json!("gone/x");

    resume(&mut rig, 1);
    let out = rig.reply(1, stale.clone());
    assert!(out.agent.is_empty(), "a client's reopen is left alone");

    let _mending = shared("relink-e").unwrap().mend("ses_old");
    resume(&mut rig, 2);
    let out = rig.reply(2, stale);
    assert!(out.host.is_empty());
    let tried = &out.agent[0];
    assert_eq!(tried["params"]["value"], "gone/x");
    let refused = json!({ "error": { "code": -32602, "message": "Invalid params: model not found: gone/x" } });
    let out = answer(&mut rig, tried, refused);
    let probe = &out.agent[0];
    assert_eq!(probe["method"], "session/new");
    let mut fresh = options("build");
    fresh["sessionId"] = json!("ses_probe");
    let out = answer(&mut rig, probe, json!({ "result": fresh }));
    assert_eq!(out.agent[0]["method"], "session/delete");
    let set = &out.agent[1];
    assert_eq!(
        set["params"],
        json!({ "sessionId": "ses_old", "configId": "model", "value": "mock/m1" })
    );
    let noise = rig.agent(json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "ses_probe", "update": { "sessionUpdate": "available_commands_update", "availableCommands": [] } } }));
    assert!(noise.host.is_empty());
    let out = answer(
        &mut rig,
        set,
        json!({ "result": { "configOptions": options("build")["configOptions"] } }),
    );
    let reply = out.host.iter().find(|f| f["id"] == 2).unwrap();
    assert_eq!(
        reply["result"]["configOptions"][0]["currentValue"],
        "mock/m1"
    );
}

#[tokio::test]
async fn a_chat_that_asked_first_goes_on_asking_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rig, store) = rig("relink-ask", dir.path()).await;
    let shared = shared("relink-ask").unwrap();
    let fresh = Fresh {
        summary: None,
        mode: Some("troupe-ask".into()),
    };
    let open = |rig: &mut Rig, id: u64| {
        let _armed = shared.arm("ses_old", fresh.clone());
        resume(rig, id);
        let mut opened = options("build");
        opened["sessionId"] = json!("ses_new");
        let out = rig.reply(id, opened);
        assert!(out.host.iter().all(|f| f["id"] != id));
        let asked = out.agent[0].clone();
        assert_eq!(asked["params"]["value"], "troupe-ask");
        asked
    };

    let asked = open(&mut rig, 1);
    let out = answer(
        &mut rig,
        &asked,
        json!({ "error": { "code": -32602, "message": "no" } }),
    );
    let reply = out.host.iter().find(|f| f["id"] == 1).unwrap();
    assert!(reply["error"].is_object());
    assert_eq!(out.agent[0]["method"], "session/delete");
    assert!(link_of(&store, "ses_old").is_none());

    let asked = open(&mut rig, 2);
    let out = answer(&mut rig, &asked, json!({ "result": options("troupe-ask") }));
    let reply = out.host.iter().find(|f| f["id"] == 2).unwrap();
    assert_eq!(reply["result"]["modes"]["currentModeId"], "troupe-ask");
    assert!(link_of(&store, "ses_old").is_some());
}
