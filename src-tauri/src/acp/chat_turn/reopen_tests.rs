use super::{caller_safe_reason, ReopenStep};
use crate::acp::manager::{agent_unavailable, ACP_AUTH_REQUIRED_PREFIX};

#[test]
fn a_reopen_failure_never_hands_agent_stderr_to_the_caller() {
    let stderr = "agent initialize failed: exited\n--- stderr ---\nOpen \
        https://login.example/device?code=SECRET-123 token=sk-abcdefghijklmnopqrstu";
    let reason = caller_safe_reason(stderr, ReopenStep::Spawn);
    assert_eq!(reason, "agent failed to start");
    assert!(!reason.contains("SECRET"));
}

#[test]
fn authentication_failures_say_so_whatever_the_step() {
    for step in [ReopenStep::Spawn, ReopenStep::Restore, ReopenStep::Settings] {
        assert_eq!(
            caller_safe_reason(
                &format!("{ACP_AUTH_REQUIRED_PREFIX}: please sign in at https://x"),
                step
            ),
            "authentication required"
        );
        let both =
            format!("resume: {ACP_AUTH_REQUIRED_PREFIX}: no; load: {ACP_AUTH_REQUIRED_PREFIX}: no");
        assert_eq!(caller_safe_reason(&both, step), "authentication required");
        assert_eq!(
            caller_safe_reason("Authentication required: run /login", step),
            "authentication required"
        );
    }
}

#[test]
fn a_missing_agent_binary_says_not_installed() {
    assert_eq!(
        caller_safe_reason(&agent_unavailable("claude-code-acp"), ReopenStep::Spawn),
        "agent not installed"
    );
    assert_eq!(
        caller_safe_reason(
            "spawn: No such file or directory (os error 2)",
            ReopenStep::Spawn
        ),
        "agent not installed"
    );
}

#[test]
fn other_failures_name_the_step() {
    assert_eq!(
        caller_safe_reason(
            "resume: reopen reached the agent; load: boom",
            ReopenStep::Restore
        ),
        "the agent could not restore the saved session"
    );
    assert_eq!(
        caller_safe_reason("unknown model", ReopenStep::Settings),
        "the saved model or mode could not be restored"
    );
}

#[test]
fn a_missing_file_in_the_stderr_tail_alone_is_not_a_missing_agent() {
    let detail = "agent initialize failed: exited\nagent stderr:\nopen config.json: \
        No such file or directory (os error 2)";
    assert_eq!(
        caller_safe_reason(detail, ReopenStep::Spawn),
        "agent failed to start"
    );
}
