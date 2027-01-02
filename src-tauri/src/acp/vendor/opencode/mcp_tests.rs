use super::super::tests::{options, Rig};
use super::super::{note, Launch};
use super::*;
use crate::acp::host_mcp::contract::{self, Told};
use crate::acp::host_mcp::parent::HostPlanServer;

struct Host {
    rig: Rig,
    server: Arc<HostPlanServer>,
    agent: String,
}

impl Host {
    fn new() -> Self {
        let agent = format!("oc-mcp-{}", uuid::Uuid::new_v4());
        Self {
            rig: Rig::with(Launch { agent_id: agent.clone(), ..Launch::default() }),
            server: HostPlanServer::start(vec![], None),
            agent,
        }
    }

    fn entry(&self) -> (String, Value) {
        let (port, token, id) = self.server.register_session(&self.agent);
        let entry = json!({ "name": "troupe", "command": "/bin/troupe", "args": [CHILD_ARG], "env": [
            { "name": "TERMUL_PLAN_PORT", "value": port.to_string() },
            { "name": ENV_TOKEN, "value": token },
            { "name": ENV_SESSION_ID, "value": id } ] });
        (token, entry)
    }

    /// Open `session` in `cwd` and return the server OpenCode got.
    fn open(&mut self, n: u64, session: &str, cwd: &str) -> Value {
        let (token, entry) = self.entry();
        let other = json!({ "name": "docs", "command": "docs", "args": [], "env": [] });
        let out = self.rig.host(n, "session/new", json!({ "cwd": cwd, "mcpServers": [entry, other] }));
        let sent = out.agent[0]["params"]["mcpServers"].clone();
        assert_eq!(sent[1], other);
        let mut opened = options("build");
        opened["sessionId"] = json!(session);
        self.rig.reply(n, opened);
        self.server.bind_session(&token, session);
        sent[0].clone()
    }
}

#[test]
fn sessions_of_one_folder_share_one_server() {
    let mut host = Host::new();
    let cwd = host.rig.cwd();
    let first = host.open(10, "ses_a", &cwd);
    assert!(opencode::is_shared(env(&first, ENV_SESSION_ID).unwrap()));
    assert_eq!(host.open(11, "ses_b", &format!("{cwd}/")), first);
    assert_ne!(host.open(12, "ses_c", &format!("{cwd}/sub")), first);

    host.rig.host(13, "session/close", json!({ "sessionId": "ses_a" }));
    host.server.unregister_session(&host.agent, "ses_a");
    let (token, entry) = host.entry();
    host.server.bind_reopen_session(&token, "ses_a");
    let out = host.rig.host(14, "session/resume", json!({ "sessionId": "ses_a", "cwd": cwd, "mcpServers": [entry] }));
    assert_eq!(out.agent[0]["params"]["mcpServers"][0], first);

    let shared = env(&first, ENV_TOKEN).unwrap().to_string();
    drop(host);
    assert!(opencode::find(&shared).is_none(), "the token ends with the process");
}

#[test]
fn a_server_the_host_did_not_issue_stays() {
    let mut host = Host::new();
    let cwd = host.rig.cwd();
    host.open(10, "ses_a", &cwd);
    let (_, mut forged) = host.entry();
    set_env(&mut forged, ENV_TOKEN, "forged");
    let out = host.rig.host(11, "session/new", json!({ "cwd": cwd, "mcpServers": [forged] }));
    assert_eq!(out.agent[0]["params"]["mcpServers"][0], forged);
}

#[test]
fn children_are_learned_from_the_wire() {
    let mut host = Host::new();
    let cwd = host.rig.cwd();
    let first = host.open(10, "ses_a", &cwd);
    let seen = opencode::find(env(&first, ENV_TOKEN).unwrap()).unwrap().seen;
    host.rig.agent(note("opencode/session/child_update", json!({
        "rootSessionId": "ses_a", "childSessionId": "ses_k", "parentSessionId": "ses_a",
        "depth": 1, "type": "status", "status": "created" })));
    host.rig.agent(note("session/update", json!({ "sessionId": "ses_a", "update": {
        "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "completed",
        "rawOutput": { "metadata": { "sessionID": "ses_m", "status": "running" } } } })));
    assert_eq!(seen.root("ses_k").as_deref(), Some("ses_a"));
    assert_eq!(seen.root("ses_m").as_deref(), Some("ses_a"));
}

#[test]
fn the_briefing_speaks_code_mode() {
    let briefing = contract::note(Told::Nothing, false).unwrap();
    let mut host = Host::new();
    let cwd = host.rig.cwd();
    host.open(10, "ses_a", &cwd);
    let out = host.rig.host(11, "session/prompt", json!({ "sessionId": "ses_a", "prompt": [
        { "type": "text", "text": "hi" }, { "type": "text", "text": briefing } ] }));
    let sent = out.agent[0]["params"]["prompt"].to_string();
    assert!(sent.contains("tools.troupe.set_session_title"), "{sent}");
}
