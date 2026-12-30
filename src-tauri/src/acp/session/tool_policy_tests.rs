use std::path::{Path, PathBuf};

use agent_client_protocol::schema::v1::{
    PermissionOption, RequestPermissionOutcome, ToolCallUpdate, ToolKind,
};
use serde_json::json;

use super::{
    claude_tool_name, CrewArguments, ToolAllowlist, ToolPolicies, CUT_TO, MOST_ARGUMENTS,
    MOST_ARGUMENT_TEXT,
};

fn tool_call(id: &str, kind: Option<&str>, paths: &[&Path]) -> ToolCallUpdate {
    let mut value = json!({ "toolCallId": id });
    if let Some(kind) = kind {
        value["kind"] = json!(kind);
    }
    if !paths.is_empty() {
        value["locations"] = json!(paths
            .iter()
            .map(|p| json!({ "path": p }))
            .collect::<Vec<_>>());
    }
    serde_json::from_value(value).unwrap()
}

fn options(kinds: &[(&str, &str)]) -> Vec<PermissionOption> {
    kinds
        .iter()
        .map(|(id, kind)| {
            serde_json::from_value(json!({ "optionId": id, "name": id, "kind": kind })).unwrap()
        })
        .collect()
}

fn all_options() -> Vec<PermissionOption> {
    options(&[
        ("always", "allow_always"),
        ("once", "allow_once"),
        ("never", "reject_always"),
        ("no", "reject_once"),
    ])
}

struct Fixture {
    dir: tempfile::TempDir,
    policies: ToolPolicies,
}

impl Fixture {
    fn new(kinds: &[ToolKind]) -> Self {
        Self::with(ToolAllowlist::new(kinds.iter().copied()))
    }

    fn with(allowlist: ToolAllowlist) -> Self {
        let mut policies = ToolPolicies::default();
        policies.set("s1".into(), allowlist);
        Self {
            dir: tempfile::tempdir().unwrap(),
            policies,
        }
    }

    fn root(&self) -> PathBuf {
        self.dir.path().canonicalize().unwrap()
    }

    /// The chosen option id, or "cancelled"; `None` without an allowlist.
    fn answer(&self, call: &ToolCallUpdate, opts: &[PermissionOption]) -> Option<String> {
        let root = self.root();
        self.policies
            .answer("s1", Some(&root), call, opts)
            .map(|d| match d.outcome {
                RequestPermissionOutcome::Selected(selected) => selected.option_id.0.to_string(),
                _ => "cancelled".to_string(),
            })
    }
}

#[test]
fn a_listed_kind_gets_the_allow_once_option_and_anything_else_reject_once() {
    let f = Fixture::new(&[ToolKind::Fetch, ToolKind::Read]);
    let inside = f.root().join("notes.txt");
    assert_eq!(
        f.answer(&tool_call("t1", Some("fetch"), &[]), &all_options()),
        Some("once".into())
    );
    assert_eq!(
        f.answer(&tool_call("t2", Some("read"), &[&inside]), &all_options()),
        Some("once".into())
    );
    assert_eq!(
        f.answer(&tool_call("t3", Some("execute"), &[]), &all_options()),
        Some("no".into())
    );
}

#[test]
fn a_request_without_a_kind_uses_its_earlier_tool_call_and_an_unknown_one_is_refused() {
    let mut f = Fixture::new(&[ToolKind::Edit, ToolKind::Other]);
    let inside = f.root().join("out.md");
    f.policies
        .note_call("s1", "t1", Some(ToolKind::Edit), Some(vec![inside]), None);
    assert_eq!(
        f.answer(&tool_call("t1", None, &[]), &all_options()),
        Some("once".into())
    );
    assert_eq!(
        f.answer(&tool_call("t9", None, &[]), &all_options()),
        Some("no".into())
    );
}

