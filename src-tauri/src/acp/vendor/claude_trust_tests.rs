use serde_json::json;

use super::*;
use crate::acp::session_persistence::SessionRegistration;

struct Rig {
    dir: tempfile::TempDir,
    root: PathBuf,
    work: PathBuf,
}

fn settings(dir: &Path, file: &str, body: &str) {
    std::fs::create_dir_all(dir.join(".claude")).unwrap();
    std::fs::write(dir.join(".claude").join(file), body).unwrap();
}

const HOOKS: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"x"}]}]}}"#;

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let work = root.join("work");
        std::fs::create_dir_all(root.join("home")).unwrap();
        settings(&work, "settings.json", HOOKS);
        Self { dir, root, work }
    }

    fn gate(&self, store: Option<Arc<SessionPersistence>>) -> Gate {
        let home = self.root.join("home").to_string_lossy().into_owned();
        let env = Env(HashMap::from([
            ("HOME".to_string(), home.clone()),
            ("USERPROFILE".to_string(), home),
        ]));
        let mut gate = Gate::new(&env, store, None);
        gate.configs = vec![self.root.join("home/.claude.json")];
        gate.own_settings = Some(self.root.join("home/.claude/settings.json"));
        gate
    }

    async fn store(&self) -> Arc<SessionPersistence> {
        SessionPersistence::open(self.dir.path().join("store"))
            .await
            .unwrap()
    }

    fn cwd(&self) -> String {
        self.work.to_string_lossy().into_owned()
    }
}

