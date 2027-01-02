use serde_json::json;

use super::*;

struct Test;

impl Scope for Test {
    fn config_of(&self, session_id: &str) -> Option<String> {
        Some(if session_id.starts_with("custom") { "my-codex" } else { CODEX_CONFIG_ID }.to_owned())
    }
    fn project_of(&self, _: &str) -> Option<String> {
        Some("p-a".into())
    }
    fn project_at(&self, cwd: &str) -> Option<String> {
        (cwd == "/work").then(|| "p-a".to_owned())
    }
    fn fixed(&self, project_id: &str) -> bool {
        project_id == "fixed"
    }
}

fn snapshot() -> Value {
    json!({
        "accounts": [{ "id": "default", "signedIn": true }, { "id": "work", "signedIn": false }],
        "defaultAccountId": "default",
        "projectAccounts": {},
        "chatAccounts": { "own": "work" }
    })
}

fn key(rest: &str) -> String {
    format!("{CODEX_CONFIG_ID}\0/work\0project\0p-a{rest}")
}

fn add(s: &mut State, id: &str, agent: &str) {
    let session = json!({ "id": id, "agentId": agent, "status": "active", "title": id, "activeTurn": false, "openTurnId": null, "cwd": "/work" });
    s.sessions.insert(id.into(), serde_json::from_value(session).expect("a session"));
    s.agent_status.insert(agent.into(), json!("connected"));
}

#[test]
fn only_the_canonical_config_is_managed() {
    assert!(is_managed("acp-registry:codex-acp"));
    assert!(!is_managed("codex-acp"));
    assert!(!is_managed("my-codex"));
    assert!(fixes_home(Some("/home/me/.codex")));
    assert!(fixes_home(Some("~/.codex-work")));
    assert!(fixes_home(Some("$HOME/.codex-work")));
    assert!(fixes_home(Some("C:\\codex")));
    assert!(!fixes_home(Some("relative")));
    assert!(!fixes_home(None));
}

#[test]
fn chats_group_by_their_own_account() {
    let mut s = State::default();
    s.config_to_live_agent.insert(key(""), json!("a1"));
    s.config_to_live_agent.insert(key("\0chat\0own"), json!("a2"));
    add(&mut s, "c1", "a1");
    add(&mut s, "own", "a2");
    let groups = s.codex_watch(&snapshot(), &Test, &BTreeMap::new());
    assert_eq!(groups["default"].session_ids, ["c1"]);
    assert_eq!(groups["work"].session_ids, ["own"]);
    assert_eq!(groups["work"].agent_ids, ["a2"]);
}

#[test]
fn detached_and_adopted_agents_are_watched() {
    let mut s = State::default();
    s.config_to_live_agent.insert(key("\0a1"), json!("a1"));
    add(&mut s, "c1", "a1");
    add(&mut s, "own", "adopted");
    s.book.adopted_chats.insert("adopted".into(), ["own".to_owned()].into());
    let groups = s.codex_watch(&snapshot(), &Test, &BTreeMap::new());
    assert_eq!(groups["default"].agent_ids, ["a1"]);
    assert_eq!(groups["work"].agent_ids, ["adopted"]);
    assert_eq!(groups["work"].restarts[0].cwd, "/work");
}

#[test]
fn other_configs_fixed_homes_and_stopping_agents_are_left_out() {
    let mut s = State::default();
    s.config_to_live_agent.insert("my-codex\0/work\0project\0p-a".into(), json!("a1"));
    s.config_to_live_agent.insert(format!("{CODEX_CONFIG_ID}\0/x\0project\0fixed"), json!("a2"));
    s.config_to_live_agent.insert(key(""), json!("a3"));
    s.book.stopping_agents.insert("a3".into());
    add(&mut s, "c1", "a1");
    add(&mut s, "custom-1", "a4");
    add(&mut s, "c5", "a5");
    s.agent_status.remove("a5");
    assert!(s.codex_live_agents(&Test).is_empty());
}

#[test]
fn a_login_after_a_logout_clears_the_mark_and_restarts() {
    let mut s = State::default();
    s.config_to_live_agent.insert(key(""), json!("a1"));
    add(&mut s, "c1", "a1");
    let agents = s.codex_live_agents(&Test);
    let groups = s.codex_watch(&snapshot(), &Test, &BTreeMap::new());
    let marks: BTreeMap<String, Mark> = s.codex_mark_signed_out("default", &agents, &groups["default"]).into_iter().collect();
    s.config_to_live_agent.clear();
    s.sessions.get_mut("c1").expect("c1").status = SessionStatus::Closed;

    let groups = s.codex_watch(&snapshot(), &Test, &marks);
    let group = &groups["default"];
    assert_eq!(group.marked, ["c1"]);
    assert_eq!(group.restarts.len(), 1);
    let out = Some(AuthState::SignedOut);
    assert!(!step(out, AuthState::SignedIn, true, group).clear_marks);
    let login = step(out, AuthState::SignedIn, false, group);
    assert_eq!((login.action, login.clear_marks), (Action::Login, true));
    s.codex_clear_marks(&group.marked);
    assert_eq!(s.codex_marked_chats().count(), 0);
}

#[test]
fn an_auth_error_counts_for_its_projects_account() {
    let mut s = State::default();
    s.prepare_chat_errors.insert(format!("{CODEX_CONFIG_ID}\0/work\0"), json!({ "category": "auth" }));
    let groups = s.codex_watch(&snapshot(), &Test, &BTreeMap::new());
    assert!(groups["default"].auth_error);
    assert!(!groups.contains_key("work"));
}

#[test]
fn refresh_copies_only_known_login_states() {
    let mut held = snapshot();
    let mut fresh = snapshot();
    fresh["accounts"][0]["signedIn"] = Value::Null;
    fresh["accounts"][1]["signedIn"] = json!(true);
    fresh["defaultAccountId"] = json!("work");
    assert_eq!(refresh_logins(&mut held, &fresh), ["work"]);
    assert_eq!(held["accounts"][0]["signedIn"], true);
    assert_eq!(held["accounts"][1]["signedIn"], true);
    assert_eq!(held["defaultAccountId"], "default");
}