#[test]
fn a_file_tool_is_allowed_only_inside_the_working_directory_and_off_protected_paths() {
    let f = Fixture::new(&[ToolKind::Read, ToolKind::Edit]);
    let root = f.root();
    std::fs::create_dir(root.join("docs")).unwrap();
    let answer = |kind: &str, path: PathBuf| {
        f.answer(&tool_call("t", Some(kind), &[&path]), &all_options())
            .unwrap()
    };
    assert_eq!(answer("edit", root.join("docs/new/report.md")), "once");
    assert_eq!(answer("read", root.join("docs/../README.md")), "once");
    assert_eq!(answer("read", PathBuf::from("/etc/passwd")), "no");
    assert_eq!(answer("read", root.join("../outside.txt")), "no");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc", root.join("docs/escape")).unwrap();
        assert_eq!(answer("read", root.join("docs/escape/passwd")), "no");
        // The OS follows `link` before `..`, so this names `outside/secret.txt`.
        let outside = tempfile::tempdir().unwrap();
        std::fs::create_dir(outside.path().join("sub")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("sub"), root.join("docs/link")).unwrap();
        assert_eq!(answer("read", root.join("docs/link/../secret.txt")), "no");
        assert_eq!(answer("edit", root.join("docs/link/../new.md")), "no");
        assert_eq!(answer("read", root.join("docs/link/../../x")), "no");
        // A write through a link to nothing makes the file outside.
        let nothing = outside.path().join("new.md");
        std::os::unix::fs::symlink(nothing, root.join("docs/later.md")).unwrap();
        assert_eq!(answer("edit", root.join("docs/later.md")), "no");
    }
    assert_eq!(answer("read", root.join(".env.local")), "no");
    assert_eq!(answer("edit", root.join(".git/hooks/pre-commit")), "no");
    assert_eq!(
        answer("edit", root.join(".claude/settings.local.json")),
        "no"
    );
    assert_eq!(answer("edit", root.join("sub/.mcp.json")), "no");
    assert_eq!(answer("edit", root.join(".Claude/settings.json")), "no");
    assert_eq!(answer("read", root.join(".ENV")), "no");
    assert_eq!(answer("edit", root.join(".git./config")), "no");
    assert_eq!(answer("edit", root.join(".github/workflows/ci.yml")), "no");
    assert_eq!(answer("read", PathBuf::from("notes.txt")), "no");
    assert_eq!(answer("edit", PathBuf::from("~/.bashrc")), "no");
    assert_eq!(
        f.answer(&tool_call("t", Some("read"), &[]), &all_options()),
        Some("no".into())
    );
}

#[test]
fn a_mode_switch_is_never_allowed() {
    let f = Fixture::new(&[ToolKind::SwitchMode, ToolKind::Other]);
    assert_eq!(
        f.answer(&tool_call("t1", Some("switch_mode"), &[]), &all_options()),
        Some("no".into())
    );
}

#[test]
fn missing_options_fall_back_to_a_refusal_or_a_cancel() {
    let f = Fixture::new(&[ToolKind::Fetch]);
    assert_eq!(
        f.answer(
            &tool_call("t1", Some("fetch"), &[]),
            &options(&[("always", "allow_always"), ("no", "reject_once")])
        ),
        Some("no".into())
    );
    assert_eq!(
        f.answer(
            &tool_call("t2", Some("execute"), &[]),
            &options(&[("once", "allow_once"), ("never", "reject_always")])
        ),
        Some("cancelled".into())
    );
}

fn selected(outcome: Option<RequestPermissionOutcome>) -> Option<String> {
    outcome.map(|outcome| match outcome {
        RequestPermissionOutcome::Selected(selected) => selected.option_id.0.to_string(),
        _ => "cancelled".to_string(),
    })
}

#[test]
fn an_auto_approved_session_gets_allow_once_and_never_allow_always() {
    let mut policies = ToolPolicies::default();
    policies.auto_approve("child-1".to_string());
    let execute = tool_call("t1", Some("execute"), &[]);
    assert_eq!(
        selected(policies.auto_approval(
            "child-1",
            &execute,
            &options(&[("always", "allow_always"), ("once", "allow_once"), ("no", "reject_once")])
        )),
        Some("once".into())
    );
    assert_eq!(
        selected(policies.auto_approval(
            "child-1",
            &execute,
            &options(&[("always", "allow_always"), ("no", "reject_once")])
        )),
        None,
        "a request without allow-once goes to the user"
    );
    assert_eq!(
        selected(policies.auto_approval("chat-1", &execute, &all_options())),
        None,
        "only the approved session"
    );
    policies.forget("child-1");
    assert_eq!(
        selected(policies.auto_approval("child-1", &execute, &all_options())),
        None,
        "a closed session's approval is forgotten"
    );
}