async fn chat(store: &SessionPersistence, id: &str, cwd: &Path, namespace: &str) {
    store
        .register_session(SessionRegistration {
            session_id: id.into(),
            stable_agent_namespace: Some(namespace.into()),
            cwd: cwd.to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
}

#[test]
fn only_settings_that_act_need_trust() {
    let needs = |value: Value| claude_settings::risky(value.as_object().unwrap()).is_some();
    for risky in [
        json!({ "hooks": { "Stop": [{}] } }),
        json!({ "apiKeyHelper": "x" }),
        json!({ "otelHeadersHelper": "x" }),
        json!({ "awsCredentialExport": "x" }),
        json!({ "awsAuthRefresh": "x" }),
        json!({ "gcpAuthRefresh": "x" }),
        json!({ "enableAllProjectMcpServers": true }),
        json!({ "env": { "ANTHROPIC_BASE_URL": "https://x" } }),
        json!({ "env": { "NODE_OPTIONS": "--require x" } }),
    ] {
        assert!(needs(risky.clone()), "{risky}");
    }
    for calm in [
        json!({}),
        json!({ "permissions": { "allow": ["Read"] }, "model": "opus" }),
        json!({ "hooks": {}, "apiKeyHelper": "", "enableAllProjectMcpServers": false }),
        json!({ "env": { "MAX_THINKING_TOKENS": "1000" } }),
    ] {
        assert!(!needs(calm.clone()), "{calm}");
    }
}

#[test]
fn odd_files_are_read_with_care() {
    let rig = Rig::new();
    let gate = rig.gate(None);
    settings(&rig.work, "settings.json", &format!("\u{feff}{HOOKS}"));
    assert!(gate.untrusted(&rig.work));
    settings(
        &rig.work,
        "settings.json",
        r#"{ // note
        "hooks": {} }"#,
    );
    assert!(gate.untrusted(&rig.work));
    settings(&rig.work, "settings.json", "not json");
    assert!(!gate.untrusted(&rig.work));
    settings(&rig.work, "settings.local.json", HOOKS);
    assert!(gate.untrusted(&rig.work));
    // The user's own settings in the home folder.
    settings(&rig.root.join("home"), "settings.json", HOOKS);
    assert!(!gate.untrusted(&rig.root.join("home")));
}

#[tokio::test]
async fn a_grant_answers_one_refusal_and_is_kept() {
    let rig = Rig::new();
    let store = rig.store().await;
    let _live = Registered::new("trust-a", Arc::new(rig.gate(Some(store.clone()))));
    let cwd = rig.cwd();
    assert_eq!(
        admit("someone-else", &cwd, false, false, false),
        Ok(Admission::Open)
    );
    assert_eq!(
        admit("trust-a", &cwd, true, true, false),
        Ok(Admission::HeldBack)
    );
    assert_eq!(
        admit("trust-a", &cwd, true, false, false),
        Ok(Admission::Open)
    );
    // Trust nobody asked for counts for nothing.
    let refused = admit("trust-a", &cwd, false, false, true).unwrap_err();
    assert!(
        refused.starts_with("Workspace Trust Required: Claude needs your permission"),
        "{refused}"
    );
    assert_eq!(
        admit("trust-a", &cwd, false, false, true),
        Ok(Admission::Open)
    );
    assert!(
        !rig.gate(Some(store.clone())).untrusted(&rig.work),
        "kept on disk"
    );
    assert!(store.root().join(STORE_FILE).exists());
}

#[test]
fn claude_codes_own_trust_counts() {
    let rig = Rig::new();
    let gate = rig.gate(None);
    let accept = |dir: &Path| {
        let body = json!({ "projects": { plain(dir): { "hasTrustDialogAccepted": true } } });
        std::fs::write(rig.root.join("home/.claude.json"), body.to_string()).unwrap();
    };
    accept(&rig.root);
    assert!(
        gate.untrusted(&rig.work),
        "a folder above the home folder does not count"
    );
    accept(&rig.work);
    assert!(!gate.untrusted(&rig.work));
}

#[tokio::test]
async fn earlier_claude_chats_count_unless_they_ran_without_settings() {
    let rig = Rig::new();
    let store = rig.store().await;
    let gate = Arc::new(rig.gate(Some(store.clone())));
    chat(&store, "other", &rig.work, "config:acp-registry:codex-acp").await;
    assert!(gate.untrusted(&rig.work));
    chat(&store, "mine", &rig.work, CLAUDE_NAMESPACE).await;
    assert!(!gate.untrusted(&rig.work));

    let second = rig.root.join("second");
    settings(&second, "settings.json", HOOKS);
    let _live = Registered::new("trust-b", gate.clone());
    gate.enforce();
    before_import("trust-b", &second.to_string_lossy());
    chat(&store, "imported", &second, CLAUDE_NAMESPACE).await;
    assert!(gate.untrusted(&second));
}

#[test]
fn a_worktree_follows_its_repository() {
    let rig = Rig::new();
    let (main, tree) = (rig.work.clone(), rig.root.join("tree"));
    let gitdir = main.join(".git/worktrees/tree");
    std::fs::create_dir_all(&gitdir).unwrap();
    std::fs::create_dir_all(&tree).unwrap();
    std::fs::write(tree.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
    std::fs::write(
        gitdir.join("gitdir"),
        format!("{}\n", tree.join(".git").display()),
    )
    .unwrap();
    std::fs::write(gitdir.join("commondir"), "../..\n").unwrap();
    let gate = rig.gate(None);
    assert!(!gate.untrusted(&tree));
    // Claude Code reads the main checkout's local settings in a worktree.
    settings(&main, "settings.local.json", HOOKS);
    assert!(gate.untrusted(&tree));
    gate.grant(&main);
    assert!(!gate.untrusted(&tree));
}

#[test]
fn a_quick_chat_needs_no_question() {
    use crate::acp::quick_chat;
    let rig = Rig::new();
    let _root = quick_chat::set_quick_chat_root_for_test(rig.dir.path().join("quick"));
    let (_, dir) = quick_chat::prepare_new_chat_dir().unwrap();
    settings(&dir, "settings.json", HOOKS);
    assert!(!rig.gate(None).untrusted(&dir));
}

/// The host opens a member's chats, and nobody is there to ask.
#[test]
fn the_home_of_a_crew_member_needs_no_question_and_what_lies_in_it_does() {
    let crew = crate::crew::installed_for_test();
    let id = crate::crew::MemberId::parse("trust-home").unwrap();
    let home = crew.homes().home_dir(&id);
    let inside = home.join("a-repository");
    settings(&home, "settings.json", HOOKS);
    settings(&inside, "settings.json", HOOKS);
    let gate = Rig::new().gate(None);
    assert!(!gate.untrusted(&home));
    assert!(gate.untrusted(&inside));
}

/// No client that can ask has to have used the host, and no chat the host opened
/// there before makes it trusted. What the person trusts in Claude Code is.
#[tokio::test]
async fn the_settings_of_a_members_home_are_left_out_on_any_host() {
    let crew = crate::crew::installed_for_test();
    let id = crate::crew::MemberId::parse("trust-held").unwrap();
    let home = crew.homes().home_dir(&id);
    let inside = home.join("a-repository");
    std::fs::create_dir_all(&inside).unwrap();
    let rig = Rig::new();
    let store = rig.store().await;
    let gate = rig.gate(Some(store.clone()));
    assert!(!gate.holds_back(&home, true), "there are no settings");

    settings(&home, "settings.local.json", HOOKS);
    settings(&inside, "settings.json", HOOKS);
    chat(&store, "earlier", &home, CLAUDE_NAMESPACE).await;
    assert!(!gate.enforced());
    for new in [true, false] {
        assert!(gate.holds_back(&home, new));
        assert!(gate.holds_back(&inside, new));
        assert!(!gate.holds_back(&rig.work, new), "as before");
    }

    let projects = json!({ "projects": { plain(&home): { "hasTrustDialogAccepted": true } } });
    std::fs::write(rig.root.join("home/.claude.json"), projects.to_string()).unwrap();
    assert!(!gate.holds_back(&home, true));
}

#[tokio::test]
async fn only_a_client_that_can_ask_turns_the_gate_on() {
    let rig = Rig::new();
    let store = rig.store().await;
    let gate = Arc::new(rig.gate(Some(store.clone())));
    let _live = Registered::new("trust-c", gate.clone());
    let cwd = rig.cwd();
    assert!(!gate.holds_back(&rig.work, false), "no client asked yet");
    let (admission, unasked) = admit_client("trust-c", &cwd, false, false, false, false).unwrap();
    assert_eq!(admission, Admission::Open);
    drop(unasked);
    assert!(!gate.enforced());

    assert!(admit_client("trust-c", &cwd, false, false, false, true).is_err());
    assert!(rig.gate(Some(store)).holds_back(&rig.work, false), "kept on disk");
    let (_, unasked) = admit_client("trust-c", &cwd, false, false, false, false).unwrap();
    assert!(!gate.holds_back(&rig.work, true));
    assert!(gate.holds_back(&rig.work, false));
    drop(unasked);
    assert!(gate.holds_back(&rig.work, true));
}
