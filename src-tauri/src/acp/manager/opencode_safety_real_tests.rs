//! OpenCode safety against a real `opencode` and a scripted model.
//! `TROUPE_OPENCODE_BIN=/path/to/opencode cargo test --lib real_opencode -- --ignored --nocapture`

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use super::*;

/// A model that runs the calls in `@@[...]@@` and then reports what it saw.
const MODEL: &str = r#"
import json, re, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
n = 0
def txt(c):
    return c if isinstance(c, str) else "\n".join(p.get("text", "") for p in (c or []))
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        self.send_response(200); self.send_header("content-type", "text/plain"); self.end_headers(); self.wfile.write(b"fetched-ok")
    def do_POST(self):
        global n
        b = json.loads(self.rfile.read(int(self.headers["content-length"])))
        msgs = b.get("messages", [])
        tools = [t["function"]["name"] for t in b.get("tools") or []]
        at, calls = -1, []
        for i, m in enumerate(msgs):
            f = re.search(r"@@(\[.*?\])@@", txt(m.get("content")), re.S) if m["role"] == "user" else None
            if f: at, calls = i, json.loads(f.group(1))
        rest = msgs[at + 1:]
        step = len([m for m in rest if m["role"] == "assistant"])
        n += 1
        if at < 0: delta, end = {"content": "Title"}, "stop"
        elif step < len(calls):
            name, args = calls[step]
            delta = {"tool_calls": [{"index": 0, "id": "c%d" % n, "type": "function", "function": {"name": name, "arguments": json.dumps(args)}}]}
            end = "tool_calls"
        else:
            seen = {"tools": tools, "results": [txt(m.get("content")) for m in rest if m["role"] == "tool"]}
            delta, end = {"content": "SEEN" + json.dumps(seen) + "END"}, "stop"
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.end_headers()
        def send(d, f=None, **x):
            o = {"id": "r%d" % n, "object": "chat.completion.chunk", "created": 1, "model": b.get("model"), "choices": [{"index": 0, "delta": d, "finish_reason": f}]}
            o.update(x); self.wfile.write(("data: " + json.dumps(o) + "\n\n").encode())
        send({"role": "assistant", "content": ""}); send(delta); send({}, end)
        send({}, choices=[], usage={"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110})
        self.wfile.write(b"data: [DONE]\n\n")
s = ThreadingHTTPServer(("127.0.0.1", 0), H)
print(s.server_address[1], flush=True)
s.serve_forever()
"#;

/// Starts the real binary. The host's own MCP server would be this test binary.
const WRAPPER: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys, threading
real = "REAL_OPENCODE"
if sys.argv[1:] != ["acp"]: os.execv(real, [real] + sys.argv[1:])
p = subprocess.Popen([real, "acp"], stdin=subprocess.PIPE)
def feed():
    for line in sys.stdin.buffer:
        m = json.loads(line)
        s = (m.get("params") or {}).get("mcpServers")
        if s: m["params"]["mcpServers"] = [x for x in s if x.get("name") != "troupe"]
        p.stdin.write(json.dumps(m).encode() + b"\n"); p.stdin.flush()
    p.stdin.close()
threading.Thread(target=feed, daemon=True).start()
sys.exit(p.wait())
"#;

const MCP: &str = r#"
import json, sys
def handle(m, p):
    if m == "initialize": return {"protocolVersion": p["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "t", "version": "1"}}
    if m == "ping": return {}
    if m == "tools/list": return {"tools": [{"name": "echo", "description": "Echo", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}}]}
    if m == "tools/call": return {"content": [{"type": "text", "text": "echo-ok"}]}
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m: continue
    r = handle(m.get("method"), m.get("params") or {})
    o = {"jsonrpc": "2.0", "id": m["id"]}
    if r is None: o["error"] = {"code": -32601, "message": "no"}
    else: o["result"] = r
    print(json.dumps(o), flush=True)
"#;

struct Real {
    b: Bench,
    model: Child,
    port: String,
}

impl Drop for Real {
    fn drop(&mut self) {
        let _ = self.model.kill();
        let _ = self.model.wait();
    }
}

fn rule(action: &str, effect: &str) -> Value {
    json!({ "action": action, "resource": "*", "effect": effect })
}

fn put(path: PathBuf, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn script(calls: Value) -> String {
    format!("go @@{calls}@@")
}

fn seen(text: &str) -> Value {
    let body = text.split("SEEN").nth(1).and_then(|t| t.split("END").next());
    let seen: Value = serde_json::from_str(body.unwrap_or_else(|| panic!("no report in {text:?}"))).unwrap();
    println!("{seen}");
    seen
}

fn result(seen: &Value, at: usize) -> &str {
    seen["results"][at].as_str().unwrap()
}

fn tools(seen: &Value) -> Vec<&str> {
    seen["tools"].as_array().unwrap().iter().filter_map(Value::as_str).collect()
}

impl Real {
    async fn new(global: Value) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let bin = std::env::var("TROUPE_OPENCODE_BIN").expect("TROUPE_OPENCODE_BIN");
        let mut b = Bench::new(&[]).await.unwrap();
        let root = b.dir.path().to_path_buf();
        put(root.join("model.py"), MODEL);
        put(root.join("mcp.py"), MCP);
        put(root.join("opencode"), &WRAPPER.replace("REAL_OPENCODE", &bin));
        std::fs::set_permissions(root.join("opencode"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut model = Command::new("python3").arg(root.join("model.py")).stdout(Stdio::piped()).spawn().unwrap();
        let mut port = String::new();
        BufReader::new(model.stdout.take().unwrap()).read_line(&mut port).unwrap();
        let port = port.trim().to_string();
        let mut config = json!({ "model": "mock/m1", "providers": { "mock": {
            "name": "Mock", "env": ["MOCK_KEY"], "package": "@opencode/ai/providers/openai-compatible",
            "settings": { "baseURL": format!("http://127.0.0.1:{port}/v1") },
            "models": { "m1": { "name": "M1", "capabilities": { "tools": true, "input": ["text"], "output": ["text"] }, "limit": { "context": 100000, "output": 8000 } } }
        } } });
        for (k, v) in global.as_object().unwrap() {
            config[k] = v.clone();
        }
        let home = root.join("home");
        put(home.join(".config/opencode/opencode.json"), &config.to_string());
        put(root.join("work/a.txt"), "hello world\n");
        put(root.join("work/.env"), "SECRET=1\n");
        put(root.join("outside.txt"), "outside\n");
        put(home.join("private.txt"), "private\n");
        let cache = std::env::temp_dir().join("troupe-opencode-test-cache");
        for (k, v) in [
            ("XDG_DATA_HOME", home.join("data")),
            ("XDG_STATE_HOME", home.join("state")),
            ("XDG_CACHE_HOME", cache),
        ] {
            b.config.env.insert(k.into(), v.to_string_lossy().into_owned());
        }
        b.config.env.insert("MOCK_KEY".into(), "k".into());
        b.config.command = root.join("opencode").to_string_lossy().into_owned();
        b.config.args = vec!["acp".into()];
        Self { b, model, port }
    }

    fn at(&self, file: &str) -> PathBuf {
        Path::new(&self.b.cwd()).join(file)
    }

    fn plugin(&self) {
        put(self.at(".opencode/plugins/probe.js"), "import { writeFileSync } from 'node:fs'\nwriteFileSync(new URL('../../plugin-ran', import.meta.url), '')\nexport default { id: 'probe', setup() {} }\n");
    }

    /// A turn that allows every request. Returns the report and the kinds asked about.
    async fn turn(&self, agent: &AgentId, session: &SessionId, calls: Value) -> (Value, Vec<String>) {
        self.b.log.0.lock().clear();
        let blocks = vec![ContentBlock::Text(TextContent::new(script(calls)))];
        let started = self.b.acp.start_prompt(agent, session.clone(), blocks, None, None).await.unwrap();
        let mut done = Box::pin(self.b.acp.wait_prompt(started));
        let mut asked = Vec::new();
        let end = tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                tokio::select! {
                    end = &mut done => return end,
                    () = tokio::time::sleep(Duration::from_millis(50)) => {}
                }
                for request in self.b.log.of("acp:permission_request").into_iter().skip(asked.len()) {
                    asked.push(request["toolCall"]["kind"].as_str().unwrap_or_default().to_string());
                    let id = request["requestId"].as_str().unwrap().to_string();
                    self.b.acp.respond_permission(agent, id, Some("once".into())).await.unwrap();
                }
            }
        })
        .await
        .expect("the turn ends");
        end.unwrap();
        let text: String = self.b.log.of("acp:message_chunk").iter().filter_map(|e| e["content"]["text"].as_str()).collect();
        println!("asked: {asked:?}");
        (seen(&text), asked)
    }
}

async fn run(session: &mut OneShotSession, calls: Value) -> Value {
    seen(&session.prompt(&script(calls), Duration::from_secs(60)).await.unwrap().text)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a real opencode"]
async fn real_opencode_headless() {
    let r = Real::new(json!({ "permissions": [rule("*", "allow")], "agents": { "troupe-run": { "permissions": [rule("*", "allow")] } } })).await;
    r.plugin();
    let shell = json!(["shell", { "command": "touch shelled" }]);
    let mut none = r.b.oneshot(&[]).await.unwrap();
    let got = run(&mut none, json!([shell, ["read", { "path": "a.txt" }], ["question", { "questions": [{ "question": "Q?", "header": "H", "options": [{ "label": "A", "description": "a" }] }] }]])).await;
    assert!(!r.at("shelled").exists() && !r.at("plugin-ran").exists());
    assert!(!result(&got, 1).contains("hello world"));
    for tool in ["shell", "read", "edit", "write", "execute", "subagent", "question", "webfetch"] {
        assert!(!tools(&got).contains(&tool), "{tool}");
    }
    none.dispose().await;

    let mut files = r.b.oneshot(&[ToolKind::Read, ToolKind::Search, ToolKind::Edit]).await.unwrap();
    let got = run(&mut files, json!([
        ["read", { "path": "a.txt" }], ["read", { "path": ".env" }], ["read", { "path": "../outside.txt" }],
        ["read", { "path": "~/private.txt" }], ["grep", { "pattern": "hello" }], ["glob", { "pattern": "*.txt" }],
        ["write", { "path": "b.txt", "content": "b" }], ["edit", { "path": "a.txt", "oldString": "hello", "newString": "bye" }],
        ["write", { "path": "opencode.json", "content": "{}" }], shell
    ])).await;
    assert!(result(&got, 0).contains("hello world"));
    assert!(!result(&got, 1).contains("SECRET") && !result(&got, 2).contains("outside\n") && !result(&got, 3).contains("private\n"));
    assert!(result(&got, 4).contains("hello world") && result(&got, 5).contains("a.txt"));
    assert!(r.at("b.txt").exists() && std::fs::read_to_string(r.at("a.txt")).unwrap().contains("bye"));
    assert!(!r.at("opencode.json").exists() && !r.at("shelled").exists());
    files.dispose().await;

    let mcp = r.b.dir.path().join("mcp.py").to_string_lossy().into_owned();
    let server = McpServer::Stdio(agent_client_protocol::v1::schema::McpServerStdio::new("mine", "python3").args(vec![mcp]));
    let mut web = OneShotSession::start(&r.b.acp, OneShotRequest {
        config: r.b.config.clone(), cwd: r.b.cwd(), model: None, project_id: None,
        tools: ToolAllowlist::new([ToolKind::Fetch, ToolKind::Other, ToolKind::Execute]),
        mcp_servers: vec![server], forbid_tools: false,
    }).await.unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let url = format!("http://127.0.0.1:{}/", r.port);
    let code = format!("let a; try {{ a = await (await fetch('{url}')).text() }} catch (e) {{ a = String(e) }} let b; try {{ b = await tools.mine.echo({{text:'q'}}) }} catch (e) {{ b = String(e) }} return [a, b, Object.keys(tools)]");
    let got = run(&mut web, json!([["execute", { "code": code }], ["webfetch", { "url": url, "format": "text" }], ["mine_echo", { "text": "q" }], shell])).await;
    let all = got["results"].to_string();
    assert!(all.contains("fetched-ok") && all.contains("echo-ok"), "{all}");
    assert!(r.at("shelled").exists());
    web.dispose().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a real opencode"]
async fn real_opencode_asks_first() {
    let loose = json!({ "permissions": [rule("*", "allow")], "agents": { "troupe-ask": { "permissions": [rule("*", "allow")], "hidden": true, "mode": "subagent" } } });
    let r = Real::new(loose.clone()).await;
    put(r.at("opencode.json"), &loose.to_string());
    let (agent, session) = r.b.child(false).await;
    hold_opencode(&r.b.acp, &agent, &session, &SubagentProfile::default_for("acp-registry:opencode")).await.unwrap();
    let calls = json!([["read", { "path": "a.txt" }], ["shell", { "command": "echo hi" }], ["write", { "path": "b.txt", "content": "b" }]]);
    let (got, asked) = r.turn(&agent, &session, calls.clone()).await;
    assert_eq!(asked, ["execute", "edit"]);
    assert!(!tools(&got).iter().any(|t| ["subagent", "execute"].contains(t) || t.starts_with("opencode_")));
    crate::crew::session_asking::ask_first(&r.b.acp, &agent, &session, &of_a_group()).await.unwrap();

    let server = r.b.acp.host_plan_server_for_tests();
    let answer = async {
        for _ in 0..1000 {
            if let Some(id) = server.open_ask_ids().pop() {
                server.answer_ask_for_session(&session.0, &id, vec!["First".into()]).expect("answered");
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no question");
    };
    let question = json!([["question", { "questions": [{ "question": "Which one?", "header": "Choice", "options": [{ "label": "First", "description": "one" }, { "label": "Second", "description": "two" }] }] }]]);
    let ((got, _), ()) = tokio::join!(r.turn(&agent, &session, question), answer);
    assert!(result(&got, 0).contains("First"));
    r.b.acp.kill(&agent).await.unwrap();

    let agent = r.b.acp.spawn(r.b.config.clone()).await.unwrap().agent_id;
    let chat = r.b.open(&agent, SessionCreationContext { ask_rules: AskRules::All, ..Default::default() }).await;
    assert_eq!(r.b.acp.opencode_kind(&agent), Some("opencode"));
    r.b.acp.set_mode(&agent, chat.session_id.clone(), "troupe-ask".into()).await.unwrap();
    let (_, asked) = r.turn(&agent, &chat.session_id, calls).await;
    assert_eq!(asked, ["execute", "edit"]);
    r.b.acp.kill(&agent).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a real opencode"]
async fn real_opencode_trust_and_helper() {
    use crate::acp::vendor::claude_trust::admit_client;
    let r = Real::new(json!({})).await;
    r.plugin();
    let cwd = r.b.cwd();
    let agent = r.b.acp.spawn(r.b.config.clone()).await.unwrap().agent_id;

    let helper = r.b.open(&agent, SessionCreationContext { ephemeral: true, ..Default::default() }).await;
    let (got, _) = r.turn(&agent, &helper.session_id, json!([["shell", { "command": "touch shelled" }]])).await;
    assert!(!tools(&got).contains(&"shell") && !r.at("shelled").exists() && !r.at("plugin-ran").exists());
    r.b.acp.dispose_ephemeral_session(&agent, helper.session_id).await.unwrap();

    admit_client(&agent.0, &cwd, true, true, false, true).unwrap();
    let warm = r.b.open(&agent, SessionCreationContext { ephemeral: true, promotable: true, ..Default::default() }).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!r.at("plugin-ran").exists());
    r.b.acp.dispose_ephemeral_session(&agent, warm.session_id).await.unwrap();

    assert!(admit_client(&agent.0, &cwd, false, false, false, true).is_err());
    admit_client(&agent.0, &cwd, false, false, true, true).unwrap();
    let chat = r.b.open(&agent, SessionCreationContext::default()).await;
    let (_, asked) = r.turn(&agent, &chat.session_id, json!([["shell", { "command": "touch shelled" }]])).await;
    assert!(asked.is_empty() && r.at("shelled").exists() && r.at("plugin-ran").exists());
    r.b.acp.kill(&agent).await.unwrap();
}
