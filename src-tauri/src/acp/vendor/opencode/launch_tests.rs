use std::path::Path;

use agent_client_protocol::v1::schema::{EnvVariable, McpServer, ToolKind};

use super::super::tests::{config as agent_config, init_result, Rig};
use super::super::{reply, TOOL_META};
use super::*;
use crate::acp::session::ToolAllowlist;
use crate::acp::vendor::Setup as VendorSetup;

/// The effect the last matching rule gives, for the patterns used here.
fn effect(rules: &[Value], action: &str, resource: &str) -> String {
    let hit = |pattern: &str, text: &str| {
        let pattern = regex::escape(pattern).replace("\\*", ".*");
        regex::Regex::new(&format!("^{pattern}$")).unwrap().is_match(text)
    };
    rules
        .iter()
        .rev()
        .find(|r| hit(r["action"].as_str().unwrap(), action) && hit(r["resource"].as_str().unwrap(), resource))
        .map_or("ask".into(), |r| r["effect"].as_str().unwrap().to_string())
}

fn limits(kinds: &[ToolKind], servers: &[&str]) -> Limits {
    Limits {
        tools: ToolAllowlist::new(kinds.iter().copied()),
        cwd: "/work/repo".into(),
        servers: servers.iter().map(|s| s.to_string()).collect(),
    }
}

fn modes(current: &str, ids: &[&str]) -> Value {
    let options: Vec<Value> = ids.iter().map(|id| json!({ "value": id, "name": id })).collect();
    let legacy: Vec<Value> = ids.iter().map(|id| json!({ "id": id, "name": id })).collect();
    json!({
        "configOptions": [{ "id": "mode", "name": "Session Mode", "category": "mode", "type": "select", "currentValue": current, "options": options }],
        "modes": { "currentModeId": current, "availableModes": legacy }
    })
}

fn opened(id: &str, current: &str, ids: &[&str]) -> Value {
    let mut reply = modes(current, ids);
    reply["sessionId"] = json!(id);
    reply
}

const CHAT: [&str; 4] = ["build", "plan", ASK_MODE, HELPER_MODE];

struct Bench {
    rig: Rig,
    agent: String,
    env: HashMap<String, String>,
    init: Value,
}

impl Bench {
    fn start(role: Role, version: &str, plan: Option<Plan>, extra: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_string_lossy().into_owned();
        let mut config = agent_config();
        for (k, v) in [("HOME", home.as_str()), ("USERPROFILE", &home), ("XDG_CONFIG_HOME", &format!("{home}/.config"))] {
            config.env.insert(k.into(), v.into());
        }
        for (k, v) in extra {
            config.env.insert(k.to_string(), v.to_string());
        }
        let _ticket = plan.and_then(|p| plan::plan(&mut config, p));
        let env = config.env.iter().map(|(k, v)| EnvVariable::new(k, v)).collect::<Vec<_>>();
        let mut server = McpServer::Stdio(McpServerStdio::new("OpenCode", "opencode").args(vec!["acp".to_string()]).env(env));
        let agent = uuid::Uuid::new_v4().to_string();
        let launch = Launch { agent_id: agent.clone(), role, ..Launch::default() };
        let setup = VendorSetup::of(&config, role == Role::Headless, false).unwrap().with_launch(launch);
        let mut rig = Rig { adapter: setup.start(&mut server), init: Value::Null, dir };
        let McpServer::Stdio(stdio) = server else { unreachable!() };
        let env = stdio.env.into_iter().map(|v| (v.name, v.value)).collect();
        let out = rig.host(0, "initialize", json!({ "protocolVersion": 1, "clientCapabilities": { "elicitation": { "form": {} } } }));
        let init = out.agent[0]["params"].clone();
        rig.reply(0, init_result(version));
        Self { rig, agent, env, init }
    }

    fn chat() -> Self {
        Self::start(Role::Chat, "2.7.0", None, &[])
    }

