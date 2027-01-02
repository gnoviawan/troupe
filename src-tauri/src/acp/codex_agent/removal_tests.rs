use super::*;
use crate::acp::codex_agent::CodexLaunchAuth;

#[tokio::test]
async fn an_agent_recorded_during_or_after_a_removal_must_leave() {
    let root = tempfile::tempdir().unwrap();
    let service = CodexAgentService::with_logins_for_test(root.path(), &[]);
    let work = service.insert_profile("Work").unwrap().id;
    let agent = AgentId::new();
    service.note_live_agent(&agent, &CodexLaunchAuth::Account(work.clone()));
    assert_eq!(service.live_agents_on(&work), vec![agent.clone()]);
    assert!(!service.agent_account_leaving(&agent));

    let removal = service.begin_removal(&work).await.unwrap();
    assert!(service.agent_account_leaving(&agent));
    drop(removal);
    assert!(!service.agent_account_leaving(&agent));

    service.remove_account(&work).await.unwrap();
    assert!(service.agent_account_leaving(&agent));
}

#[tokio::test]
async fn nothing_begins_for_the_builtin_or_an_unknown_account() {
    let root = tempfile::tempdir().unwrap();
    let service = CodexAgentService::with_logins_for_test(root.path(), &[]);
    assert!(service.begin_removal("default").await.is_none());
    assert!(service.begin_removal("ffff").await.is_none());
    let none = CodexAgentService::without_host_state();
    assert!(none.begin_removal("ab12").await.is_none());
}