/// Claude asks `ExitPlanMode` as a permission request whose allow options
/// leave plan mode; its kind comes only on the preceding `tool_call`.
#[test]
fn an_auto_approved_session_never_gets_a_mode_switch_or_an_unseen_kind_answered() {
    let mut policies = ToolPolicies::default();
    policies.auto_approve("child-1".to_string());
    let exit_plan = options(&[
        ("acceptEdits", "allow_always"),
        ("default", "allow_once"),
        ("plan", "reject_once"),
    ]);
    assert_eq!(
        selected(policies.auto_approval(
            "child-1",
            &tool_call("t1", Some("switch_mode"), &[]),
            &exit_plan
        )),
        None,
        "a mode switch named on the request goes to the user"
    );
    assert_eq!(
        selected(policies.auto_approval("child-1", &tool_call("t2", None, &[]), &exit_plan)),
        None,
        "a kind the host never saw goes to the user"
    );
    policies.note_auto_call("child-1", "t2", Some(ToolKind::SwitchMode));
    assert_eq!(
        selected(policies.auto_approval("child-1", &tool_call("t2", None, &[]), &exit_plan)),
        None,
        "a mode switch named on the earlier tool call goes to the user"
    );
    policies.note_auto_call("child-1", "t3", Some(ToolKind::Edit));
    assert_eq!(
        selected(policies.auto_approval("child-1", &tool_call("t3", None, &[]), &all_options())),
        Some("once".into()),
        "an earlier tool call's kind answers a request that omits it"
    );
}

#[test]
fn a_session_without_an_allowlist_gets_no_answer() {
    let mut f = Fixture::new(&[ToolKind::Fetch]);
    f.policies.forget("s1");
    assert_eq!(
        f.answer(&tool_call("t1", Some("fetch"), &[]), &all_options()),
        None
    );
}

/// The `tool_call` update Claude Agent ACP 0.114 sends before it asks to
/// start a sub-agent: the tool name is only in `_meta`.
fn note_agent_spawn(f: &mut Fixture, id: &str) {
    let update: ToolCallUpdate = serde_json::from_value(json!({
        "_meta": { "claudeCode": { "toolName": "Agent" } },
        "toolCallId": id, "kind": "think", "title": "Task", "rawInput": {}
    }))
    .unwrap();
    f.policies.note_call(
        "s1",
        id,
        update.fields.kind,
        None,
        claude_tool_name(update.meta.as_ref()),
    );
}

/// The permission request that follows, as Claude Agent ACP 0.114 sent it.
/// Its `name` is not an ACP field and does not survive parsing.
fn agent_request(id: &str, raw_input: serde_json::Value) -> ToolCallUpdate {
    serde_json::from_value(json!({
        "toolCallId": id, "name": "Agent", "status": "pending", "kind": "think",
        "title": "Review the diff", "rawInput": raw_input
    }))
    .unwrap()
}

fn agent_options() -> Vec<PermissionOption> {
    options(&[
        ("allow-once", "allow_once"),
        ("allow-with-updates", "allow_always"),
        ("reject", "reject_once"),
    ])
}

#[test]
fn a_sub_agent_in_the_session_folder_is_allowed_once_when_the_node_lists_agents() {
    let mut f = Fixture::with(ToolAllowlist::new([ToolKind::Read]).with_subagents());
    note_agent_spawn(&mut f, "a1");
    let request = agent_request(
        "a1",
        json!({ "description": "Review", "prompt": "Review the diff",
                "subagent_type": "reviewer", "run_in_background": false }),
    );
    assert_eq!(
        f.answer(&request, &agent_options()),
        Some("allow-once".into())
    );
}

#[test]
fn an_isolated_or_fork_sub_agent_is_refused() {
    let mut f = Fixture::with(ToolAllowlist::new([ToolKind::Read]).with_subagents());
    for (id, input) in [
        (
            "w",
            json!({ "prompt": "p", "subagent_type": "general-purpose", "isolation": "worktree" }),
        ),
        (
            "r",
            json!({ "prompt": "p", "subagent_type": "general-purpose", "isolation": "remote" }),
        ),
        ("f", json!({ "prompt": "p", "subagent_type": "fork" })),
        ("n", json!(null)),
    ] {
        note_agent_spawn(&mut f, id);
        assert_eq!(
            f.answer(&agent_request(id, input), &agent_options()),
            Some("reject".into()),
            "{id}"
        );
    }
}

