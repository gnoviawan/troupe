use std::collections::HashMap;

use super::*;
use crate::acp::manager::AgentLaunch;
use crate::acp::orchestrator::engine::engine_tests::{refusal_engine, request, EngineTest};
use crate::automation::agents::{AgentRegistry, EnvSplit, FILE_NAME};

fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

fn config(id: &str, pairs: &[(&str, &str)]) -> AgentConfig {
    AgentConfig {
        config_id: Some(id.to_string()),
        name: id.to_string(),
        command: format!("/opt/{id}"),
        args: Vec::new(),
        env: env(pairs),
        allow_terminal: false,
    }
}

fn split(project: &[(&str, &str)]) -> EnvSplit {
    EnvSplit {
        agent: Some(Default::default()),
        project: Some(env(project).into_iter().collect()),
    }
}

fn launched(test: &EngineTest, config: AgentConfig, project: &str) {
    test.engine.manager.record_launch_for_test(
        &test.caller.agent,
        &test.caller.session.0,
        AgentLaunch {
            config,
            project_id: Some(project.to_string()),
            claude: crate::acp::claude_agent::ClaudeLaunchAuth::Unmanaged,
            codex: crate::acp::codex_agent::CodexLaunchAuth::Unmanaged,
            antigravity: crate::acp::antigravity_agent::AntigravityLaunchAuth::Unmanaged,
        },
    );
}

fn started_with(test: &EngineTest) -> AgentConfig {
    test.engine
        .checks(&test.caller, &request("work"))
        .expect("the start is allowed")
        .config
}

#[tokio::test]
async fn a_run_on_the_callers_agent_takes_the_callers_launch_config() {
    let test = refusal_engine();
    let mut own = config("mock-sub", &[("TOKEN", "of-the-caller")]);
    own.command = "/opt/callers-own".to_string();
    launched(&test, own, "proj-a");
    test.engine
        .registry
        .record(&config("mock-sub", &[("TOKEN", "recorded-later")]));

    let used = started_with(&test);
    assert_eq!(used.command, "/opt/callers-own");
    assert_eq!(used.env, env(&[("TOKEN", "of-the-caller")]));
}

#[tokio::test]
async fn a_run_on_another_agent_gets_the_env_of_the_callers_project() {
    let test = refusal_engine();
    launched(&test, config("other", &[("TOKEN", "a")]), "proj-a");
    let registry = &test.engine.registry;
    registry.record_spawn(
        &config("mock-sub", &[("TOKEN", "a")]),
        Some("proj-a"),
        split(&[("TOKEN", "a")]),
    );
    registry.record_spawn(
        &config("mock-sub", &[("TOKEN", "b")]),
        Some("proj-b"),
        split(&[("TOKEN", "b")]),
    );

    assert_eq!(started_with(&test).env, env(&[("TOKEN", "a")]));
    assert_eq!(
        test.engine
            .launch_config_in("mock-sub", "proj-b")
            .unwrap()
            .env,
        env(&[("TOKEN", "b")])
    );
    assert!(test
        .engine
        .launch_config_in("mock-sub", "proj-c")
        .unwrap()
        .env
        .is_empty());
    assert!(test
        .engine
        .launch_config("mock-sub")
        .unwrap()
        .env
        .is_empty());
}

#[tokio::test]
async fn an_agent_no_client_started_gets_the_projects_env_too() {
    let (engine, dir) = crate::acp::orchestrator::engine_with_installed(&[], &["opencode"]).await;
    AgentRegistry::open(dir.path().join(FILE_NAME)).record_spawn(
        &config("other", &[("TOKEN", "a")]),
        Some("proj-a"),
        split(&[("TOKEN", "a")]),
    );
    let used = engine
        .launch_config_in("acp-registry:opencode", "proj-a")
        .unwrap();
    assert_eq!(used.env, env(&[("TOKEN", "a")]));
}
