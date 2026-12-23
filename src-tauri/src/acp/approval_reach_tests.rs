use super::*;
use serde_json::json;

const CLAUDE: &str = "acp-registry:claude-acp";
const CODEX: &str = "acp-registry:codex-acp";
const CURSOR: &str = "acp-registry:cursor";
const DEVIN: &str = "acp-registry:devin";
const ANTIGRAVITY: &str = "acp-registry:antigravity-acp";

fn in_mode(mode: &str) -> SessionControls {
    SessionControls {
        config_options: None,
        modes: Some(json!({ "currentModeId": mode })),
        models: None,
        controls_seq: 1,
    }
}

/// An agent, the mode the host takes its new chats to start in, and each mode
/// with its level.
type AgentModes = (&'static str, &'static str, &'static [(&'static str, u8)]);

/// The modes each agent reports, as recorded from its sessions, with the
/// mode a new chat starts in. Claude starts where its user's settings say,
/// so a device that may not approve is held to one that asks.
#[test]
fn every_mode_the_agents_report_has_its_level() {
    let agents: [AgentModes; 5] = [
        (CLAUDE, "default", &[
            ("default", ASKS), ("acceptEdits", PARTLY), ("plan", ASKS),
            ("auto", SELF_REVIEW), ("bypassPermissions", NEVER_ASKS),
        ]),
        (CODEX, "agent", &[
            ("read-only", ASKS), ("workspace-write", PARTLY),
            ("agent", SELF_REVIEW), ("agent-full-access", NEVER_ASKS),
        ]),
        (CURSOR, "agent", &[("agent", SELF_REVIEW), ("plan", ASKS), ("ask", ASKS)]),
        (DEVIN, "accept-edits", &[
            ("accept-edits", PARTLY), ("smart", SELF_REVIEW), ("ask", ASKS),
            ("plan", ASKS), ("bypass", NEVER_ASKS),
        ]),
        (ANTIGRAVITY, "default", &[("default", ASKS), ("accept-edits", PARTLY), ("plan", ASKS)]),
    ];
    for (agent, start, modes) in agents {
        let known = (agent != CLAUDE).then(|| mode_reach(start));
        assert_eq!(start_reach(agent), known, "{agent}");
        for (mode, level) in modes {
            assert_eq!(known_reach(mode), Some(*level), "{agent} {mode}");
            // From any mode, a device may return to the start level, and
            // never go above it.
            for controls in [None, Some(in_mode("plan")), Some(in_mode(start))] {
                assert_eq!(
                    mode_asks_less(controls.as_ref(), agent, mode),
                    *level > mode_reach(start),
                    "{agent} {mode}"
                );
            }
        }
    }
}

#[test]
fn never_asking_is_recognized_by_its_common_spellings() {
    for id in [
        "bypass", "bypass_permissions", "yolo", "yolo-mode", "danger-full-access", "auto-approve",
        "autoApproveAll", "dangerous", "never", "https://agent.example/session-modes#autopilot",
    ] {
        assert_eq!(mode_reach(id), NEVER_ASKS, "{id}");
    }
    assert_eq!(known_reach("architect"), None);
    assert_eq!(mode_reach("architect"), ASKS);
}

#[test]
fn a_chat_may_go_back_to_a_looser_mode_it_is_in_but_not_past_it() {
    let less = |now: &str, agent: &str, mode: &str| mode_asks_less(Some(&in_mode(now)), agent, mode);
    assert!(!less("plan", CODEX, "agent"));
    assert!(!less("read-only", CODEX, "agent"));
    assert!(less("agent", CODEX, "agent-full-access"));
    assert!(less("accept-edits", DEVIN, "smart"));
    assert!(less("default", ANTIGRAVITY, "accept-edits"));
    // Edits run in `acceptEdits`, but commands still ask.
    assert!(less("acceptEdits", CLAUDE, "auto"));
    assert!(!less("auto", CLAUDE, "acceptEdits"));
    assert!(!less("bypassPermissions", CLAUDE, "bypassPermissions"));
}

#[test]
fn the_current_mode_is_the_stricter_of_its_two_reports() {
    let mut both = in_mode("default");
    both.config_options = Some(json!([{ "id": "mode", "currentValue": "bypassPermissions" }]));
    assert_eq!(current_mode_reach(Some(&both)), ASKS);
    both.modes = None;
    assert_eq!(current_mode_reach(Some(&both)), NEVER_ASKS);
    assert_eq!(current_mode_reach(None), ASKS);
}

#[test]
fn a_mode_option_follows_the_mode_and_another_option_its_own_value() {
    let mut now = in_mode("acceptEdits");
    now.config_options = Some(json!([
        { "id": "access", "category": "mode", "currentValue": "acceptEdits" },
        { "id": "approval_policy", "currentValue": "on-request" },
        { "id": "model", "category": "model", "currentValue": "small" },
    ]));
    let less = |id: &str, value: Value| option_asks_less(Some(&now), CLAUDE, id, &value);
    assert!(less("access", json!("bypassPermissions")));
    assert!(less("mode", json!("auto")));
    assert!(less("approval_policy", json!("never")));
    assert!(!less("access", json!("acceptEdits")));
    assert!(!less("access", json!("default")));
    assert!(!less("approval_policy", json!("untrusted")));
    // A model or effort named "auto" says nothing about approvals.
    assert!(!less("model", json!("auto")));
    assert!(!less("effort", json!("auto")));
    // Without a record, the start mode decides.
    assert!(!option_asks_less(None, CODEX, "mode", &json!("agent")));
    assert!(option_asks_less(None, CODEX, "mode", &json!("agent-full-access")));
}

