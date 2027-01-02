use super::*;

const MODES: [&str; 5] = [
    "default",
    "acceptEdits",
    "plan",
    "auto",
    "bypassPermissions",
];

fn modes(current: &str) -> Value {
    let all: Vec<Value> = MODES
        .iter()
        .map(|id| json!({ "id": id, "name": id }))
        .collect();
    json!({ "currentModeId": current, "availableModes": all })
}

fn mode_option(current: &str) -> Value {
    let all: Vec<Value> = MODES
        .iter()
        .map(|id| json!({ "value": id, "name": id }))
        .collect();
    json!([{ "id": "mode", "name": "Mode", "category": "mode", "type": "select",
             "currentValue": current, "options": all }])
}

fn outcome(by_mode: Option<&str>, by_option: Option<&str>) -> SessionReopenOutcome {
    SessionReopenOutcome {
        modes: by_mode.map(|mode| serde_json::from_value(modes(mode)).unwrap()),
        models: None,
        config_options: by_option.map(|mode| serde_json::from_value(mode_option(mode)).unwrap()),
        answered_by_host: false,
        recovered_cwd: None,
    }
}

fn controls(by_mode: Option<&str>, by_option: Option<&str>) -> SessionControls {
    SessionControls {
        modes: by_mode.map(modes),
        config_options: by_option.map(mode_option),
        models: None,
        controls_seq: 1,
    }
}

#[test]
fn the_recorded_mode_counts_before_the_mode_option() {
    let saved = |a, b| saved_mode(&controls(a, b));
    assert_eq!(
        saved(Some("auto"), Some("default")).as_deref(),
        Some("auto")
    );
    assert_eq!(saved(None, Some("plan")).as_deref(), Some("plan"));
    assert_eq!(saved(None, None), None);
}

#[test]
fn only_a_stricter_offered_mode_is_switched_to() {
    let switch = |saved, now: &SessionReopenOutcome| stricter_switch("claude-acp", saved, now);
    assert_eq!(
        switch("default", &outcome(Some("auto"), Some("auto"))),
        Some(Switch::Mode)
    );
    assert_eq!(
        switch("default", &outcome(None, Some("auto"))),
        Some(Switch::Option("mode".into()))
    );
    assert_eq!(
        switch("bypassPermissions", &outcome(Some("auto"), None)),
        None
    );
    assert_eq!(switch("auto", &outcome(Some("auto"), None)), None);
    assert_eq!(
        switch("dontAsk", &outcome(Some("auto"), None)),
        None,
        "not offered"
    );
    assert_eq!(
        switch("acceptEdits", &outcome(Some("auto"), Some("default"))),
        None
    );
    assert_eq!(switch("default", &outcome(None, None)), None);
}

/// An agent that answers a mode switch with `answer`, and what it was asked.
fn claude(
    acp: &AcpManager,
    answer: Result<Vec<String>, String>,
) -> (AgentId, Arc<Mutex<Vec<String>>>) {
    let agent = AgentId("claude".into());
    let (command_tx, mut commands) = mpsc::unbounded_channel();
    acp.agents.lock().insert(
        agent.clone(),
        AgentEntry {
            command_tx,
            capabilities: Default::default(),
            stable_namespace: None,
            name: "claude".into(),
            config_id: Some("acp-registry:claude-acp".into()),
            join_handle: None,
            exit: Default::default(),
            stamp: Default::default(),
        },
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&asked);
    tokio::spawn(async move {
        while let Some(command) = commands.recv().await {
            match command {
                AcpCommand::SetMode { mode_id, reply, .. } => {
                    log.lock().push(mode_id);
                    let _ = reply.send(answer.clone());
                }
                AcpCommand::SetConfigOption { value, reply, .. } => {
                    let ConfigOptionValue::Text(mode) = value else {
                        continue;
                    };
                    log.lock().push(mode.clone());
                    let _ = reply.send(answer.clone().map(|reported| OptionSet {
                        options: Some(serde_json::from_value(mode_option(&mode)).unwrap()),
                        reported,
                        during_reopen: false,
                    }));
                }
                _ => {}
            }
        }
    });
    (agent, asked)
}

async fn restore(
    saved: &str,
    mut now: SessionReopenOutcome,
    answer: Result<Vec<String>, String>,
) -> (Vec<String>, Vec<String>) {
    let acp = AcpManager::new(Vec::new());
    let (agent, asked) = claude(&acp, answer);
    let chat = SessionId("chat".into());
    let saved = Saved {
        options: Vec::new(),
        mode: Some(saved.into()),
        initial: InitialOptions::none(),
        restoring: Some(acp.begin_restoring(&agent, &chat)),
    };
    acp.restore_saved(&agent, &chat, saved, &mut now).await;
    assert_eq!(acp.options_restored(&agent, &chat).await, Ok(()));
    let asked = asked.lock().clone();
    (asked, reported_modes(&now))
}

#[tokio::test]
async fn a_stricter_saved_mode_comes_back_and_the_answer_shows_it() {
    let expected = (vec!["default".to_string()], vec!["default".to_string()]);
    let now = outcome(Some("auto"), Some("auto"));
    assert_eq!(restore("default", now, Ok(vec![])).await, expected);
    let now = outcome(None, Some("auto"));
    assert_eq!(restore("default", now, Ok(vec![])).await, expected);
}

#[tokio::test]
async fn a_looser_saved_mode_is_never_asked_for() {
    let now = outcome(Some("default"), Some("default"));
    let (asked, shown) = restore("bypassPermissions", now, Ok(vec![])).await;
    assert!(asked.is_empty());
    assert_eq!(shown, ["default"]);
}

#[tokio::test]
async fn a_refused_or_ignored_switch_leaves_the_agents_mode() {
    let now = || outcome(Some("auto"), Some("auto"));
    assert_eq!(
        restore("default", now(), Err("no".into())).await.1,
        ["auto"]
    );
    assert_eq!(
        restore("default", now(), Ok(vec!["auto".into()])).await.1,
        ["auto"]
    );
    let mut held = now();
    held.answered_by_host = true;
    assert!(restore("default", held, Ok(vec![])).await.0.is_empty());
}

#[test]
fn the_answer_tells_clients_which_mode_to_keep() {
    let mut now = outcome(Some("auto"), None);
    tell_client(&mut now, "someone", "default");
    assert!(json!(now.modes).get("_meta").is_none());
    tell_client(&mut now, "claude-acp", "default");
    let keep = &json!(now.modes)["_meta"][KEEP_MODE_KEY];
    assert_eq!(keep["mode"], "default");
    assert_eq!(keep["reach"]["auto"], json!([5, 5]));
}
