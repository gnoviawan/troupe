use agent_client_protocol::v1::schema::PermissionOption;
use serde_json::json;

use super::super::ToolPolicies;
use crate::acp::vendor::opencode::safety::Shared;
use super::*;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    session: String,
    _shared: Shared,
    policies: ToolPolicies,
}

const ALL: [ToolKind; 7] = [
    ToolKind::Read,
    ToolKind::Edit,
    ToolKind::Search,
    ToolKind::Execute,
    ToolKind::Fetch,
    ToolKind::Other,
    ToolKind::Think,
];

impl Fixture {
    fn new(kinds: &[ToolKind]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let (root, home) = (base.join("repo"), base.join("home"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let mut policies = ToolPolicies::default();
        let session = uuid::Uuid::new_v4().to_string();
        policies.set(session.clone(), ToolAllowlist::new(kinds.iter().copied()).with_subagents());
        let shared = Shared::new(&session);
        shared.hold(&session, Reach { home: Some(home.clone()), servers: vec!["gh_".into()] });
        Self { _dir: dir, root, home, session, _shared: shared, policies }
    }

    fn allows(&self, name: &str, kind: &str, input: Value) -> bool {
        // As OpenCode reports it: joined to the folder.
        let locations: Vec<Value> = input["path"]
            .as_str()
            .map(|p| json!({ "path": self.root.join(p) }))
            .into_iter()
            .collect();
        let call: ToolCallUpdate = serde_json::from_value(json!({
            "toolCallId": "t", "kind": kind, "rawInput": input, "locations": locations,
            "_meta": { TOOL_META: { "name": name } }
        }))
        .unwrap();
        let options: Vec<PermissionOption> = serde_json::from_value(json!([
            { "optionId": "once", "kind": "allow_once", "name": "Allow once" },
            { "optionId": "reject", "kind": "reject_once", "name": "Reject" }
        ]))
        .unwrap();
        self.policies.answer(&self.session, Some(&self.root), &call, &options).unwrap().allowed
    }
}

#[test]
fn home_paths_are_resolved() {
    let f = Fixture::new(&ALL);
    assert!(f.allows("read", "read", json!({ "path": "a.txt" })));
    assert!(!f.allows("read", "read", json!({ "path": "~/outside.txt" })));
    assert!(!f.allows("write", "edit", json!({ "path": "~" })));
    assert!(f.allows("read", "read", json!({ "path": "~/../repo/a.txt" })));
}

#[test]
fn opencode_config_and_env_files_are_protected() {
    let f = Fixture::new(&ALL);
    for path in [".opencode/plugins/a.js", "opencode.json", "sub/OpenCode.jsonc", "prod.env", "prod.env.local"] {
        assert!(!f.allows("write", "edit", json!({ "path": path })), "{path}");
    }
    assert!(is_protected(Path::new(".opencode/x")));
    assert!(is_protected(Path::new("opencode.jsonc")));
}

#[test]
fn searches_without_a_path_look_in_the_folder() {
    let f = Fixture::new(&[ToolKind::Search]);
    assert!(f.allows("grep", "search", json!({ "pattern": "x" })));
    assert!(f.allows("glob", "search", json!({ "pattern": "**/*.rs" })));
    assert!(!f.allows("glob", "search", json!({ "pattern": "../*" })));
    assert!(!f.allows("grep", "search", json!({ "pattern": "x", "path": ".env" })));
    assert!(!f.allows("grep", "search", json!({ "pattern": "x", "path": "../" })));
}

#[test]
fn the_name_decides() {
    let fetch = Fixture::new(&[ToolKind::Fetch]);
    assert!(fetch.allows("websearch", "other", json!({ "query": "x" })));
    assert!(fetch.allows("execute", "other", json!({ "code": "fetch(u)" })));
    let other = Fixture::new(&[ToolKind::Other, ToolKind::Think]);
    assert!(!other.allows("websearch", "other", json!({ "query": "x" })));
    assert!(!other.allows("execute", "other", json!({ "code": "fetch(u)" })));
    assert!(!other.allows("subagent", "think", json!({ "agent": "general" })));
    assert!(!other.allows("opencode_worktree_remove", "other", json!({ "directory": "/" })));
    assert!(other.allows("gh_list", "other", json!({})));
    assert!(!other.allows("unknown_tool", "other", json!({})));
}

#[test]
fn every_file_of_a_patch_counts() {
    let f = Fixture::new(&[ToolKind::Edit]);
    let patch = |body: &str| json!({ "patchText": format!("*** Begin Patch\n{body}\n*** End Patch") });
    assert!(f.allows("patch", "edit", patch("*** Add File: a\n+x\n*** Update File: b\n*** Move to: c")));
    assert!(!f.allows("patch", "edit", patch("*** Update File: b\n*** Move to: ~/c")));
    assert!(!f.allows("patch", "edit", patch("*** Environment ID: gpu\n*** Add File: a")));
    assert!(!f.allows("patch", "edit", json!({})));
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_folder_is_refused() {
    let f = Fixture::new(&ALL);
    std::os::unix::fs::symlink(&f.home, f.root.join("link")).unwrap();
    assert!(!f.allows("read", "read", json!({ "path": "link/x" })));
    // OpenCode folds `..` before it follows a link.
    std::fs::create_dir_all(f.root.join("a/b")).unwrap();
    std::os::unix::fs::symlink(f.root.join("a/b"), f.root.join("deep")).unwrap();
    assert!(!f.allows("read", "read", json!({ "path": "deep/../../x" })));
}