#[test]
fn an_on_off_option_asks_less_by_what_it_names() {
    for (id, value) in [("sandbox", json!(false)), ("auto_approval", json!(true)), ("skip_permissions", json!(true))] {
        assert!(option_asks_less(None, CLAUDE, id, &value), "{id}");
        assert!(!option_asks_less(None, CLAUDE, id, &json!(value == json!(false))), "{id}");
    }
}

#[test]
fn a_setup_is_compared_with_the_stored_one_and_the_agents_start() {
    let none = BTreeMap::new();
    let never = BTreeMap::from([("approval_policy".to_string(), "never".to_string())]);
    let by_option = BTreeMap::from([("mode".to_string(), "bypass".to_string())]);
    let setup = |agent: &'static str, mode: Option<&'static str>| StartSetup {
        agent,
        mode,
        options: &none,
        asks_when_unset: false,
    };

    // What an unset mode already gives.
    assert!(!setup_asks_less(None, setup(CODEX, Some("agent"))));
    assert!(!setup_asks_less(None, setup("codex-acp", Some("agent"))));
    assert!(!setup_asks_less(Some(setup(CODEX, Some("plan"))), setup(CODEX, None)));
    assert!(setup_asks_less(None, setup(CODEX, Some("agent-full-access"))));
    assert!(setup_asks_less(None, setup(DEVIN, Some("bypass"))));
    assert!(setup_asks_less(None, setup(CLAUDE, Some("auto"))));
    assert!(!setup_asks_less(Some(setup(CLAUDE, Some("auto"))), setup(CLAUDE, Some("auto"))));
    for options in [&never, &by_option] {
        let new = StartSetup { agent: DEVIN, mode: Some("plan"), options, asks_when_unset: false };
        assert!(setup_asks_less(None, new));
    }
}

#[test]
fn a_setup_the_host_makes_ask_is_not_compared_with_the_agents_start() {
    let none = BTreeMap::new();
    let asking = |agent: &'static str, mode: Option<&'static str>| StartSetup {
        agent,
        mode,
        options: &none,
        asks_when_unset: true,
    };
    for (agent, start) in [(CODEX, "agent"), (CURSOR, "agent"), (DEVIN, "accept-edits")] {
        assert!(setup_asks_less(None, asking(agent, Some(start))), "{agent}");
        assert!(setup_asks_less(Some(asking(agent, None)), asking(agent, Some(start))), "{agent}");
        assert!(!setup_asks_less(None, asking(agent, None)), "{agent}");
    }
    assert!(!setup_asks_less(None, asking(CODEX, Some("read-only"))));
    // A mode chosen before may stay.
    assert!(!setup_asks_less(Some(asking(CODEX, Some("agent"))), asking(CODEX, Some("agent"))));
}

#[test]
fn an_unset_mode_is_told_from_a_known_one_only_where_the_start_is_unknown() {
    let none = BTreeMap::new();
    let by_option = BTreeMap::from([("mode".to_string(), "default".to_string())]);
    let setup = |agent: &'static str, mode: Option<&'static str>| StartSetup {
        agent,
        mode,
        options: &none,
        asks_when_unset: false,
    };
    let option = StartSetup { options: &by_option, ..setup(CLAUDE, None) };
    assert!(unsets_a_known_mode(setup(CLAUDE, Some("default")), setup(CLAUDE, None)));
    assert!(unsets_a_known_mode(option, setup(CLAUDE, None)));
    assert!(unsets_a_known_mode(setup(CODEX, None), setup(CLAUDE, None)));
    // Nothing changes, the mode stays set, or the start mode is known.
    assert!(!unsets_a_known_mode(setup(CLAUDE, None), setup("claude-acp", None)));
    assert!(!unsets_a_known_mode(setup(CLAUDE, Some("default")), setup(CLAUDE, Some("plan"))));
    assert!(!unsets_a_known_mode(setup(CLAUDE, Some("default")), setup(CODEX, None)));
    assert!(!unsets_a_known_mode(setup(CLAUDE, Some("bypassPermissions")), setup(CLAUDE, None)));
}

#[test]
fn the_best_asking_mode_lets_the_agent_act_once_the_user_agrees() {
    let best = |modes: &[&'static str]| modes.iter().copied().min_by_key(|mode| asking_rank(mode).unwrap_or(usize::MAX));
    assert_eq!(best(&["plan", "acceptEdits", "default"]), Some("default"));
    assert_eq!(best(&["agent", "read-only"]), Some("read-only"));
    assert_eq!(best(&["plan", "ask", "agent"]), Some("ask"));
    for mode in ["agent", "auto", "accept-edits", "bypassPermissions", "architect"] {
        assert_eq!(asking_rank(mode), None, "{mode}");
    }
    assert!(is_read_only("ask") && is_read_only("plan"));
    assert!(!is_read_only("read-only") && !is_read_only("default"));
}