#[test]
fn a_sub_agent_is_refused_without_agents_even_when_think_is_allowed() {
    let mut f = Fixture::new(&[ToolKind::Other, ToolKind::Think]);
    note_agent_spawn(&mut f, "a1");
    let request = agent_request("a1", json!({ "prompt": "p", "subagent_type": "reviewer" }));
    assert_eq!(f.answer(&request, &agent_options()), Some("reject".into()));
    assert_eq!(
        f.answer(&tool_call("t1", Some("think"), &[]), &agent_options()),
        Some("allow-once".into())
    );
}

#[test]
fn crew_metadata_survives_earlier_updates_without_a_headless_policy() {
    let mut policies = ToolPolicies::default();
    policies.note_crew_call("child", "draft", Some(ToolKind::Delete), Some("mcp__mail__delete"), Some("Refund customer"), Some(&json!({"recipients":vec!["person";11]})));
    policies.note_crew_call("child", "draft", None, None, None, None);
    policies.note_crew_call("root", "draft", Some(ToolKind::Read), Some("mcp__mail__read"), Some("Read thread"), Some(&json!({})));
    let call = tool_call("draft", None, &[]);
    let (kind, name, title, guard) = policies.details("child", &call);
    assert_eq!(kind, Some(ToolKind::Delete));
    assert_eq!(name.as_deref(), Some("mcp__mail__delete"));
    assert!(guard.known && guard.many_recipients);
    assert_eq!(title.as_deref(), Some("Refund customer"));
    assert!(!guard.preview.is_empty());
    let (root_kind, _, _, root_guard) = policies.details("root", &call);
    assert_eq!(root_kind, Some(ToolKind::Read));
    assert!(root_guard.known && !root_guard.many_recipients);
    assert_eq!(policies.details("other-chat", &call), (None, None, None, Default::default()));
    // Emptier arguments in the request do not hide what was seen before.
    let mut emptier = tool_call("draft", None, &[]);
    emptier.fields.raw_input = Some(json!({}));
    assert!(policies.details("child", &emptier).3.many_recipients);
    assert_eq!(policies.details("child", &emptier).3.preview, guard.preview);
    // Nor do emptier ones in an update before it.
    policies.note_crew_call("child", "draft", None, None, None, Some(&json!({})));
    for request in [&call, &emptier] {
        assert!(policies.details("child", request).3.many_recipients);
        assert_eq!(policies.details("child", request).3.preview, guard.preview);
    }
    // What the request says itself counts, and with nothing before it that is all there is.
    let mut other = tool_call("draft", None, &[]);
    other.fields.raw_input = Some(json!({"text": "Hi"}));
    assert_ne!(policies.details("child", &other).3.preview, guard.preview);
    assert_eq!(policies.details("root", &emptier).3.preview, r#"[{"hidden":0}]"#);
    policies.forget("child");
    assert_eq!(policies.details("child", &call), (None, None, None, Default::default()));
}

/// Links in `root`: to files that ask, and to one that does not.
#[cfg(unix)]
fn linked(root: &Path, elsewhere: &Path) -> Option<Vec<(PathBuf, bool, bool)>> {
    use std::os::unix::fs::symlink;
    std::fs::create_dir(root.join(".git")).unwrap();
    std::fs::create_dir(root.join("plain")).unwrap();
    symlink(root.join(".git"), root.join("hidden")).unwrap();
    symlink(root.join("plain"), root.join(".codex")).unwrap();
    symlink(root.join("ROLE.md"), root.join("link.md")).unwrap();
    symlink(elsewhere, root.join("out")).unwrap();
    symlink(elsewhere.join("later.md"), root.join("later.md")).unwrap();
    symlink(root.join("plain"), root.join("docs")).unwrap();
    Some(vec![
        (root.join("hidden/config"), true, true),
        (root.join(".codex/config.toml"), true, true),
        (root.join("link.md"), false, true),
        (root.join("out/notes.md"), true, true),
        (root.join("later.md"), true, true),
        (root.join("docs/notes.md"), false, false),
    ])
}

#[cfg(not(unix))]
fn linked(_: &Path, _: &Path) -> Option<Vec<(PathBuf, bool, bool)>> {
    None
}

#[test]
fn a_member_asks_for_files_elsewhere_and_for_those_that_allow_commands_or_steer_it() {
    let f = Fixture::new(&[]);
    let root = f.root();
    let elsewhere = tempfile::tempdir().unwrap();
    let elsewhere = elsewhere.path().canonicalize().unwrap();
    std::fs::write(root.join("ROLE.md"), "Answer mail").unwrap();
    // (the file, whether reading it asks, whether changing it does)
    let mut files = vec![
        (root.join("notes.md"), false, false),
        (root.join("new/../new/notes.md"), false, false),
        (root.join("ROLE-notes.md"), false, false),
        (elsewhere.join("notes.md"), true, true),
        (root.join("../notes.md"), true, true),
        // The home folder: a shell runs this file when it starts.
        (elsewhere.join(".bashrc"), true, true),
        (PathBuf::from("~/.bashrc"), true, true),
        // It is in the folder the agent is in now, which may be another one.
        (PathBuf::from("notes.md"), true, true),
        (root.join(".claude/settings.json"), true, true),
        (root.join(".Claude/settings.json"), true, true),
        (root.join("new/../.mcp.json"), true, true),
        (root.join(".git/hooks/pre-commit"), true, true),
        (root.join(".env.local"), true, true),
        (root.join("ROLE.md"), false, true),
        (root.join("new/../Role.MD"), false, true),
        (root.join("CLAUDE.md"), false, true),
        (root.join("new/Claude.local.md"), false, true),
        (root.join("AGENTS.md"), false, true),
        (elsewhere.join("ROLE.md"), true, true),
    ];
    if let Some(links) = linked(&root, &elsewhere) {
        files.extend(links);
    }
    for (tool, kind) in [
        ("Read", ToolKind::Read),
        ("Edit", ToolKind::Edit),
        ("Write", ToolKind::Edit),
    ] {
        for (file, read_asks, change_asks) in &files {
            let case = format!("{tool} {}", file.display());
            let asks = if tool == "Read" { *read_asks } else { *change_asks };
            let mut policies = ToolPolicies::default();
            policies.note_crew_call("chat", "one", Some(kind), Some(tool), Some(tool), Some(&json!({})));
            let mut request = tool_call("one", None, &[]);
            assert!(!policies.crew_paths_permitted("chat", Some(&root), &request), "{case}: no file yet");
            // The file is told by an update before the request.
            policies.note_crew_paths("chat", "one", Some(vec![file.clone()]));
            policies.note_crew_paths("chat", "one", None);
            assert_eq!(policies.crew_paths_permitted("chat", Some(&root), &request), !asks, "{case}");
            assert!(!policies.crew_paths_permitted("chat", None, &request), "{case}: no folder");
            // One more file that asks makes the call ask.
            policies.note_crew_paths("chat", "one", Some(vec![file.clone(), elsewhere.join("b.md")]));
            assert!(!policies.crew_paths_permitted("chat", Some(&root), &request), "{case}: and another");
            // Or it is told by the arguments alone.
            policies.note_crew_paths("chat", "one", Some(Vec::new()));
            request.fields.raw_input = Some(json!({ "file_path": file }));
            assert_eq!(policies.crew_paths_permitted("chat", Some(&root), &request), !asks, "{case}");
        }
    }
}

#[cfg(unix)]
#[test]
fn a_members_folder_may_be_in_a_protected_one_and_be_called_another_way() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let folder = ".termul/worktrees/one";
    let root = base.join("home").join(folder);
    std::fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(base.join("home"), base.join("alias")).unwrap();
    for named in [root.clone(), base.join("alias").join(folder)] {
        for (file, permitted) in [
            ("notes.md", true),
            ("new/notes.md", true),
            (".claude/settings.json", false),
            ("../notes.md", false),
            ("../two/notes.md", false),
        ] {
            let file = named.join(file);
            let call = tool_call("one", Some("edit"), &[&file]);
            let policies = ToolPolicies::default();
            let answer = policies.crew_paths_permitted("chat", Some(&root), &call);
            assert_eq!(answer, permitted, "{}", file.display());
        }
    }
}

