use serde_json::{Value, json};

use super::*;

fn member(brain: Value) -> CrewMemberView {
    serde_json::from_value(json!({"id": "sari", "name": "Sari", "brain": brain})).expect("a member")
}

#[test]
fn without_a_mode_the_agents_own_start_counts() {
    let asks = |agent: &str| member_asks(&member(json!({"agentId": agent, "mode": null, "configOptions": {}})));
    for agent in ["acp-registry:codex-acp", "cursor", "devin"] {
        assert_eq!(asks(agent), Asks::SomeThings, "{agent}");
    }
    // Its own settings say how a new chat of it starts.
    assert_eq!(asks("acp-registry:claude-acp"), Asks::Unsaid);
    assert_eq!(asks("my-agent"), Asks::Unsaid);
    let bare: CrewMemberView = serde_json::from_value(json!({"id": "sari", "name": "Sari"})).expect("a member");
    assert_eq!(member_asks(&bare), Asks::Unsaid);
}

#[test]
fn a_picked_mode_counts_instead_of_the_agents_start() {
    let asks = |mode: &str| member_asks(&member(json!({"agentId": "codex-acp", "mode": mode})));
    assert_eq!(asks("read-only"), Asks::First);
    assert_eq!(asks("agent"), Asks::SomeThings);
    assert_eq!(asks("agent-full-access"), Asks::Never);
    assert_eq!(asks("brand-new"), Asks::Unsaid);
    assert_eq!(asks("dontAsk"), Asks::Refuses);
    let as_option = member(json!({"agentId": "codex-acp", "configOptions": {"mode": "read-only", "effort": "high"}}));
    assert_eq!(member_asks(&as_option), Asks::First);
}

#[test]
fn the_least_careful_option_counts() {
    let asks = |options: Value| member_asks(&member(json!({"agentId": "claude-acp", "mode": "plan", "configOptions": options})));
    assert_eq!(asks(json!({"approval_policy": "on-request", "sandbox": "on"})), Asks::First);
    assert_eq!(asks(json!({"approval_policy": "on-failure"})), Asks::SomeThings);
    assert_eq!(asks(json!({"approval_policy": "on-failure", "skip_permissions": "true"})), Asks::Never);
}

fn host() -> AsksView {
    AsksView::read(Some(&json!({
        "members": {"sari": {"level": "some", "mode": "default"}, "leo": {"level": "some", "mode": "acceptEdits"}},
        "agents": {
            "claude-acp": {"level": "some", "mode": "default"},
            "kilo": {"level": "first", "mode": "ask", "readOnly": true},
            "opencode": {"level": "never", "mode": "build"},
        },
        "groups": {"shop": {"sari": {"level": "never"}, "leo": {"level": "sometimes", "readOnly": true}, "odd": 3}},
        "ownModeNotSet": {"mia": {"wanted": "auto"}, "leo": {"mode": "ask", "wanted": "agent"}},
    })))
    .expect("a view")
}

#[test]
fn the_hosts_word_on_a_member_counts() {
    let host = host();
    let on = |id: &str, agent: &str| CrewMemberView { id: id.into(), ..member(json!({"agentId": agent, "mode": "default"})) };
    let says = |id: &str| member_says(Some(&host), &on(id, "acp-registry:claude-acp"));
    assert_eq!(says("sari"), Asks::Unsaid, "the agent's own word is not a promise");
    assert_eq!(says("leo"), Asks::SomeThings);
    assert_eq!(says("mia"), Asks::Unsaid, "not known, whatever its mode is called");
    assert_eq!(member_says(None, &on("mia", "claude-acp")), Asks::Unsaid, "a host that sets no mode promises nothing");
    let auto = CrewMemberView { id: "mia".into(), ..member(json!({"agentId": "claude-acp", "mode": "acceptEdits"})) };
    assert_eq!(member_says(None, &auto), Asks::SomeThings, "but a mode known to act unasked is named");
    assert_eq!(host.held_back("leo").as_deref(), Some("Still in ask mode"));
    assert_eq!(host.held_back("mia").as_deref(), Some("Not in their own mode yet"));
    assert_eq!(host.held_back("sari"), None);
}

