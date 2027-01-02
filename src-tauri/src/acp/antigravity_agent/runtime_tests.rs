use super::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

/// Record `command` as the installed Antigravity agent under `root`.
pub(crate) fn install(root: &Path, command: &Path, list: &[&str]) {
    std::fs::create_dir_all(root).unwrap();
    let manifest = serde_json::json!({
        "schemaVersion": 1,
        "agents": {"antigravity-acp": {
            "agentId": "antigravity-acp", "version": "1.6.2",
            "command": command, "args": list,
        }},
    });
    std::fs::write(root.join("installed.json"), manifest.to_string()).unwrap();
}

/// A stand-in for the Antigravity CLI. Files next to it steer it:
/// `status` (in, out, offline) answers `login --status`. `calls` lists each
/// run. The code `good` signs in.
#[cfg(unix)]
const FAKE: &str = r####"
import json, os, sys, time
here = os.path.dirname(os.path.abspath(__file__))
argv = sys.argv[1:]
def path(name): return os.path.join(here, name)
def read(name, default=''):
    return open(path(name)).read().strip() if os.path.exists(path(name)) else default
with open(path('calls'), 'a') as f: f.write(' '.join(argv) + '\n')
home = argv[argv.index('--gemini-dir') + 1] if '--gemini-dir' in argv else None
def sign_in():
    if home:
        assert os.environ.get('AGY_CLI_FORCE_FILE_TOKEN_STORAGE') == '1'
        assert 'AGY_ADC_AUTH' not in os.environ
        d = os.path.join(home, 'antigravity-cli'); os.makedirs(d, exist_ok=True)
        open(os.path.join(d, 'antigravity-oauth-token'), 'w').write('token')
    else:
        open(path('status'), 'w').write('in')
if argv[:2] == ['login', '--status']:
    s = read('status', 'out')
    if s == 'in': print('Logged in as a@example.com.'); sys.exit(0)
    sys.stderr.write("Error: not signed in; run 'agy login' to sign in\n" if s == 'out' else 'Error: could not verify saved credentials: dial tcp\n')
    sys.exit(1)
if argv[:2] == ['usage', '--json']:
    print(json.dumps({"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": [{"name": "Gemini Models", "buckets": [{"id": "w", "name": "Weekly Limit Remaining", "window": "weekly", "remaining_fraction": 0.75}]}]}}}))
    sys.exit(0)
if '--login' in argv:
    if read('nolink'): sys.exit(1)
    print('Open this link in a browser to log in with Google:\n\n  https://accounts.google.com/o/oauth2/auth?state=x\n\nThen paste the authorization code:', flush=True)
    code = sys.stdin.readline().strip()
    if code == 'good':
        sign_in(); print('Logged in.'); sys.exit(0)
    print("couldn't log in: token exchange failed"); sys.exit(1)
def send(o): sys.stdout.write(json.dumps(o) + '\n'); sys.stdout.flush()
def update(u): send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": u}})
for line in sys.stdin:
    m = json.loads(line); method, rid = m.get('method'), m.get('id')
    if rid is None: continue
    with open(path('calls'), 'a') as f: f.write('rpc ' + method + '\n')
    result = {}
    if method == 'initialize':
        result = {"protocolVersion": 1, "agentCapabilities": {"auth": {"logout": {}}}, "authMethods": [{"id": "oauth-personal", "name": "Log in with Google"}]}
    elif method == 'authenticate':
        if read('hang'): continue
        sign_in()
    elif method == 'session/new':
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "s1"}})
        update({"sessionUpdate": "available_commands_update", "availableCommands": [{"name": "usage", "description": "u"}]})
        continue
    elif method == 'session/prompt':
        update({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "### Session\n- Total tokens: 0\n\n### Quota\n- **Gemini Models**\n  - Weekly Limit Remaining: 60%"}})
        result = {"stopReason": "end_turn"}
    send({"jsonrpc": "2.0", "id": rid, "result": result})
 "####;

