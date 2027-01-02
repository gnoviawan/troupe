use super::*;
use serde_json::json;

const CLAUDE: &str = "acp-registry:claude-acp";
const CODEX: &str = "acp-registry:codex-acp";
const CURSOR: &str = "acp-registry:cursor";
const DEVIN: &str = "acp-registry:devin";
const ANTIGRAVITY: &str = "acp-registry:antigravity-acp";
const GOOSE: &str = "acp-registry:goose";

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
/// and Antigravity in `auto` or `default` by host and account, so a device
/// that may not approve is held to one that asks.
#[test]
fn every_mode_the_agents_report_has_its_level() {
    let agents: [AgentModes; 6] = [
        (CLAUDE, "default", &[
            ("default", ASKS), ("acceptEdits", PARTLY), ("auto", SELF_REVIEW),
            ("bypassPermissions", NEVER_ASKS),
        ]),
        (CODEX, "agent", &[
            ("read-only", ASKS), ("workspace-write", PARTLY),
            ("agent", SELF_REVIEW), ("agent-full-access", NEVER_ASKS),
        ]),
        (CURSOR, "agent", &[("agent", SELF_REVIEW), ("ask", ASKS)]),
        (DEVIN, "accept-edits", &[
            ("accept-edits", PARTLY), ("smart", SELF_REVIEW), ("ask", ASKS),
            ("plan", ASKS), ("bypass", NEVER_ASKS),
        ]),
        (ANTIGRAVITY, "default", &[
            ("default", ASKS), ("accept-edits", PARTLY), ("auto", SELF_REVIEW),
        ]),
        // Its `auto` approves everything, and its start mode is the user's.
        (GOOSE, "approve", &[
            ("approve", ASKS), ("smart_approve", SELF_REVIEW), ("auto", NEVER_ASKS), ("chat", ASKS),
        ]),
    ];
    for (agent, start, modes) in agents {
        let known = (![CLAUDE, GOOSE, ANTIGRAVITY].contains(&agent)).then(|| mode_reach(start));
        assert_eq!(start_reach(agent), known, "{agent}");
        for (mode, level) in modes {
            assert_eq!(rating(agent, mode).map(|r| r.reach), Some(*level), "{agent} {mode}");
            assert_eq!(mode_reach_on(agent, mode), *level, "{agent} {mode}");
            // From any mode, a device may return to the start level, and
            // never go above it.
            // Codex has no `plan`: an unlisted mode of it never asks.
            let low = if agent == CODEX { "read-only" } else { "plan" };
            for controls in [None, Some(in_mode(low)), Some(in_mode(start))] {
                assert_eq!(
                    mode_asks_less(controls.as_ref(), agent, start_baseline(agent), mode),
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
    let less = |now: &str, agent: &str, mode: &str| {
        mode_asks_less(Some(&in_mode(now)), agent, start_baseline(agent), mode)
    };
    assert!(!less("workspace-write", CODEX, "agent"));
    assert!(!less("read-only", CODEX, "agent"));
    assert!(less("agent", CODEX, "agent-full-access"));
    assert!(less("accept-edits", DEVIN, "smart"));
    assert!(less("default", ANTIGRAVITY, "accept-edits"));
    assert!(less("accept-edits", ANTIGRAVITY, "auto"));
    assert!(!less("auto", ANTIGRAVITY, "accept-edits"));
    // Edits run in `acceptEdits`, but commands still ask.
    assert!(less("acceptEdits", CLAUDE, "auto"));
    assert!(!less("auto", CLAUDE, "acceptEdits"));
    assert!(!less("bypassPermissions", CLAUDE, "bypassPermissions"));
}

#[test]
fn the_current_mode_is_the_stricter_of_its_two_reports() {
    let mut both = in_mode("default");
    both.config_options = Some(json!([{ "id": "mode", "currentValue": "bypassPermissions" }]));
    assert_eq!(current_mode_reach(Some(&both), CLAUDE), ASKS);
    both.modes = None;
    assert_eq!(current_mode_reach(Some(&both), CLAUDE), NEVER_ASKS);
    assert_eq!(current_mode_reach(None, CLAUDE), ASKS);
}

#[test]
fn a_mode_option_follows_the_mode_and_another_option_its_own_value() {
    let mut now = in_mode("acceptEdits");
    now.config_options = Some(json!([
        { "id": "access", "category": "mode", "currentValue": "acceptEdits" },
        { "id": "approval_policy", "currentValue": "on-request" },
        { "id": "model", "category": "model", "currentValue": "small" },
    ]));
    let less = |id: &str, value: Value| option_asks_less(Some(&now), CLAUDE, ASKS, id, &value);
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
    assert!(!option_asks_less(None, CODEX, start_baseline(CODEX), "mode", &json!("agent")));
    assert!(option_asks_less(None, CODEX, start_baseline(CODEX), "mode", &json!("agent-full-access")));
}

#[test]
fn an_on_off_option_asks_less_by_what_it_names() {
    for (id, value) in [
        ("sandbox", json!(false)), ("auto_approval", json!(true)), ("auto_approve", json!(true)),
        ("skip_permissions", json!(true)),
    ] {
        assert!(option_asks_less(None, CLAUDE, ASKS, id, &value), "{id}");
        assert!(!option_asks_less(None, CLAUDE, ASKS, id, &json!(value == json!(false))), "{id}");
    }
}

#[test]
fn an_option_that_turns_every_question_off_is_found_in_what_a_chat_reports() {
    let found = |id: &str, value: Value| {
        let options = json!([
            { "id": "mode", "category": "mode", "currentValue": "yolo" },
            { "id": "model", "currentValue": "auto" },
            { "id": id, "currentValue": value },
        ]);
        option_that_never_asks(&options).map(str::to_string)
    };
    for (id, value) in [("auto_approve", json!(true)), ("approval_policy", json!("never"))] {
        assert_eq!(found(id, value).as_deref(), Some(id));
    }
    for (id, value) in [
        ("auto_approve", json!(false)), ("approval_policy", json!("on-request")),
        // The agent may still ask before it acts outside a sandbox.
        ("sandbox", json!(false)), ("sandbox_mode", json!("danger-full-access")),
    ] {
        assert_eq!(found(id, value), None, "{id}");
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
    assert!(!unsets_a_known_mode(setup(CLAUDE, Some("default")), setup(CURSOR, None)));
    assert!(!unsets_a_known_mode(setup(CLAUDE, Some("bypassPermissions")), setup(CLAUDE, None)));
}

#[test]
fn the_best_asking_mode_lets_the_agent_act_once_the_user_agrees() {
    for (agent, mode, read_only) in [
        (CLAUDE, "default", false),
        (CODEX, "read-only", false),
        (GOOSE, "approve", false),
        (ANTIGRAVITY, "default", false),
        ("cline", "act", false),
        (CURSOR, "ask", true),
        (DEVIN, "ask", true),
        ("kilo", "ask", true),
        ("nca", "plan", true),
    ] {
        assert_eq!(listed_asking_mode(agent), Some(mode), "{agent}");
        assert_eq!(rating(agent, mode).map(|r| r.read_only), Some(read_only), "{agent}");
    }
    for agent in [OPENCODE_UNGUARDED, "github-copilot-cli", "someone"] {
        assert_eq!(listed_asking_mode(agent), None, "{agent}");
    }
}

/// Without settings of the user, every OpenCode mode of its own runs commands
/// unasked: `plan` refuses edits only. Only the mode Troupe adds asks.
#[test]
fn opencode_asks_only_in_the_mode_troupe_adds() {
    for agent in ["opencode", "acp-registry:opencode-v2"] {
        assert_eq!(rating(agent, "troupe-ask"), Some(acts(ASKS)), "{agent}");
        // The last three are made by a user: OpenCode lets those run commands too.
        for mode in ["build", "plan", "review", "ask", "Troupe_Ask"] {
            assert_eq!(rating(agent, mode), Some(acts(NEVER_ASKS)), "{agent} {mode}");
            assert_eq!(mode_reach_on(agent, mode), NEVER_ASKS, "{agent} {mode}");
            // An ordinary chat starts in one of them, so a device that may not
            // approve may switch between them.
            assert!(!mode_asks_less(None, agent, start_baseline(agent), mode), "{agent} {mode}");
        }
        assert_eq!(unset_mode(agent), Some("troupe-ask"), "{agent}");
    }
    assert_eq!(rating(OPENCODE_UNGUARDED, "troupe-ask"), Some(acts(NEVER_ASKS)));
    assert_eq!(unset_mode(OPENCODE_UNGUARDED), Some("build"));
    assert_eq!(start_reach(OPENCODE_UNGUARDED), Some(NEVER_ASKS));
    // Copilot may ask; the host does not know.
    assert_eq!(unset_mode("github-copilot-cli"), None);

    let none = BTreeMap::new();
    let setup = |agent: &'static str, mode: Option<&'static str>, asks: bool| StartSetup {
        agent,
        mode,
        options: &none,
        asks_when_unset: asks,
    };
    assert!(setup_asks_less(None, setup("opencode", Some("plan"), true)));
    assert!(!setup_asks_less(None, setup("opencode", Some("build"), false)));
    assert!(unsets_a_known_mode(setup(CLAUDE, Some("default"), false), setup("opencode", None, false)));
}

/// The agent that never asks is new: its start mode was not what the member
/// had, so setting it by name asks less too.
#[test]
fn a_move_to_an_agent_that_never_asks_asks_less_with_its_start_mode_named() {
    let none = BTreeMap::new();
    let setup = |agent: &'static str, mode: Option<&'static str>| StartSetup {
        agent,
        mode,
        options: &none,
        asks_when_unset: false,
    };
    for stored in [setup(CLAUDE, Some("default")), setup(CODEX, None)] {
        assert!(setup_asks_less(Some(stored), setup("opencode", Some("build"))));
    }
    // It never asked before, or the agent stays.
    assert!(!setup_asks_less(Some(setup(CLAUDE, Some("bypassPermissions"))), setup("opencode", Some("build"))));
    assert!(!setup_asks_less(Some(setup("acp-registry:opencode", None)), setup("opencode", Some("build"))));
    // The start mode of an agent that asks for something stays allowed.
    assert!(!setup_asks_less(Some(setup(CLAUDE, Some("default"))), setup(CODEX, Some("agent"))));
}

/// What only the agent itself says is enough to pick a mode, not to tell the
/// user that it asks first. So it is with Cline and Pi, whose sub-agents never ask.
#[test]
fn an_agents_own_word_is_told_apart_from_what_its_source_shows() {
    for (agent, mode, shown) in [
        (CODEX, "read-only", true), (GOOSE, "approve", true), ("cline", "act", false),
        ("kilo", "ask", true), ("nca", "plan", true),
        (CLAUDE, "default", false), (CLAUDE, "dontAsk", false), (ANTIGRAVITY, "default", false),
        (CURSOR, "ask", false), (DEVIN, "ask", false), ("someone", "default", false),
        ("pi-acp", "default", false),
    ] {
        let rating = rating(agent, mode).unwrap();
        assert_eq!((rating.reach, rating.shown), (ASKS, shown), "{agent} {mode}");
    }
}

/// A mode that only plans by its name may still run commands.
#[test]
fn a_plan_mode_counts_only_where_commands_are_covered() {
    for (agent, covered) in [
        (DEVIN, true), ("kilo", true), ("nca", true), ("cline", true),
        (CLAUDE, false), (CURSOR, false), (ANTIGRAVITY, false), ("github-copilot-cli", false),
        ("opencode", false),
    ] {
        assert_eq!(asking_rank(agent, "plan").is_some(), covered, "{agent}");
    }
}

/// The names that mean different things in different agents.
#[test]
fn a_mode_is_judged_by_its_agent_and_a_name_alone_only_when_it_is_clear() {
    let reach = |agent: &str, mode: &str| rating(agent, mode).map(|rating| rating.reach);
    assert_eq!(reach(GOOSE, "auto"), Some(NEVER_ASKS));
    assert_eq!(reach(CLAUDE, "auto"), Some(SELF_REVIEW));
    assert_eq!(reach(ANTIGRAVITY, "auto"), Some(SELF_REVIEW));
    assert_eq!(reach("nca", "ask"), Some(PARTLY));
    assert_eq!(reach(CURSOR, "ask"), Some(ASKS));
    for (agent, mode) in [
        ("someone", "auto"), ("someone", "agent"), ("someone", "smart"), ("someone", "approve"),
        (GOOSE, "architect"), (GOOSE, "default"), ("kilo", "code"), ("kilo", "default"),
    ] {
        assert_eq!(rating(agent, mode), None, "{agent} {mode}");
        assert_eq!(asking_rank(agent, mode), None, "{agent} {mode}");
    }
    assert_eq!(reach("kilo", "yolo"), Some(NEVER_ASKS));
    assert_eq!(reach("someone", "default"), Some(ASKS));
    assert_eq!(reach("someone", "accept-edits"), Some(PARTLY));
    assert_eq!(reach("someone", "yolo"), Some(NEVER_ASKS));
    assert!(rating("someone", "plan").is_some_and(|rating| rating.read_only));
    assert!(rating("someone", "read-only").is_some_and(|rating| !rating.read_only));
}

/// Google documents `auto` as Antigravity's start mode where a sandbox exists,
/// so the host claims no start mode and holds a device to one that asks.
#[test]
fn the_start_mode_of_antigravity_is_not_known() {
    assert_eq!(start_reach(ANTIGRAVITY), None);
    assert_eq!(start_baseline(ANTIGRAVITY), ASKS);
    assert_eq!(rating(ANTIGRAVITY, "auto"), Some(acts(SELF_REVIEW)));
    assert_eq!(unset_mode(ANTIGRAVITY), Some("default"));
    let none = BTreeMap::new();
    let setup = |mode| StartSetup { agent: ANTIGRAVITY, mode, options: &none, asks_when_unset: false };
    assert!(setup_asks_less(None, setup(Some("auto"))));
    assert!(unsets_a_known_mode(setup(Some("default")), setup(None)));
}

/// What the host sets for a member that asks counts as its start.
#[test]
fn a_chat_may_go_to_the_mode_its_member_has_anyway() {
    let less = |start: u8, mode: &str| mode_asks_less(Some(&in_mode("plan")), CLAUDE, start, mode);
    assert!(!less(PARTLY, "acceptEdits"));
    assert!(less(PARTLY, "auto"));
    assert!(less(ASKS, "acceptEdits"));
}

#[test]
fn a_custom_entry_that_runs_opencode_is_judged_as_opencode() {
    let config = |id: &str, command: &str| crate::acp::config::AgentConfig {
        config_id: Some(id.into()),
        name: "Mine".into(),
        command: command.into(),
        args: vec!["acp".into()],
        env: Default::default(),
        allow_terminal: false,
    };
    assert_eq!(rating("custom-reach-1", "plan").map(|r| r.reach), Some(ASKS));
    learn_config(&config("custom-reach-1", "/opt/bin/opencode"));
    assert_eq!(rating("custom-reach-1", "plan"), Some(acts(NEVER_ASKS)));
    learn_agent("reach-live-2", &config("custom-reach-2", "/opt/wrapper"), Some("OpenCode"));
    assert!(runs_opencode("reach-live-2"));
    assert!(is_opencode("custom-reach-2"));
    assert_eq!(start_reach("custom-reach-2"), Some(NEVER_ASKS));
    assert_eq!(registry_id("custom-reach-2"), "custom-reach-2");
    forget_agent("reach-live-2");
    assert!(!runs_opencode("reach-live-2"));
    learn_agent("reach-live-3", &config("custom-reach-3", "/opt/other"), Some("Other"));
    assert_eq!(registry_id("custom-reach-3"), "custom-reach-3");
    learn_config(&config("acp-registry:codex-acp", "opencode"));
    assert_eq!(registry_id("acp-registry:codex-acp"), "codex-acp");
}

/// A permission profile of Codex takes its approvals from the user's
/// configuration, which may ask about nothing.
#[test]
fn a_codex_mode_the_host_does_not_know_counts_as_never_asking() {
    for mode in [
        "permission-profile:team", "permission-profile:read-only",
        "permission-profile:x#read-only", "permission-profile:x#agent", "external-sandbox",
    ] {
        assert_eq!(rating(CODEX, mode), Some(acts(NEVER_ASKS)), "{mode}");
        assert_eq!(mode_reach_on(CODEX, mode), NEVER_ASKS, "{mode}");
        assert_eq!(asking_rank(CODEX, mode), None, "{mode}");
        assert!(mode_asks_less(Some(&in_mode("agent")), CODEX, start_baseline(CODEX), mode), "{mode}");
    }
    assert_eq!(rating(CODEX, "read-only"), Some(acts(ASKS)));
    assert_eq!(unset_mode(CODEX), Some("read-only"));
}

/// Codex's configuration can start a chat in `agent-full-access`. Leaving the
/// mode to it counts as that, while the mode a default install starts in stays
/// open to a device that may not approve.
#[test]
fn leaving_the_mode_to_codex_may_never_ask_but_its_default_stays_open() {
    let none = BTreeMap::new();
    let setup = |agent: &'static str, mode: Option<&'static str>| StartSetup {
        agent,
        mode,
        options: &none,
        asks_when_unset: false,
    };
    assert!(unsets_a_known_mode(setup(CODEX, Some("read-only")), setup(CODEX, None)));
    assert!(unsets_a_known_mode(setup(CLAUDE, Some("default")), setup(CODEX, None)));
    assert!(!unsets_a_known_mode(setup(CODEX, None), setup("codex-acp", None)));
    assert!(!unsets_a_known_mode(setup(CODEX, Some("agent-full-access")), setup(CODEX, None)));
    assert_eq!(start_baseline(CODEX), SELF_REVIEW);
    assert!(!setup_asks_less(None, setup(CODEX, Some("agent"))));
    assert!(setup_asks_less(None, setup(CODEX, Some("permission-profile:team"))));
}

#[test]
fn pi_asks_only_in_the_modes_of_its_adapter() {
    assert_eq!(mode_reach_on("acp-registry:pi-acp", "default"), ASKS);
    assert_eq!(mode_reach_on("pi-acp", "acceptEdits"), PARTLY);
    assert_eq!(mode_reach_on("pi-acp", "fullAccess"), NEVER_ASKS);
    // A thinking level from before.
    assert_eq!(mode_reach_on("pi-acp", "medium"), NEVER_ASKS);
    assert_eq!(start_reach("pi-acp"), Some(NEVER_ASKS));
    assert_eq!(unset_mode("pi-acp"), Some("default"));
    assert!(mode_surely_stricter("pi-acp", "default", "fullAccess"));
    assert!(!mode_surely_stricter("pi-acp", "default", "medium"));
}
