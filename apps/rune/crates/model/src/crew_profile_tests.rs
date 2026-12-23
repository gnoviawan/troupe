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
    profiles(&view(json!([profile]))).pop().expect("a profile")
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
    assert!(!profile.allows_everything);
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
fn what_a_profile_may_do_without_asking_is_never_copied() {
    let allowed = with("approvals", json!("allowAll"));
    let bypass = with("mode", json!("bypassPermissions"));
    let full = with("mode", json!("agent-full-access"));
    let option = with("configOptions", json!({"mode": "bypassPermissions", "effort": "high"}));
    let shortcut = with("configOptions", json!({"skip_permissions": "true", "effort": "high"}));
    let sandbox = with("configOptions", json!({"sandbox": "off", "effort": "high"}));
    for profile in [allowed, bypass, full, option, shortcut, sandbox] {
        assert!(profile.allows_everything);
        let member = hired(&profile, "assistant");
        assert!(member.get("approvals").is_none(), "the host starts at ask");
        let copied = member["brain"].to_string();
        for word in ["bypass", "full-access", "skip_permissions", "sandbox"] {
            assert!(!copied.contains(word), "{copied}");
        }
    }
    let careful = with("configOptions", json!({"sandbox": "on", "skip_permissions": "false"}));
    assert!(!careful.allows_everything);
    assert_eq!(careful.options.len(), 2);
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
    let list = profiles(&view(json!([made_up, {"id": "no-agent"}, reviewer()])));
    assert_eq!(list.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["reviewer"]);
    assert!(profiles(&json!({})).is_empty());
}

#[test]
fn a_long_list_names_three_and_counts_the_rest() {
    let many: Vec<Profile> = ["a", "b", "c", "d", "e"].into_iter().map(|id| with("id", json!(id))).collect();
    assert_eq!(names(&many), "a, b, c and 2 more");
    assert_eq!(names(&many[..3]), "a, b, c");
    assert_eq!(names(&[]), "");
}