#[test]
fn a_hire_reads_as_the_host_will_run_it() {
    let host = host();
    let none: [(&str, &str); 0] = [];
    let says = |agent: &str| hire_says(Some(&host), agent, None, none);
    assert_eq!(says("acp-registry:kilo"), Asks::OnlyAnswers);
    assert_eq!(says("opencode"), Asks::Cannot);
    assert_eq!(says("codex-acp"), Asks::Unsaid, "one it does not name");
    assert_eq!(hire_says(None, "codex-acp", None, none), Asks::SomeThings);
    assert_eq!(hire_says(Some(&host), "kilo", Some("ask"), [("mode", "ask")]), Asks::OnlyAnswers);
    assert_eq!(hire_says(Some(&host), "kilo", Some("code"), none), mode_asks("code").max(Asks::First), "another mode was picked");
    assert_eq!(hire_says(Some(&host), "kilo", None, [("skip_permissions", "true")]), Asks::Never);
    assert!(host.asking_mode("kilo", "ask") && !host.asking_mode("opencode", "build") && !host.asking_mode("kilo", "plan"));
}

#[test]
fn a_group_is_only_known_where_the_host_names_it() {
    let host = host();
    assert!(host.holds_groups());
    assert_eq!(host.in_group("shop", "sari").map(|reach| reach.level), Some(Level::Never));
    let leo = host.in_group("shop", "leo").expect("known");
    assert_eq!((leo.level, leo.read_only), (Level::Some, true), "a level this app does not know promises nothing");
    assert_eq!(host.in_group("shop", "odd"), None);
    assert_eq!(host.in_group("other", "sari"), None);
    let new = |agent: &str, mode: &str| {
        let reach = |brain: Value| host.in_new_group(&member(brain)).map(|reach| (reach.level, reach.read_only));
        let as_mode = reach(json!({"agentId": agent, "mode": mode}));
        assert_eq!(as_mode, reach(json!({"agentId": agent, "configOptions": {"mode": mode}})), "{agent}, {mode}");
        as_mode
    };
    for mode in ["", "ask", "acceptEdits"] {
        assert_eq!(new("kilo", mode), Some((Level::First, true)), "{mode}: none, the asking one, and one that gives way");
    }
    assert_eq!(new("kilo", "plan"), None, "the host may keep it, and nothing here says what it does");
    assert_eq!(new("acp-registry:opencode", "plan"), Some((Level::Never, false)));
    assert_eq!(new("claude-acp", ""), Some((Level::Some, false)));
    let with = |id: &str, value: &str| host.in_new_group(&member(json!({"agentId": "kilo", "configOptions": {id: value}}))).is_some();
    assert!(!with("auto_approve", "true") && with("auto_approve", "false"));
    assert!(with("sandbox", "off"), "it may still ask");
    assert_eq!(new("my-agent", ""), None);
    let older = AsksView::read(Some(&json!({"members": {}, "agents": {}}))).expect("a view");
    assert!(!older.holds_groups());
    assert_eq!(AsksView::read(None), None);
    assert_eq!(AsksView::read(Some(&json!(null))), None);
}

#[test]
fn an_ai_acts_unasked_when_it_is_known_to_or_when_nothing_holds_it() {
    let host = host();
    let on = |id: &str, brain: Value, free: bool| {
        let approvals = if free { "allowAll" } else { "askFirst" };
        let member: CrewMemberView =
            serde_json::from_value(json!({"id": id, "name": "Sari", "brain": brain, "approvals": approvals})).expect("a member");
        acts_unasked(Some(&host), &member)
    };
    let assistant = || json!({"agentId": "claude-acp", "mode": "default"});
    assert!(!on("sari", assistant(), false), "only its own word, which is no warning");
    assert!(on("leo", assistant(), false), "the host has another mode for it");
    assert!(!on("mia", assistant(), false), "not known");
    assert!(!on("mia", assistant(), true), "the mode it keeps asks");
    assert!(on("mia", json!({"agentId": "claude-acp"}), true), "its own settings may start it in any mode");
    assert!(on("mia", json!({"agentId": "opencode"}), true), "it has no mode that asks");
    assert!(on("mia", json!({"agentId": "claude-acp", "mode": "acceptEdits"}), true), "the mode it keeps acts unasked");
    assert!(acts_unasked(None, &member(json!({"agentId": "claude-acp", "mode": "acceptEdits"}))), "an older host");
}