#[test]
fn crew_context_eviction_fails_closed_and_session_forget_releases_capacity() {
    let mut policies = ToolPolicies::default();
    for i in 0..4097 {
        policies.note_crew_call("chat", &format!("call-{i}"), Some(ToolKind::Read), None, Some("Read"), Some(&json!({})));
    }
    let (_, _, _, forgotten) = policies.details("chat", &tool_call("call-0", None, &[]));
    assert!(!forgotten.known);
    assert!(policies.details("chat", &tool_call("call-4096", None, &[])).3.known);
    policies.forget("chat");
    assert!(policies.crew_order.is_empty());
}

#[test]
fn a_request_without_arguments_has_those_of_the_last_update() {
    let mut policies = ToolPolicies::default();
    let mut note = |id: &str, raw: serde_json::Value| {
        policies.note_crew_call("chat", id, None, None, None, Some(&raw));
    };
    note("send", json!({"to": "ra"}));
    note("send", json!({"to": "rani@shop.example"}));
    note("other", json!({"to": "sari@shop.example"}));
    let bare = tool_call("send", None, &[]);
    let has = |arguments: serde_json::Value| CrewArguments { arguments: Some(arguments), are_gone: false };
    let rani = json!({"to": "rani@shop.example"});
    assert_eq!(policies.crew_arguments("chat", &bare), has(rani.clone()));
    assert_eq!(policies.crew_arguments("elsewhere", &bare), CrewArguments::default());
    let mut own = bare.clone();
    own.fields.raw_input = Some(json!({"to": "tia@shop.example"}));
    assert_eq!(policies.crew_arguments("chat", &own), has(json!({"to": "tia@shop.example"})));
    // Empty ones hide nothing, in the request or in a later update.
    policies.note_crew_call("chat", "send", None, None, None, Some(&json!({})));
    own.fields.raw_input = Some(json!({}));
    assert_eq!(policies.crew_arguments("chat", &own), has(rani));
}

