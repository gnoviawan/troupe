use super::*;
use crate::acp::host_mcp::contract::{contract as host_contract, note, Told};

const DEFINES: &str = "[mcp_servers.troupe]\ncommand = \"troupe\"\nargs = [\"mcp\"]\n";

struct Dirs {
    dir: tempfile::TempDir,
}

impl Dirs {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("home")).unwrap();
        std::fs::create_dir_all(dir.path().join("work/.codex")).unwrap();
        Self { dir }
    }
    fn configs(&self) -> Configs {
        Configs {
            home: Some(self.dir.path().join("home")),
            ..Configs::default()
        }
    }
    fn home(&self, body: &str) {
        std::fs::write(self.dir.path().join("home/config.toml"), body).unwrap();
    }
    fn project(&self, body: &str) {
        std::fs::write(self.dir.path().join("work/.codex/config.toml"), body).unwrap();
    }
    fn request(&self) -> Value {
        json!({ "cwd": self.dir.path().join("work"), "mcpServers": [host()] })
    }
}

fn host() -> Value {
    json!({ "name": "troupe", "command": "/bin/troupe",
        "args": [crate::acp::host_mcp::CHILD_ARG], "env": [] })
}

fn aliased() -> Names {
    let dirs = Dirs::new();
    dirs.home(DEFINES);
    dirs.configs().open(&mut dirs.request())
}

fn name_after(configs: &Configs, mut request: Value) -> String {
    configs.open(&mut request);
    request["mcpServers"][0]["name"].as_str().unwrap().into()
}

#[test]
fn a_free_name_stays() {
    let dirs = Dirs::new();
    assert_eq!(name_after(&dirs.configs(), dirs.request()), "troupe");
    dirs.home("[mcp_servers.troupe-app]\ncommand = \"x\"\n# [mcp_servers.troupe]\n");
    assert_eq!(name_after(&dirs.configs(), dirs.request()), "troupe");
    dirs.home("not toml [");
    assert_eq!(name_after(&dirs.configs(), dirs.request()), "troupe");
}

#[test]
fn every_spelling_of_the_conflict_counts() {
    let dirs = Dirs::new();
    for body in [
        DEFINES,
        "[mcp_servers.\"troupe\"]\nurl = \"http://x\"\n",
        "[mcp_servers]\ntroupe = { command = \"x\" }\n",
        "mcp_servers.troupe.command = \"x\"\n",
        "mcp_servers = { a = { command = \"x\" }, 'troupe'.command = \"y\" }\r\n",
        "model = \"m\" # [x]\r\n[ mcp_servers . troupe.env ] # c\r\nA = \"1\"\r\n",
    ] {
        dirs.home(body);
        assert_eq!(name_after(&dirs.configs(), dirs.request()), ALIAS, "{body}");
    }
    dirs.home("");
    dirs.project(DEFINES);
    assert_eq!(name_after(&dirs.configs(), dirs.request()), ALIAS);
}

#[test]
fn mentions_outside_the_table_do_not_count() {
    let dirs = Dirs::new();
    for body in [
        "developer_instructions = \"\"\"\n[mcp_servers.troupe]\n\\\"\"\"\n\"\"\"\n",
        "developer_instructions = '''\n[mcp_servers.troupe]\n'''\n",
        "list = [\n  [\"mcp_servers\"], # ]\n  { a = \"[\" },\n]\n[other.mcp_servers.troupe]\n",
        "[profiles.p.mcp_servers.troupe]\ncommand = \"x\"\n",
        "x = { mcp_servers = { troupe = {} } }\n[[skills.config]]\nname = \"troupe\"\n",
        "{ = [ \"\n[[\n= ,\n}\n\"unterminated\\",
    ] {
        dirs.home(body);
        assert_eq!(
            name_after(&dirs.configs(), dirs.request()),
            "troupe",
            "{body}"
        );
    }
}

#[test]
fn a_folder_inside_a_repository_inherits_the_conflict() {
    let dirs = Dirs::new();
    dirs.project(DEFINES);
    let inner = dirs.dir.path().join("work/inner");
    std::fs::create_dir(&inner).unwrap();
    let request = json!({ "cwd": inner, "mcpServers": [host()] });
    // A repository of its own keeps out whatever lies above the temp folder.
    std::fs::create_dir(inner.join(".git")).unwrap();
    assert_eq!(name_after(&dirs.configs(), request.clone()), "troupe");
    std::fs::remove_dir(inner.join(".git")).unwrap();
    std::fs::create_dir(dirs.dir.path().join("work/.git")).unwrap();
    assert_eq!(name_after(&dirs.configs(), request), ALIAS);
}

#[test]
fn the_launch_config_counts_too() {
    let dirs = Dirs::new();
    let mut configs = dirs.configs();
    configs.defined = vec!["troupe".into(), ALIAS.into()];
    assert_eq!(name_after(&configs, dirs.request()), "troupe_host_2");
    configs.unfiltered = true;
    assert_eq!(name_after(&configs, dirs.request()), "troupe");
}

