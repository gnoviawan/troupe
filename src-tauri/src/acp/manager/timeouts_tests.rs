use super::*;
use crate::acp::antigravity_agent::ANTIGRAVITY_ACP_CONFIG_ID;

fn config(id: &str, command: &str, args: &[&str]) -> AgentConfig {
    AgentConfig {
        config_id: Some(id.to_string()),
        name: "agent".to_string(),
        command: command.to_string(),
        args: args.iter().map(|arg| (*arg).to_string()).collect(),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

fn old_server() -> AgentConfig {
    config(ANTIGRAVITY_ACP_CONFIG_ID, "agy_acp_server", &[])
}

fn cli() -> AgentConfig {
    config(
        ANTIGRAVITY_ACP_CONFIG_ID,
        "agy",
        &["acp", "--process-per-session"],
    )
}

#[test]
fn only_the_old_antigravity_server_gets_the_long_start_budget() {
    let _serial = real_loop_tests::TIMEOUT_TEST_LOCK.blocking_lock();
    if crate::brand_env::value("ACP_INIT_TIMEOUT_SECS").is_some() {
        return;
    }
    assert_eq!(initialize_timeout(&old_server()), Duration::from_secs(120));
    assert_eq!(initialize_timeout(&cli()), INIT_TIMEOUT);
}

#[test]
fn the_antigravity_cli_gets_a_short_exit_grace() {
    assert_eq!(agent_exit_grace(&old_server()), Duration::from_secs(8));
    assert_eq!(agent_exit_grace(&cli()), Duration::from_secs(3));
    // `acp` alone does not make another agent the Antigravity CLI.
    assert_eq!(
        agent_exit_grace(&config("acp-registry:opencode", "opencode", &["acp"])),
        crate::acp::agent_process::SHUTDOWN_GRACE_PERIOD
    );
}

#[test]
fn the_antigravity_cli_has_its_full_start_budget_for_a_v2_offer() {
    let profile = AgentRuntimeProfile::resolve(&cli());
    assert_eq!(profile.exit_grace, ANTIGRAVITY_CLI_EXIT_GRACE);
    assert_eq!(
        v2_offer_limit(INIT_TIMEOUT, profile.exit_grace),
        Some(INIT_TIMEOUT)
    );
}
