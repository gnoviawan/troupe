use serde_json::{Value, json};

use super::*;

fn view(profiles: Value) -> Value {
    json!({ "profiles": profiles })
}

fn reviewer() -> Value {
    json!({
        "id": "reviewer", "agentId": "assistant", "agentName": "Assistant", "enabled": true,
        "model": "large", "mode": "plan", "configOptions": {"effort": "high"},
        "approvals": "ask", "description": "Reviews changes.", "implicit": false
    })
}

fn one(profile: Value) -> Profile {
    profiles(&view(json!([profile])), None).pop().expect("a profile")
}

fn with(key: &str, value: Value) -> Profile {
    let mut profile = reviewer();
    profile[key] = value;
    one(profile)
}

fn hired(profile: &Profile, agent: &str) -> Value {
    let mut member = json!({"id": "sari", "brain": {"agentId": agent, "mode": null, "configOptions": {}}});
    profile.fill(&mut member);
    member
}

#[test]
fn a_profile_fills_the_members_brain_and_says_where_it_came_from() {
    let profile = one(reviewer());
    assert_eq!((profile.model.as_str(), profile.description.as_str()), ("large", "Reviews changes."));
    assert!(profile.left_out.is_empty());
    assert_eq!(
        hired(&profile, "assistant"),
        json!({"id": "sari", "fromProfile": "reviewer", "brain": {"agentId": "assistant", "mode": "plan", "configOptions": {"effort": "high"}}})
    );
}

#[test]
fn another_agent_keeps_none_of_the_profiles_own_settings() {
    let member = hired(&one(reviewer()), "other");
    assert_eq!(member["fromProfile"], "reviewer");
    assert_eq!(member["brain"], json!({"agentId": "other", "mode": null, "configOptions": {}}));
}

#[test]
fn only_a_mode_known_to_ask_first_is_copied() {
    for mode in ["default", "plan", "read-only", "dontAsk", "https://agent.test/modes#ask"] {
        let profile = with("mode", json!(mode));
        assert_eq!((profile.mode.as_deref(), profile.left_out.len()), (Some(mode), 0));
    }
    for mode in ["auto", "acceptEdits", "accept-edits", "smart", "agent", "bypassPermissions", "agent-full-access", "yolo", "brand-new"] {
        let profile = with("mode", json!(mode));
        assert_eq!(profile.left_out, [format!("the {mode} mode")]);
        assert_eq!(hired(&profile, "assistant")["brain"]["mode"], Value::Null, "{mode}");
    }
}

#[test]
fn the_hosts_word_on_a_mode_counts_and_not_its_name() {
    let asks = json!({"agents": {
        "assistant": {"level": "some", "mode": "approve"},
        "coder": {"level": "never", "mode": "ask"},
    }});
    let asks = AsksView::read(Some(&asks));
    let copied = |agent: &str, mode: &str| {
        let mut profile = reviewer();
        profile["agentId"] = json!(agent);
        profile["mode"] = json!(mode);
        profiles(&view(json!([profile])), asks.as_ref()).pop().expect("a profile").mode
    };
    assert_eq!(copied("acp-registry:assistant", "approve").as_deref(), Some("approve"));
    for (agent, mode) in [("assistant", "plan"), ("coder", "ask"), ("nobody-knows", "ask")] {
        assert_eq!(copied(agent, mode), None, "{agent} {mode}");
    }
}

#[test]
fn only_an_approval_option_known_to_ask_first_is_copied() {
    let lax = [
        ("mode", "auto"),
        ("approval_policy", "on-failure"),
        ("approval_policy", "never"),
        ("sandbox_mode", "workspace-write"),
        ("sandbox", "off"),
        ("skip_permissions", "true"),
        ("auto_approval", "on"),
        ("auto_approve", "true"),
        ("permission_level", "brand-new"),
    ];
    for (id, value) in lax {
        let profile = with("configOptions", json!({"effort": "high", id: value}));
        assert_eq!(profile.left_out.len(), 1, "{id} {value}");
        assert_eq!(hired(&profile, "assistant")["brain"]["configOptions"], json!({"effort": "high"}), "{id} {value}");
    }
    let careful = json!({"approval_policy": "on-request", "sandbox": "on", "sandbox_mode": "read-only", "skip_permissions": "false", "effort": "auto"});
    let profile = with("configOptions", careful);
    assert_eq!((profile.options.len(), profile.left_out.len()), (5, 0));
}

#[test]
fn allow_everything_is_left_out_and_a_mode_is_named_once() {
    let allowed = with("approvals", json!("allowAll"));
    assert_eq!(allowed.left_out, ["allow everything"]);
    assert!(hired(&allowed, "assistant").get("approvals").is_none(), "the host starts at ask");
    let mut twice = reviewer();
    twice["mode"] = json!("auto");
    twice["configOptions"] = json!({"mode": "auto"});
    assert_eq!(one(twice).left_out, ["the auto mode"]);
}

#[test]
fn a_profile_whose_agent_is_gone_is_listed_as_not_installed() {
    let gone = with("agentName", Value::Null);
    assert!(!gone.installed());
    assert_eq!(gone.agent_label(), "assistant");
    assert!(one(reviewer()).installed());
}

#[test]
fn an_agents_made_up_default_and_a_broken_profile_are_left_out() {
    let mut made_up = reviewer();
    made_up["implicit"] = json!(true);
    let list = profiles(&view(json!([made_up, {"id": "no-agent"}, reviewer()])), None);
    assert_eq!(list.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["reviewer"]);
    assert!(profiles(&json!({}), None).is_empty());
}

#[test]
fn a_long_list_names_three_and_counts_the_rest() {
    let many: Vec<Profile> = ["a", "b", "c", "d", "e"].into_iter().map(|id| with("id", json!(id))).collect();
    assert_eq!(names(&many), "a, b, c and 2 more");
    assert_eq!(names(&many[..3]), "a, b, c");
    assert_eq!(names(&[]), "");
}
