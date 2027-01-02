use super::*;

#[test]
fn a_fork_runs_on_the_account_of_its_source() {
    let dir = tempfile::tempdir().unwrap();
    let claude = ClaudeAgentService::with_logins_for_test(dir.path(), &[]);
    let work = claude.insert_profile("Work").unwrap().id;
    let store = claude.account_store().unwrap();
    let own = |chat: &str| store.snapshot().unwrap().chat_profiles.get(chat).cloned();

    claude
        .fork_chat_profile("p", "plain", "f1", Some("default"))
        .unwrap();
    claude.fork_chat_profile("p", "plain", "f2", None).unwrap();
    assert_eq!(
        (own("f1"), own("f2")),
        (None, None),
        "they follow the project"
    );

    store
        .set_chat_account("p", "pinned", Some(&work), None)
        .unwrap();
    claude.fork_chat_profile("p", "pinned", "f3", None).unwrap();
    assert_eq!(own("f3"), Some(work.clone()));

    // The live agent still runs on another account than the project chose since.
    claude
        .fork_chat_profile("p", "plain", "f4", Some(&work))
        .unwrap();
    assert_eq!(own("f4"), Some(work));

    ClaudeAgentService::without_host_state()
        .fork_chat_profile("p", "a", "b", None)
        .unwrap();
}
