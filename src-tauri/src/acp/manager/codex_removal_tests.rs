use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::*;
use crate::acp::codex_agent::{CodexAgentService, CodexSignInCheck, CountingLogins};
use crate::acp::config::AgentConfig;
use crate::acp::manager::real_loop_tests::{find_python, SKIP_ENV, TIMEOUT_TEST_LOCK};
use crate::acp::SpawnScope;

/// A mock Codex agent. `MOCK_HOLD` holds `initialize` while that file exists.
/// `session/new` reports a logout over `auth/status_update`.
const MOCK: &str = r#"
import json, os, sys, time

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def status(state):
    send({"jsonrpc": "2.0", "method": "auth/status_update", "params": {"state": state}})

for line in sys.stdin:
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        hold = os.environ.get("MOCK_HOLD")
        if hold:
            open(hold + ".seen", "w").close()
            while os.path.exists(hold):
                time.sleep(0.02)
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1,
            "agentCapabilities": {"auth": {"logout": {}}},
            "authMethods": [{"id": "chat-gpt", "name": "ChatGPT"}]}})
        status("authenticated")
    elif method == "session/new":
        status("unauthenticated")
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "mock-1"}})
    elif rid is not None:
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
"#;

struct Host {
    dir: tempfile::TempDir,
    acp: Arc<AcpManager>,
    probe: Arc<CountingLogins>,
    work: String,
    python: &'static str,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

impl Host {
    async fn start() -> Option<Self> {
        let Some(python) = find_python() else {
            assert_eq!(
                std::env::var(SKIP_ENV).as_deref(),
                Ok("1"),
                "python3 is missing"
            );
            return None;
        };
        let serial = TIMEOUT_TEST_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("mock.py"), MOCK).unwrap();
        let (codex, probe) =
            CodexAgentService::with_counted_logins_for_test(&dir.path().join("state"));
        let work = codex.insert_profile("Work").unwrap().id;
        codex
            .set_project_account("p1", Some(&work), None, CodexSignInCheck::Skip)
            .await
            .unwrap();
        let acp = Arc::new(AcpManager::with_host_agents(
            vec![],
            Arc::new(crate::acp::ClaudeAgentService::without_host_state()),
            Arc::new(codex),
        ));
        Some(Self {
            dir,
            acp,
            probe,
            work,
            python,
            _serial: serial,
        })
    }

    fn config(&self, env: HashMap<String, String>) -> AgentConfig {
        AgentConfig {
            config_id: Some(CODEX_ACP_CONFIG_ID.to_string()),
            name: "Codex".into(),
            command: self.python.to_string(),
            args: vec![
                "-u".into(),
                self.dir.path().join("mock.py").to_string_lossy().into(),
            ],
            env,
            allow_terminal: false,
        }
    }

    async fn listed(&self) -> Option<bool> {
        let snapshot = self.acp.codex_agent().accounts_snapshot().await.unwrap();
        snapshot
            .profiles
            .iter()
            .find(|row| row.id == self.work)
            .unwrap()
            .signed_in
    }
}

fn scope(project: &str) -> SpawnScope {
    SpawnScope {
        project_id: Some(project.to_string()),
        ..SpawnScope::default()
    }
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
async fn removal_stops_the_accounts_agents_before_the_logout() {
    let Some(host) = Host::start().await else {
        return;
    };
    let spawn = |project| {
        host.acp
            .spawn_with_command_id(host.config(HashMap::new()), None, scope(project))
    };
    let on_work = spawn("p1").await.unwrap().agent_id;
    let other = spawn("p2").await.unwrap().agent_id;
    let sign_in = host
        .acp
        .spawn_codex_sign_in(host.config(HashMap::new()), &host.work, None)
        .await
        .unwrap()
        .agent_id;

    let stopped_first = Arc::new(AtomicBool::new(false));
    {
        let (acp, seen) = (Arc::downgrade(&host.acp), stopped_first.clone());
        let (on_work, sign_in) = (on_work.clone(), sign_in.clone());
        host.probe.on_logout(move || {
            let live = acp.upgrade().unwrap().list_agents();
            seen.store(
                !live.contains(&on_work) && !live.contains(&sign_in),
                Ordering::SeqCst,
            );
        });
    }
    let removed = host.acp.remove_codex_account(&host.work).await.unwrap();
    assert_eq!(removed.moved_project_ids, vec!["p1".to_string()]);
    assert!(stopped_first.load(Ordering::SeqCst));
    assert_eq!(host.acp.list_agents(), vec![other]);
    host.acp.kill_all().await;
}

#[tokio::test]
async fn an_agent_that_starts_during_a_removal_does_not_survive_it() {
    let Some(host) = Host::start().await else {
        return;
    };
    let hold = host.dir.path().join("hold");
    std::fs::write(&hold, "").unwrap();
    let env = HashMap::from([("MOCK_HOLD".to_string(), hold.to_string_lossy().to_string())]);
    let starting = {
        let (acp, config) = (host.acp.clone(), host.config(env));
        tokio::spawn(async move { acp.spawn_with_command_id(config, None, scope("p1")).await })
    };
    let seen = host.dir.path().join("hold.seen");
    until("the held spawn", || seen.exists()).await;
    host.acp.remove_codex_account(&host.work).await.unwrap();
    std::fs::remove_file(&hold).unwrap();
    let error = starting.await.unwrap().unwrap_err();
    assert_eq!(error, REMOVED_WHILE_STARTING);
    assert!(host.acp.list_agents().is_empty());
}

#[tokio::test]
async fn sign_in_logout_and_status_updates_refresh_the_cached_login() {
    let Some(host) = Host::start().await else {
        return;
    };
    let agent = host
        .acp
        .spawn_with_command_id(host.config(HashMap::new()), None, scope("p1"))
        .await
        .unwrap()
        .agent_id;
    assert_eq!(host.listed().await, Some(true));

    host.probe.set(false);
    host.acp.logout(&agent).await.unwrap();
    assert_eq!(host.listed().await, Some(false));

    host.probe.set(true);
    host.acp
        .authenticate(&agent, "chat-gpt".into(), None)
        .await
        .unwrap();
    assert_eq!(host.listed().await, Some(true));

    host.probe.set(false);
    assert_eq!(host.listed().await, Some(true), "still cached");
    let cwd = host.dir.path().to_string_lossy().to_string();
    host.acp.new_session(&agent, cwd, vec![]).await.unwrap();
    let mut seen = Some(true);
    for _ in 0..500 {
        seen = host.listed().await;
        if seen == Some(false) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        seen,
        Some(false),
        "auth/status_update dropped the cached login"
    );
    host.acp.kill_all().await;
}