#[test]
fn only_the_hosts_server_is_renamed() {
    let dirs = Dirs::new();
    dirs.home(DEFINES);
    let request = json!({ "cwd": dirs.dir.path().join("work"),
        "mcpServers": [{ "name": "troupe", "command": "/bin/other", "args": [], "env": [] }] });
    assert_eq!(name_after(&dirs.configs(), request), "troupe");
}

#[test]
fn the_agent_is_told_the_alias_and_history_reads_back() {
    let dirs = Dirs::new();
    dirs.home(DEFINES);
    let mut request = dirs.request();
    request["systemPrompt"] =
        json!({ "mode": "append", "content": [{ "type": "text", "text": host_contract(true) }] });
    let names = dirs.configs().open(&mut request);
    let system = request["systemPrompt"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(system.contains("named `troupe_host`"));

    let said = format!(
        "look (Use the browser tool from the troupe MCP server){}",
        note(Told::Nothing, false).unwrap()
    );
    let mut prompt = json!({ "prompt": [{ "type": "text", "text": said }] });
    names.outgoing(&mut prompt, "prompt");
    let sent = prompt["prompt"][0]["text"].as_str().unwrap();
    assert!(sent.contains("from the troupe_host MCP server)"));
    assert!(sent.contains("named `troupe_host`"));

    let mut replay = json!({ "content": { "type": "text", "text": sent } });
    Names::default().replayed(&mut replay);
    assert_eq!(replay["content"]["text"], said);
}

fn mcp(server: &str, title: &str) -> Value {
    json!({ "toolCallId": "c1", "title": title,
        "rawInput": { "server": server, "tool": "plan", "arguments": { "server": "troupe_host" } } })
}

#[test]
fn calls_of_the_alias_read_as_the_hosts() {
    let names = aliased();
    let mut call = mcp(ALIAS, "troupe_host: plan");
    names.call(&mut call, true);
    assert_eq!(call, mcp("troupe", "troupe: plan"));

    let mut old = mcp(ALIAS, "mcp.troupe_host.plan");
    Names::default().call(&mut old, true);
    assert_eq!(old, mcp("troupe", "mcp.troupe.plan"));

    let mut failed = json!({ "toolCallId": "c1", "rawOutput": { "result": null,
        "error": { "message": "tool call error: tool call failed for `troupe_host/plan`" } } });
    names.call(&mut failed, true);
    assert_eq!(
        failed["rawOutput"]["error"]["message"],
        "tool call error: tool call failed for `troupe/plan`"
    );
}

#[test]
fn the_users_server_is_told_apart_only_beside_the_alias() {
    let mut call = mcp("troupe", "troupe: plan");
    Names::default().call(&mut call, true);
    assert_eq!(call, mcp("troupe", "troupe: plan"));
    aliased().call(&mut call, true);
    assert_eq!(call, mcp(USERS, "troupe-config: plan"));
}

#[test]
fn a_users_server_with_the_alias_name_is_left_alone() {
    let dirs = Dirs::new();
    dirs.home("[mcp_servers.troupe_host]\ncommand = \"x\"\n");
    let names = dirs.configs().open(&mut dirs.request());
    let mut call = mcp(ALIAS, "troupe_host: plan");
    names.call(&mut call, true);
    assert_eq!(call, mcp(ALIAS, "troupe_host: plan"));
}

#[test]
fn other_reports_name_the_host_too() {
    let names = aliased();
    let content =
        |t: &str| json!([{ "type": "content", "content": { "type": "text", "text": t } }]);
    let mut startup = json!({ "toolCallId": "mcp_startup.troupe_host.1",
        "title": "mcp__troupe_host__startup",
        "content": content("MCP server `troupe_host` failed to start: boom") });
    names.call(&mut startup, false);
    assert_eq!(startup["title"], "mcp__troupe__startup");
    assert_eq!(
        startup["content"],
        content("MCP server `troupe` failed to start: boom")
    );

    let mut review = json!({ "toolCallId": "guardian_assessment:1",
        "rawInput": { "action": { "type": "mcpToolCall", "server": ALIAS } },
        "content": content("Status: In progress\nAction: MCP plan on troupe_host") });
    names.call(&mut review, false);
    assert_eq!(review["rawInput"]["action"]["server"], "troupe");
    assert_eq!(
        review["content"],
        content("Status: In progress\nAction: MCP plan on troupe")
    );

    let mut asked = json!({ "toolCallId": "e1", "rawInput": { "serverName": ALIAS } });
    names.call(&mut asked, true);
    assert_eq!(asked["rawInput"]["serverName"], "troupe");

    let mut listing = json!({ "content": { "type": "text",
        "text": "**MCP servers:** 2 (2 connected)\n\n- `troupe`: 3 tools\n- `troupe_host`: 9 tools" } });
    names.listing(&mut listing);
    assert_eq!(
        listing["content"]["text"],
        "**MCP servers:** 2 (2 connected)\n\n- `troupe-config`: 3 tools\n- `troupe`: 9 tools"
    );
}