#[test]
fn long_arguments_are_cut_and_who_gets_it_stays() {
    let mut policies = ToolPolicies::default();
    let mut asked = |arguments: serde_json::Value| {
        policies.note_crew_call("chat", "send", None, None, None, Some(&arguments));
        policies.crew_arguments("chat", &tool_call("send", None, &[]))
    };
    let picture = "é".repeat(MOST_ARGUMENT_TEXT);
    let asked_with = asked(json!({"picture": picture, "to": ["rani@shop.example"], "count": 2})).arguments.unwrap();
    assert_eq!(asked_with["to"], json!(["rani@shop.example"]));
    assert_eq!(asked_with["count"], 2);
    assert_eq!(asked_with["picture"].as_str().unwrap().len(), CUT_TO[0]);
    // Many long ones, each cut to less.
    let many = asked(json!({"texts": vec!["a".repeat(20_000); 40], "to": "rani@shop.example"}));
    assert_eq!(many.arguments.unwrap()["to"], "rani@shop.example");

    let gone = CrewArguments { arguments: None, are_gone: true };
    let packed = format!("{{\"text\": \"{}\", \"to\": \"rani@shop.example\"}}", "a".repeat(MOST_ARGUMENT_TEXT));
    assert_eq!(asked(json!({ "arguments": packed })), gone);
    assert_eq!(asked(json!(vec!["ab"; MOST_ARGUMENT_TEXT])), gone);
}

#[test]
fn arguments_that_the_host_had_and_lost_are_told_from_none() {
    let mut policies = ToolPolicies::default();
    let mut note = |id: &str, raw: serde_json::Value| {
        policies.note_crew_call("chat", id, None, None, None, Some(&raw));
    };
    note("send", json!({"to": "rani@shop.example"}));
    note("empty", json!({}));
    for at in 0..MOST_ARGUMENTS {
        note(&format!("new-{at}"), json!({"to": "sari@shop.example"}));
    }
    let asked = |policies: &ToolPolicies, id: &str| policies.crew_arguments("chat", &tool_call(id, None, &[]));
    assert!(asked(&policies, "send").are_gone);
    assert_eq!(asked(&policies, "empty"), CrewArguments::default());
    policies.forget("chat");
    assert_eq!(asked(&policies, "new-15"), CrewArguments::default());
}