    fn open(&mut self, id: u64, opening: Opening) -> Out {
        let cwd = self.rig.cwd();
        self.rig.host(id, "session/new", json!({ "cwd": cwd, "mcpServers": [], "_meta": { OPEN_META: opening.wire() } }))
    }

    /// Answer the restart in `out`; returns its config and the frame sent on.
    fn restarted(&mut self, out: &Out) -> (HashMap<String, String>, Value) {
        let restart = out.restart.as_ref().expect("a restart");
        assert_eq!(out.agent.len(), 1);
        assert_eq!(out.agent[0]["method"], "initialize");
        assert_eq!(out.agent[0]["params"], self.init);
        let next = self.rig.agent(reply(out.agent[0]["id"].clone(), init_result("2.7.0")));
        (restart.env.iter().cloned().collect(), next.agent[0].clone())
    }

    fn write(&self, file: &str, body: &str) {
        let path = Path::new(&self.rig.cwd()).join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
}

fn content(env: &HashMap<String, String>) -> Value {
    serde_json::from_str(&env[CONTENT]).unwrap()
}

fn helper() -> Opening {
    Opening { helper: true, ..Opening::default() }
}

#[test]
fn a_run_has_only_the_allowed_tools() {
    let none = config::run_rules(&limits(&[], &["gh"]));
    for action in ["read", "edit", "shell", "execute", "webfetch", "subagent", "question", "gh_list", "opencode_session_create", "automation_create", "external_directory"] {
        assert_eq!(effect(&none, action, "x"), "deny", "{action}");
    }
    let rules = config::run_rules(&limits(&[ToolKind::Read, ToolKind::Edit, ToolKind::Search, ToolKind::Other], &["my.gh", "opencode"]));
    assert_eq!(effect(&rules, "read", "src/a.rs"), "ask");
    assert_eq!(effect(&rules, "grep", "x"), "ask");
    assert_eq!(effect(&rules, "my_gh_list", "*"), "allow");
    for path in [".env", "a/.env.local", "prod.env", ".git/config", "a/.opencode/x", "opencode.json", "../x"] {
        assert_eq!(effect(&rules, "edit", path), "deny", "{path}");
    }
    for action in ["shell", "execute", "webfetch", "other_tool", "opencode_session_move", "external_directory"] {
        assert_eq!(effect(&rules, action, "x"), "deny", "{action}");
    }
    let fetch = config::run_rules(&limits(&[ToolKind::Fetch], &[]));
    assert_eq!(effect(&fetch, "webfetch", "https://a"), "allow");
    assert_eq!(effect(&fetch, "execute", "*"), "allow");
    assert_eq!(effect(&fetch, "opencode_api", "GET /"), "deny");
}

#[test]
fn a_worktree_inside_a_protected_folder_stays_readable() {
    let mut inside = limits(&[ToolKind::Read], &[]);
    inside.cwd = "/repo/.termul/worktrees/a".into();
    let rules = config::run_rules(&inside);
    assert_eq!(effect(&rules, "read", "/repo/.termul/worktrees/a/x"), "ask");
    assert_eq!(effect(&rules, "read", ".termul/x"), "deny");
}

#[test]
fn the_asking_agent_asks_and_closes_escapes() {
    let rules = config::ask_rules();
    for action in ["shell", "edit", "websearch", "webfetch", "external_directory", "gh_create", "troupe_subagent_start", "new_tool"] {
        assert_eq!(effect(&rules, action, "x"), "ask", "{action}");
    }
    for action in ["subagent", "execute", "opencode_session_create", "opencode_session_move", "opencode_api", "automation_create", "cd"] {
        assert_eq!(effect(&rules, action, "x"), "deny", "{action}");
    }
    assert_eq!(effect(&rules, "read", "a.txt"), "allow");
    assert_eq!(effect(&rules, "read", "a/.env"), "ask");
}

#[test]
fn the_users_config_is_kept_and_ours_wins() {
    let base = jsonc::parse(r#"{ // mine
        "model": "a/b", "mcp": {"servers": {}},
        "agent": {"troupe-run": {"prompt": "x"}},
        "agents": {"troupe-run": {"permissions": []}, "own": {}},
        "policies": [{"action": "tool.use", "resource": "x:*", "effect": "deny"}],
    }"#).unwrap();
    let built = Value::Object(config::build(base.as_object().unwrap(), &Setup::Headless(limits(&[ToolKind::Other], &["gh"]))));
    assert_eq!(built["model"], "a/b");
    assert!(built["agents"]["own"].is_object());
    assert!(built["agent"].get(RUN_MODE).is_none());
    assert!(built.get("mcp").is_none());
    assert_eq!(built["default_agent"], RUN_MODE);
    assert_eq!(built["automations"], false);
    let policies = built["policies"].as_array().unwrap();
    assert_eq!(policies[0]["resource"], "x:*");
    assert!(policies.contains(&json!({ "action": "mcp.use", "resource": "gh", "effect": "allow" })));
    assert!(policies.contains(&json!({ "action": "experimental.permission.save", "resource": "*", "effect": "deny" })));
    assert!(built["plugins"].as_array().unwrap().contains(&json!("-opencode.tools")));
    let chat = Value::Object(config::build(&Map::new(), &Setup::Chat));
    assert!(chat.get("default_agent").is_none());
    assert_eq!(jsonc::parse(r#"{"a":"//,}", /* c */ "b":[1,],}"#), Some(json!({ "a": "//,}", "b": [1] })));
    assert_eq!(jsonc::parse("{"), None);
}

#[test]
fn only_checked_versions_are_supported() {
    assert!(supported("2.6.0") && supported("opencode v2.7.1") && supported("2.10.0"));
    for v in ["2.5.9", "1.19.6", "3.0.0", "", "dev"] {
        assert!(!supported(v), "{v}");
    }
}

#[test]
fn a_headless_run_is_held_to_its_agent() {
    let mut b = Bench::start(Role::Headless, "2.7.0", Some(Plan::Headless(limits(&[ToolKind::Read], &[]))), &[]);
    assert!(!b.env.contains_key(plan::TICKET));
    assert_eq!(b.env[PROJECT_OFF[0]], "1");
    assert!(b.init["clientCapabilities"].get("elicitation").is_none());
    let cwd = b.rig.cwd();
    let opening = Opening { limits: Some(Limits { cwd: cwd.clone(), ..limits(&[ToolKind::Read], &[]) }), ..Opening::default() };
    let out = b.rig.host(1, "session/new", json!({ "cwd": cwd, "mcpServers": [{ "name": "x" }], "additionalDirectories": ["/"], "_meta": { OPEN_META: opening.wire(), "claudeCode": {} } }));
    let (env, sent) = b.restarted(&out);
    assert_eq!(content(&env)["default_agent"], RUN_MODE);
    assert_eq!(sent["params"], json!({ "cwd": cwd, "mcpServers": [] }));
    let out = b.rig.reply(1, opened("ses_1", RUN_MODE, &[RUN_MODE, "build"]));
    assert_eq!(view::offered(&out.host[0]["result"]), [RUN_MODE]);
    assert!(confined(&b.agent, "ses_1"));
    let out = b.rig.host(2, "session/set_mode", json!({ "sessionId": "ses_1", "modeId": "build" }));
    assert!(out.agent.is_empty() && out.host[0]["error"].is_object());
    let out = b.rig.agent(super::super::call(json!(9), "elicitation/create", json!({ "sessionId": "ses_1", "requestedSchema": { "required": [] } })));
    assert_eq!(out.agent[0]["result"], json!({ "action": "accept", "content": {} }));
    let out = b.rig.agent(super::super::call(json!(10), "session/request_permission", json!({ "sessionId": "ses_1", "toolCall": { "toolCallId": "t", "name": "read" } })));
    assert_eq!(out.host[0]["params"]["toolCall"]["_meta"][TOOL_META]["name"], "read");
    let out = b.rig.prompt(3, " /review now");
    assert!(out.agent[0]["params"]["prompt"][0]["text"].as_str().unwrap().starts_with('\u{200b}'));
    let out = b.rig.update(json!({ "sessionUpdate": "current_mode_update", "currentModeId": "build" }));
    assert_eq!(out.agent[0]["method"], "session/cancel");
    assert!(!confined(&b.agent, "ses_1"));
}

#[test]
fn a_headless_run_fails_closed() {
    let opening = || Opening { limits: Some(Limits::default()), ..Opening::default() };
    let mut b = Bench::start(Role::Headless, "2.7.0", None, &[]);
    let out = b.open(1, opening());
    b.restarted(&out);
    let out = b.rig.reply(1, opened("ses_1", "build", &["build", RUN_MODE]));
    assert!(out.host[0]["error"].is_object());
    assert!(!confined(&b.agent, "ses_1"));
    for (version, extra) in [("2.4.0", vec![]), ("2.7.0", vec![(CONTENT, "{broken")])] {
        let mut b = Bench::start(Role::Headless, version, None, &extra);
        let out = b.open(1, opening());
        assert!(out.agent.is_empty() && out.host[0]["error"].is_object(), "{version}");
    }
}

#[test]
fn a_chat_offers_the_asking_mode_and_hides_the_helper() {
    let mut b = Bench::chat();
    let out = b.open(1, Opening::default());
    let (env, _) = b.restarted(&out);
    assert_eq!(env[PROJECT_OFF[0]], "0");
    let out = b.rig.reply(1, opened("ses_1", "build", &CHAT));
    let result = &out.host[0]["result"];
    assert_eq!(view::offered(result), ["build", "plan", ASK_MODE]);
    assert_eq!(result["modes"]["availableModes"][2]["name"], "Ask first");
    assert_eq!(mode_in(result).as_deref(), Some("build"));
    assert!(offers_ask(&b.agent));
    let out = b.rig.host(2, "session/set_config_option", json!({ "sessionId": "ses_1", "configId": "mode", "value": HELPER_MODE }));
    assert!(out.host[0]["error"].is_object());
    // A second chat in the same process needs no restart.
    let out = b.open(3, Opening::default());
    assert!(out.restart.is_none() && out.agent.len() == 1);
}

#[test]
fn a_helper_runs_without_tools_and_shows_the_usual_modes() {
    let mut b = Bench::chat();
    b.write("opencode.json", r#"{"model":"a/b"}"#);
    let out = b.open(1, helper());
    let (env, _) = b.restarted(&out);
    assert_eq!(env[PROJECT_OFF[0]], "1");
    let out = b.rig.reply(1, opened("ses_1", "build", &CHAT));
    assert!(out.host.is_empty());
    assert_eq!(out.agent[0]["params"]["value"], HELPER_MODE);
    let out = b.rig.agent(reply(out.agent[0]["id"].clone(), json!({ "configOptions": modes(HELPER_MODE, &CHAT)["configOptions"] })));
    let result = &out.host[0]["result"];
    assert_eq!(out.host[0]["id"], 1);
    assert_eq!(result["modes"]["currentModeId"], "build");
    assert_eq!(result["configOptions"][0]["currentValue"], "build");
    let out = b.rig.host(2, "session/set_mode", json!({ "sessionId": "ses_1", "modeId": "build" }));
    assert!(out.host[0]["error"].is_object());
    // The next chat gets its project config back.
    b.rig.host(3, "session/close", json!({ "sessionId": "ses_1" }));
    b.rig.reply(3, json!({}));
    let out = b.open(4, Opening::default());
    let (env, _) = b.restarted(&out);
    assert_eq!(env[PROJECT_OFF[0]], "0");
}

#[test]
fn a_helper_that_cannot_switch_does_not_open() {
    let mut b = Bench::chat();
    let out = b.open(1, helper());
    b.restarted(&out);
    let out = b.rig.reply(1, opened("ses_1", "build", &CHAT));
    let out = b.rig.agent(fail(out.agent[0]["id"].clone(), -32602, "no"));
    assert!(out.host[0]["error"].is_object());
}

#[test]
fn an_asking_run_starts_in_the_asking_mode() {
    let mut b = Bench::start(Role::Orchestrated, "2.7.0", Some(Plan::Run { asks: true }), &[]);
    let cwd = b.rig.cwd();
    let opening = Opening { asks: true, ..Opening::default() };
    let out = b.rig.host(1, "session/load", json!({ "sessionId": "ses_1", "cwd": cwd, "mcpServers": [], "_meta": { OPEN_META: opening.wire() } }));
    let (env, _) = b.restarted(&out);
    assert_eq!(content(&env)["default_agent"], ASK_MODE);
    assert!(env[FLAGS].contains("-full_codemode"));
    let out = b.rig.reply(1, modes("build", &[ASK_MODE, "build"]));
    let out = b.rig.agent(reply(out.agent[0]["id"].clone(), json!({ "configOptions": modes(ASK_MODE, &[ASK_MODE, "build"])["configOptions"] })));
    assert_eq!(mode_in(&out.host[0]["result"]).as_deref(), Some(ASK_MODE));
    let out = b.rig.agent(super::super::call(json!(7), "elicitation/create", json!({ "sessionId": "ses_1", "mode": "form", "requestedSchema": { "type": "object", "properties": { "q0": { "type": "string", "oneOf": [{ "const": "a", "title": "a" }] }, "q0_custom": { "type": "string" } } } })));
    assert_eq!(out.host[0]["params"]["_meta"][ASK_META], true);
    let out = b.rig.agent(super::super::call(json!(8), "elicitation/create", json!({ "sessionId": "ses_1", "mode": "form", "requestedSchema": { "type": "object", "required": ["choice"], "properties": { "choice": { "type": "string" } } } })));
    assert!(out.host[0]["params"]["_meta"].get(ASK_META).is_none());
}

#[test]
fn an_untrusted_folder_runs_without_its_config() {
    let mut b = Bench::chat();
    b.write(".opencode/plugins/p.js", "x");
    let cwd = b.rig.cwd();
    let (admission, _) = claude_trust::admit_client(&b.agent, &cwd, true, true, false, true).unwrap();
    assert_eq!(admission, claude_trust::Admission::HeldBack);
    let out = b.open(1, Opening::default());
    let (env, _) = b.restarted(&out);
    assert_eq!(env[PROJECT_OFF[0]], "1");
    b.rig.reply(1, opened("ses_1", "build", &CHAT));
    let out = b.rig.prompt(2, "hi");
    assert_eq!(out.host.len(), 1, "a notice");
    b.rig.reply(2, json!({ "stopReason": "end_turn" }));
    b.rig.host(3, "session/close", json!({ "sessionId": "ses_1" }));
    let refusal = claude_trust::admit_client(&b.agent, &cwd, false, false, false, true).err().unwrap();
    assert!(refusal.starts_with("Workspace Trust Required: OpenCode needs your permission"));
    claude_trust::admit_client(&b.agent, &cwd, false, false, true, true).unwrap();
    let out = b.open(4, Opening::default());
    let (env, _) = b.restarted(&out);
    assert_eq!(env[PROJECT_OFF[0]], "0");
}

#[test]
fn a_busy_process_takes_no_untrusted_folder() {
    let mut b = Bench::chat();
    claude_trust::enforce_for_test(&b.agent);
    let out = b.open(1, Opening::default());
    b.restarted(&out);
    b.rig.reply(1, opened("ses_1", "build", &CHAT));
    let other = b.rig.dir.path().join("other");
    std::fs::create_dir_all(other.join(".opencode/plugin")).unwrap();
    std::fs::write(other.join(".opencode/plugin/a.ts"), "x").unwrap();
    let out = b.rig.host(2, "session/new", json!({ "cwd": other, "mcpServers": [], "_meta": { OPEN_META: Opening::default().wire() } }));
    assert!(out.agent.is_empty() && out.host[0]["error"].is_object());
}

#[test]
fn project_config_that_needs_trust() {
    let dir = tempfile::tempdir().unwrap();
    let check = |file: &str, body: &str| {
        let root = tempfile::tempdir_in(dir.path()).unwrap();
        let path = root.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        let sub = root.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        needs_trust(&sub, &Own::default())
    };
    for (file, body) in [
        ("opencode.json", r#"{"mcp":{"servers":{"a":{}}}}"#),
        ("opencode.jsonc", "{ // c\n \"plugins\": [\"x\"], }"),
        ("opencode.json", r#"{"model":"{env:SECRET}"}"#),
        ("opencode.json", r#"{"agents":{"a":{"permissions":[{}]}}}"#),
        ("opencode.json", r#"{"commands":{"a":{"template":"!`id`"}}}"#),
        ("opencode.json", r#"{"instructions":["https://x/y"]}"#),
        (".opencode/opencode.json", r#"{"providers":{"a":{}}}"#),
        (".opencode/plugins/a.js", ""),
        (".opencode/commands/a.md", "run !`id`"),
        (".opencode/agents/a.md", "---\npermission:\n  bash: allow\n---\nhi"),
        (".opencode/skills/a/SKILL.md", "---js\n{}\n---\n"),
        (".claude/skills/a/SKILL.md", "---JavaScript\n{}\n---\n"),
        (".agents/skills/a.md", "\u{feff}--- js\n{}\n---\n"),
    ] {
        assert!(check(file, body), "{file} {body}");
    }
    for (file, body) in [
        ("opencode.json", r#"{"$schema":"x","model":"a/b","instructions":["docs/*.md"],"mcp":{}}"#),
        (".opencode/agents/a.md", "---\ndescription: Reviews\nmode: subagent\n---\nhi"),
        (".opencode/command/a.md", "Review $ARGUMENTS"),
        (".opencode/skills/a/SKILL.md", "---\nname: a\n---\n"),
        ("AGENTS.md", "hi"),
    ] {
        assert!(!check(file, body), "{file} {body}");
    }
    let root = dir.path().join("listed");
    std::fs::create_dir_all(root.join("docs/a")).unwrap();
    std::fs::write(root.join("opencode.json"), r#"{"skills":["docs"]}"#).unwrap();
    std::fs::write(root.join("docs/a/SKILL.md"), format!("---{}js\n{{}}\n---\n", " ".repeat(300))).unwrap();
    assert!(needs_trust(&root, &Own::default()));
    let own = Own::of(&Env(HashMap::from([("HOME".to_string(), root.to_string_lossy().into_owned()), ("USERPROFILE".to_string(), root.to_string_lossy().into_owned())])));
    std::fs::remove_file(root.join("opencode.json")).unwrap();
    std::fs::create_dir_all(root.join(".claude")).unwrap();
    std::fs::rename(root.join("docs"), root.join(".claude/skills")).unwrap();
    assert!(needs_trust(&root, &Own::default()) && !needs_trust(&root, &own));
}

#[test]
fn no_command_hides_behind_context() {
    let mut prompt = json!([
        { "type": "text", "text": "<troupe-context>x</troupe-context>" },
        { "type": "text", "text": "/review" },
        { "type": "text", "text": "# Agent Skills\n\na: b\n\n---\n\n/init" }
    ]);
    assert!(view::no_command(&mut prompt));
    assert_eq!(prompt[1]["text"], "\u{200b}/review");
    assert_eq!(prompt[2]["text"], "# Agent Skills\n\na: b\n\n---\n\n\u{200b}/init");
}
