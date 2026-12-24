#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;

/// What the CI job "Claude asks first" gives the real adapter.
const PINNED: &str = include_str!("ask_rules_options.json");

fn profile(config_id: &str) -> AgentRuntimeProfile {
    AgentRuntimeProfile::resolve(&AgentConfig {
        config_id: Some(config_id.to_string()),
        name: "agent".to_string(),
        command: "agent".to_string(),
        args: Vec::new(),
        env: HashMap::new(),
        allow_terminal: false,
    })
}

fn meta_text(profile: &AgentRuntimeProfile, rules: AskRules) -> Option<String> {
    session_meta(profile, rules, None).map(|meta| serde_json::to_string(&meta).unwrap())
}

#[test]
fn the_options_are_the_ones_the_adapter_job_uses() {
    let pinned: Value = serde_json::from_str(PINNED).unwrap();
    let claude = profile("acp-registry:claude-acp");
    for (name, rules) in [
        ("all", AskRules::All),
        ("allButEdits", AskRules::AllButEdits),
    ] {
        let meta = session_meta(&claude, rules, None).unwrap();
        let options = &meta["claudeCode"]["options"];
        assert_eq!(options["settings"], pinned[name]["settings"], "{name}");
        assert_eq!(options["thinking"]["display"], "summarized", "{name}");
        assert_eq!(options.as_object().unwrap().len(), 2, "{name}");
    }
}

/// A chat that is no member's, or whose member does not ask, is opened as
/// before there were ask rules, to the byte.
#[test]
fn a_chat_that_need_not_ask_is_opened_as_before() {
    // Through `Value`, whose key order follows a feature of `serde_json`.
    let before: Value = serde_json::from_str(
        r#"{"claudeCode":{"options":{"thinking":{"type":"adaptive","display":"summarized"}}}}"#,
    )
    .unwrap();
    let claude = profile("acp-registry:claude-acp");
    assert_eq!(meta_text(&claude, AskRules::None), Some(before.to_string()));
    for rules in [AskRules::None, AskRules::AllButEdits, AskRules::All] {
        assert_eq!(meta_text(&profile("acp-registry:codex-acp"), rules), None);
    }
}

/// A headless session loads none of the user's settings, so it needs no rules.
#[test]
fn a_headless_session_keeps_its_own_options() {
    let claude = profile("acp-registry:claude-acp");
    let allowlist = ToolAllowlist::default();
    let expected = with_headless_options(summarized_thinking_meta(), &allowlist);
    assert_eq!(
        session_meta(&claude, AskRules::All, Some(&allowlist)),
        Some(expected)
    );
}

#[test]
fn a_mode_that_acts_on_its_own_is_not_undone() {
    let rules = |mode| AskRules::for_mode("claude-acp", mode);
    for mode in [
        None,
        Some("default"),
        Some("dontAsk"),
        Some("plan"),
        Some("new-one"),
    ] {
        assert_eq!(rules(mode), AskRules::All, "{mode:?}");
    }
    assert_eq!(rules(Some("acceptEdits")), AskRules::AllButEdits);
    assert_eq!(rules(Some("auto")), AskRules::None);
}
