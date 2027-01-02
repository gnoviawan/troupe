use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::acp::antigravity_agent::AntigravityAgentService;
use crate::acp::antigravity_limit::{AntigravityLimitHandle, ANTIGRAVITY_CONFIG_ID};
use crate::acp::config::{AgentConfig, AgentId};
use crate::acp::manager::AgentLaunch;
use crate::acp::worker_chats::{child_account, AccountChoice, ChildAccount};

/// Open `count` chats on one agent of `account` and return the recipe of the
/// first.
fn open(acp: &AcpManager, agent: &str, account: &str, count: usize) -> LaunchRecipe {
    let agent = AgentId(agent.to_string());
    let chats: Vec<String> = (0..count).map(|n| format!("{}-{n}", agent.0)).collect();
    acp.install_test_agent_with_sessions(agent.clone(), chats.iter().cloned().collect());
    for chat in &chats {
        acp.record_launch_for_test(
            &agent,
            chat,
            AgentLaunch {
                config: AgentConfig {
                    config_id: Some(ANTIGRAVITY_CONFIG_ID.to_string()),
                    name: "agent".to_string(),
                    command: "node".to_string(),
                    args: Vec::new(),
                    env: HashMap::new(),
                    allow_terminal: false,
                },
                project_id: Some("proj-1".to_string()),
                claude: crate::acp::claude_agent::ClaudeLaunchAuth::Unmanaged,
                codex: crate::acp::codex_agent::CodexLaunchAuth::Unmanaged,
                antigravity: AntigravityLaunchAuth::Account(account.to_string()),
            },
        );
    }
    acp.launch_recipe(&SessionId(chats[0].clone())).unwrap()
}

async fn picked<'a>(
    acp: &AcpManager,
    recipe: &LaunchRecipe,
    placing: &'a Placing,
) -> (String, Option<Placed<'a>>) {
    match child_account(acp, recipe, &AccountChoice::Auto, placing, None)
        .await
        .unwrap()
    {
        (ChildAccount::Pinned(_, account), placed) => (account.id, placed),
        (ChildAccount::FollowsProject(reason), _) => panic!("no account: {reason:?}"),
    }
}

#[tokio::test]
async fn antigravity_workers_stay_with_the_caller_then_spread_by_load() {
    let dir = tempfile::tempdir().unwrap();
    let service = AntigravityAgentService::with_logins_for_test(dir.path(), &[]);
    let work = service.insert_profile("Work").unwrap().id;
    let spare = service.insert_profile("Spare").unwrap().id;
    service.set_auto_switch(true).unwrap();
    let acp = AcpManager::new(Vec::new()).with_antigravity_agent(Arc::new(service));
    let (limit, _inbox) = AntigravityLimitHandle::channel();
    acp.set_antigravity_limit(limit.clone());
    let placing = Placing::default();

    let caller = open(&acp, "caller", &work, 1);
    open(&acp, "busy", "default", 2);
    open(&acp, "idle", &spare, 1);
    assert_eq!(
        live_chats(&acp).await,
        HashMap::from([
            (work.clone(), 1),
            ("default".to_string(), 2),
            (spare.clone(), 1),
        ])
    );

    assert_eq!(picked(&acp, &caller, &placing).await.0, work);

    limit.mark_limited_for_test(&work, SystemTime::now() + Duration::from_secs(600));
    let (first, held) = picked(&acp, &caller, &placing).await;
    assert_eq!(first, spare);
    // The worker still starting counts, so the tie goes by list order.
    assert_eq!(picked(&acp, &caller, &placing).await.0, "default");
    drop(held);
    assert_eq!(picked(&acp, &caller, &placing).await.0, spare);
    assert!(placing.0.lock().is_empty());
}
