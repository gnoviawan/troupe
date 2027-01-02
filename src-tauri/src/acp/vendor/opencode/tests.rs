use agent_client_protocol::v1::schema::McpServer;

use super::*;
use crate::acp::vendor::{Adapter, Setup};

/// An adapter with one open session `ses_1`.
pub(super) struct Rig {
    pub adapter: Adapter,
    pub init: Value,
    pub dir: tempfile::TempDir,
}

pub(super) fn config() -> AgentConfig {
    AgentConfig {
        config_id: Some("acp-registry:opencode".into()),
        name: "OpenCode".into(),
        command: "opencode".into(),
        args: vec!["acp".into()],
        env: HashMap::new(),
        allow_terminal: false,
    }
}

pub(super) fn init_result(version: &str) -> Value {
    json!({
        "protocolVersion": 1,
        "agentCapabilities": {
            "loadSession": true,
            "mcpCapabilities": { "http": true, "sse": false },
            "promptCapabilities": { "embeddedContext": true, "image": true },
            "sessionCapabilities": { "additionalDirectories": {}, "close": {}, "delete": {}, "fork": {}, "list": {}, "resume": {} },
            "_meta": { "opencode/child-session-updates": true }
        },
        "authMethods": [{ "id": "opencode-login", "name": "Login with opencode", "type": "terminal", "args": ["--login"] }],
        "_meta": { "steering": { "supported": true } },
        "agentInfo": { "name": "OpenCode", "version": version }
    })
}

pub(super) fn options(mode: &str) -> Value {
    json!({
        "configOptions": [
            { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "mock/m1",
              "options": [{ "value": "mock/m1", "name": "Mock / M1" }] },
            { "id": "mode", "name": "Session Mode", "category": "mode", "type": "select", "currentValue": mode,
              "options": [{ "value": "build", "name": "Build" }, { "value": "plan", "name": "Plan" }] }
        ],
        "modes": { "currentModeId": mode, "availableModes": [{ "id": "build", "name": "Build" }, { "id": "plan", "name": "Plan" }] }
    })
}

impl Rig {
    pub fn bare(launch: Launch) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_string_lossy().into_owned();
        let mut server = McpServer::Stdio(
            McpServerStdio::new("OpenCode", "opencode")
                .args(vec!["acp".to_string()])
                .env(vec![
                    EnvVariable::new("HOME", &home),
                    EnvVariable::new("USERPROFILE", &home),
                    EnvVariable::new("XDG_CONFIG_HOME", format!("{home}/.config")),
                    EnvVariable::new("XDG_DATA_HOME", format!("{home}/.local/share")),
                ]),
        );
        let headless = launch.role == Role::Headless;
        let setup = Setup::of(&config(), headless, false).unwrap().with_launch(launch);
        Self { adapter: setup.start(&mut server), init: Value::Null, dir }
    }

    pub fn with(launch: Launch) -> Self {
        let mut rig = Self::bare(launch);
        rig.host(0, "initialize", json!({ "protocolVersion": 1, "clientCapabilities": { "elicitation": { "form": {} } } }));
        rig.init = rig.reply(0, init_result("2.7.0")).host.remove(0)["result"].clone();
        let cwd = rig.cwd();
        rig.host(1, "session/new", json!({ "cwd": cwd, "mcpServers": [] }));
        let mut opened = options("build");
        opened["sessionId"] = json!("ses_1");
        rig.reply(1, opened);
        rig.update(json!({ "sessionUpdate": "available_commands_update", "availableCommands": [
            { "name": "init", "description": "" }, { "name": "review", "description": "" },
            { "name": "goal", "description": "" }, { "name": "compact", "description": "" } ] }));
        rig
    }

    /// A rig whose frames meet `stage` alone.
    pub fn only(stage: impl Stage + 'static) -> Self {
        let mut rig = Self::new();
        if let crate::acp::vendor::Side::OpenCode(side) = &mut rig.adapter.side {
            side.stages = vec![Box::new(stage)];
        }
        rig
    }

    pub fn new() -> Self {
        Self::with(Launch::default())
    }

    pub fn cwd(&self) -> String {
        let work = self.dir.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        work.to_string_lossy().into_owned()
    }

    pub fn host(&mut self, id: u64, method: &str, params: Value) -> Out {
        self.adapter.host_sent(call(json!(id), method, params))
    }

    pub fn notify(&mut self, method: &str, params: Value) -> Out {
        self.adapter.host_sent(crate::acp::vendor::note(method, params))
    }

    pub fn prompt(&mut self, id: u64, words: &str) -> Out {
        self.host(id, "session/prompt", json!({ "sessionId": "ses_1", "prompt": [{ "type": "text", "text": words }] }))
    }

    pub fn reply(&mut self, id: u64, result: Value) -> Out {
        self.adapter.agent_sent(crate::acp::vendor::reply(json!(id), result))
    }

    pub fn agent(&mut self, frame: Value) -> Out {
        self.adapter.agent_sent(frame)
    }

    pub fn update(&mut self, update: Value) -> Out {
        self.agent(crate::acp::vendor::note("session/update", json!({ "sessionId": "ses_1", "update": update })))
    }

    pub fn tick(&mut self, after: std::time::Duration) -> Out {
        self.adapter.tick(Instant::now() + after)
    }
}

#[test]
fn opencode_is_known_by_id_or_command() {
    let mut c = config();
    c.command = "x".into();
    assert!(is_opencode(&c));
    c.config_id = Some("acp-registry:opencode-v2".into());
    assert!(is_opencode(&c));
    c.config_id = Some("custom-1".into());
    assert!(!is_opencode(&c));
    c.command = r"C:\bin\opencode.exe".into();
    assert!(is_opencode(&c));
    c.args.clear();
    assert!(!is_opencode(&c));
}

#[test]
fn the_host_learns_that_the_adapter_runs() {
    let rig = Rig::new();
    assert_eq!(rig.init["agentCapabilities"]["_meta"][CAPABILITY]["version"], "2.7.0");
}

#[test]
fn opencode_1_passes_untouched() {
    let mut rig = Rig::bare(Launch::default());
    rig.host(0, "initialize", json!({ "protocolVersion": 1 }));
    let out = rig.reply(0, init_result("1.19.0"));
    assert_eq!(out.host[0]["result"], init_result("1.19.0"));
    let out = rig.prompt(2, "/review");
    assert_eq!(out.agent.len(), 1);
    assert_eq!(rig.reply(2, json!({ "stopReason": "end_turn" })).host.len(), 1);
}

#[test]
fn commands_and_skills_are_told_apart() {
    use commands::Slash;
    let mut chat = Chat::default();
    chat.learn(["review", "compact", "report"].map(String::from).to_vec());
    let of = |w: &str| chat.slash(&json!([{ "type": "text", "text": w }]));
    assert_eq!(of(" /review main"), Some(Slash::Command("review".into())));
    assert_eq!(of("/compact"), Some(Slash::Compact));
    assert_eq!(of("/report\nnow"), Some(Slash::Skill("report".into())));
    assert_eq!(of("/etc/hosts"), None);
    let hidden = json!([
        { "type": "text", "text": "ctx", "annotations": { "audience": ["assistant"] } },
        { "type": "text", "text": "/review" }
    ]);
    assert_eq!(chat.slash(&hidden), Some(Slash::Command("review".into())));
}
