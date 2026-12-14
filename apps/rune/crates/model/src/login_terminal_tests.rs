use super::*;

fn begun() -> LoginTerminals {
    let mut signs = LoginTerminals::default();
    assert!(signs.begin("agent-live", "terminal-login", "Devin"));
    signs
}

#[test]
fn a_sign_in_is_recorded_by_agent_then_by_pty_and_a_second_press_opens_nothing() {
    let mut signs = begun();
    assert_eq!(
        signs.get("agent-live"),
        Some(&SignIn {
            agent_id: "agent-live".into(),
            method_id: "terminal-login".into(),
            agent_name: "Devin".into(),
            stage: Stage::Opening,
        })
    );
    assert_eq!(signs.method_of("agent-live"), Some("terminal-login"));
    assert!(!signs.begin("agent-live", "terminal-login", "Devin"), "a second press is a no-op");
    assert!(!signs.begin("agent-live", "other", "Devin"), "from any method");
    assert!(signs.begin("agent-2", "terminal-login", "Codex"), "another agent signs in on its own");

    assert_eq!(signs.attach("agent-live", "pty-1", None), Step::Wait);
    assert_eq!(signs.get("agent-live").map(|s| s.stage.clone()), Some(Stage::Running { pty: "pty-1".into() }));
    assert_eq!(signs.running(), [("agent-live".to_owned(), "pty-1".to_owned())]);
    assert_eq!(signs.opening(), ["agent-2"]);
}

#[test]
fn exit_zero_authenticates_with_the_method_and_stays_busy_until_it_settles() {
    let mut signs = begun();
    signs.attach("agent-live", "pty-1", None);
    assert_eq!(signs.exited("agent-live", "pty-1", Some(0)), Step::Authenticate { method_id: "terminal-login".into() });
    assert!(!signs.begin("agent-live", "terminal-login", "Devin"), "a press while authenticate runs opens nothing");
    assert!(!signs.abandon("agent-live"), "an authenticate in flight is not abandoned");
    assert_eq!(signs.exited("agent-live", "pty-1", Some(0)), Step::Wait, "the exit is handled once");

    let done = signs.settled("agent-live").expect("the record comes back to re-prepare the agent");
    assert_eq!((done.agent_id.as_str(), done.method_id.as_str()), ("agent-live", "terminal-login"));
    assert_eq!(signs.get("agent-live"), None);
    assert_eq!(signs.settled("agent-live"), None, "settled once");
    assert!(signs.begin("agent-live", "terminal-login", "Devin"), "a new sign-in can start");
}

#[test]
fn a_non_zero_exit_toasts_and_frees_the_agent() {
    let mut signs = begun();
    signs.attach("agent-live", "pty-1", None);
    assert_eq!(signs.exited("agent-live", "pty-1", Some(1)), Step::Failed { toast: "Devin sign-in exited with code 1.".into() });
    assert_eq!(signs.get("agent-live"), None);
    assert!(signs.begin("agent-live", "terminal-login", "Devin"));
}

#[test]
fn an_exit_without_a_code_is_a_failure_too() {
    let mut signs = begun();
    signs.attach("agent-live", "pty-1", None);
    assert_eq!(signs.exited("agent-live", "pty-1", None), Step::Failed { toast: "Devin sign-in exited unexpectedly.".into() });
}

#[test]
fn an_exit_that_landed_before_attach_is_handled_by_attach() {
    let mut signs = begun();
    assert_eq!(signs.exited("agent-live", "pty-1", Some(0)), Step::Wait, "no PTY is named yet");
    assert_eq!(signs.attach("agent-live", "pty-1", Some(Some(0))), Step::Authenticate { method_id: "terminal-login".into() });
    assert_eq!(signs.get("agent-live").map(|s| s.stage.clone()), Some(Stage::Authenticating));

    let mut failed = begun();
    assert_eq!(failed.attach("agent-live", "pty-1", Some(Some(2))), Step::Failed { toast: "Devin sign-in exited with code 2.".into() });
    assert_eq!(failed.get("agent-live"), None);
    assert_eq!(failed.attach("agent-live", "pty-1", Some(Some(2))), Step::Wait, "nothing left to attach");
}

#[test]
fn other_ptys_and_other_agents_exits_are_ignored() {
    let mut signs = begun();
    signs.begin("agent-2", "terminal-login", "Codex");
    signs.attach("agent-live", "pty-1", None);
    signs.attach("agent-2", "pty-2", None);
    assert_eq!(signs.exited("agent-live", "pty-2", Some(0)), Step::Wait);
    assert_eq!(signs.exited("agent-live", "pty-other", Some(1)), Step::Wait);
    assert_eq!(signs.exited("nobody", "pty-1", Some(0)), Step::Wait);
    assert_eq!(signs.running().len(), 2, "both still run");
    assert_eq!(signs.exited("agent-2", "pty-2", Some(0)), Step::Authenticate { method_id: "terminal-login".into() });
    assert_eq!(signs.method_of("agent-live"), Some("terminal-login"));
}

#[test]
fn a_terminal_that_never_opened_is_forgotten_without_running() {
    let mut signs = begun();
    assert!(signs.abandon("agent-live"));
    assert!(!signs.abandon("agent-live"));
    assert_eq!(signs.attach("agent-live", "pty-1", Some(Some(0))), Step::Wait, "a late spawn finds nothing to sign in");
    assert!(signs.begin("agent-live", "terminal-login", "Devin"));
}