/// Install the fake CLI for a service made by `with_runtime_for_test(state)`.
/// `None` when there is no python.
#[cfg(unix)]
pub(crate) fn fake_cli(state: &Path) -> Option<AgentConfig> {
    use std::io::Write as _;
    let python = crate::acp::manager::real_loop_tests::find_python()?;
    let root = state.join("install");
    std::fs::create_dir_all(&root).unwrap();
    let script = root.join("agy");
    // A child writes the file, so no fork of this process holds it open.
    let mut writer = std::process::Command::new("/bin/sh")
        .args(["-c", "cat > \"$0\" && chmod +x \"$0\""])
        .arg(&script)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let body = format!("#!/usr/bin/env {python}\n{FAKE}");
    writer
        .stdin
        .take()
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();
    assert!(writer.wait().unwrap().success());
    install(&root, &script, &["acp", "--process-per-session"]);
    Some(cli_config(
        script.to_string_lossy().into_owned(),
        args(&["acp", "--process-per-session"]),
    ))
}

#[cfg(unix)]
pub(crate) fn steer(state: &Path, name: &str, value: &str) {
    std::fs::write(state.join("install").join(name), value).unwrap();
}

#[cfg(unix)]
pub(crate) fn calls(state: &Path) -> String {
    std::fs::read_to_string(state.join("install").join("calls")).unwrap_or_default()
}

#[test]
fn the_home_replaces_every_flag_that_moves_state() {
    let given = args(&[
        "acp",
        "--gemini_dir=other",
        "-gemini-dir",
        "x",
        "--app-data-dir",
        "/elsewhere",
        "--process-per-session",
    ]);
    assert_eq!(
        with_gemini_dir(&given, "/home/a"),
        args(&["acp", "--process-per-session", "--gemini-dir", "/home/a"])
    );
}

#[test]
fn the_installed_agent_wins_over_a_seen_one_and_a_detected_cli() {
    let root = tempfile::tempdir().unwrap();
    let runtime = Runtime::new(root.path().to_path_buf(), || {
        Some(PathBuf::from("/bin/agy"))
    });
    let found = runtime.find().unwrap();
    assert_eq!(found.command, "/bin/agy");
    assert!(crate::acp::antigravity_cli::is_cli_launch(&found));

    let mut seen = cli_config("/seen".to_string(), args(&["acp"]));
    seen.env.insert("SECRET".to_string(), "x".to_string());
    runtime.note(&seen);
    let found = runtime.find().unwrap();
    assert_eq!(found.command, "/seen");
    assert!(found.env.is_empty());

    let binary = root.path().join("antigravity");
    std::fs::write(&binary, "").unwrap();
    install(root.path(), &binary, &["acp"]);
    assert_eq!(runtime.find().unwrap().command, binary.to_string_lossy());
}

#[tokio::test]
async fn a_missing_agent_is_named_and_a_given_config_is_kept() {
    let root = tempfile::tempdir().unwrap();
    let service = AntigravityAgentService::with_runtime_for_test(root.path());
    let error = service.agent_config(None).await.unwrap_err();
    assert!(error.starts_with("The Antigravity agent is not installed"));
    let given = cli_config("given".to_string(), args(&["acp"]));
    assert_eq!(
        service.agent_config(Some(given)).await.unwrap().command,
        "given"
    );
}

#[test]
fn the_login_command_keeps_the_home_and_drops_credentials() {
    let mut config = cli_config(
        "agy".to_string(),
        args(&["acp", "--process-per-session", "--gemini-dir", "/h"]),
    );
    config
        .env
        .insert("AGY_ADC_AUTH".to_string(), "1".to_string());
    let command = login_command(&config, false);
    let given: Vec<_> = command.get_args().collect();
    assert_eq!(given, ["acp", "--gemini-dir", "/h", "--login"]);
    let removed = command
        .get_envs()
        .any(|(name, value)| name == "AGY_ADC_AUTH" && value.is_none());
    assert!(removed);
}

#[test]
fn a_cli_command_gets_no_server_secret() {
    let mut config = cli_config("agy".to_string(), args(&["acp"]));
    config
        .env
        .insert("TROUPE_WEB_AUTH_TOKEN".to_string(), "secret".to_string());
    let command = cli_command(&config, &["usage"]);
    assert!(command
        .get_envs()
        .any(|(name, value)| name == "TROUPE_WEB_AUTH_TOKEN" && value.is_none()));
}
