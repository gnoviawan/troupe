use super::*;
use crate::acp::claude_limit::real_loop_tests::{eventually, Host, OpenChat, PROJECT};
use crate::acp::SignInCheck;

const FAST: Timing = Timing {
    grace: Duration::from_millis(300),
    poll: Duration::from_millis(30),
};

async fn gone(host: &Host, agent: &AgentId) {
    eventually("the agent stopped", || async {
        (!host.acp.list_agents().contains(agent)).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_agents_of_the_removed_account_stop_after_the_grace() {
    let Some(host) = Host::start(&[("default", 10.0), ("Work", 10.0)], "Work").await else {
        return;
    };
    let old = host.open_chat().await.agent_id;
    host.acp
        .claude_agent()
        .set_project_account(PROJECT, Some("default"), None, SignInCheck::Skip)
        .await
        .unwrap();
    let kept = host.spawn_agent(&[]).await;

    let work = &host.accounts["Work"];
    assert_eq!(retire_with(&host.acp, Provider::Codex, work, FAST), 0);
    assert_eq!(retire_with(&host.acp, Provider::Claude, work, FAST), 1);
    // A client has time to restart the chat itself.
    assert!(host.acp.list_agents().contains(&old));
    gone(&host, &old).await;
    assert_eq!(host.acp.list_agents(), vec![kept]);
    host.acp.kill_all().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_running_turn_holds_the_stop_until_it_ends() {
    let Some(host) = Host::start(&[("default", 10.0), ("Work", 10.0)], "Work").await else {
        return;
    };
    let OpenChat {
        agent_id,
        session_id,
    } = host.open_chat().await;
    host.prompt_and_leave(&agent_id, &session_id, "hang");
    eventually("the turn runs", || async {
        (host.acp.agent_activity(&agent_id).await.ok()?.active_turns > 0).then_some(())
    })
    .await;

    retire_with(&host.acp, Provider::Claude, &host.accounts["Work"], FAST);
    tokio::time::sleep(FAST.grace * 3).await;
    assert!(host.acp.list_agents().contains(&agent_id));

    host.acp
        .cancel_prompt(&agent_id, session_id.clone())
        .await
        .unwrap();
    gone(&host, &agent_id).await;
}
