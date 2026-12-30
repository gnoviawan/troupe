//! Windows: a worker that broke away from the agent's kill-on-close job and
//! still holds the agent's stderr must not keep the driver thread alive.
//! tokio reads Windows pipes on the driver runtime's blocking pool, and that
//! read only returns when the last writer closes the pipe.

use super::*;
use crate::process_util::test_support::{is_alive, read_pid_file, KillOnFail};

/// Starts a worker outside the agent's job that inherits the agent's stderr
/// and outlives the agent, writes its pid to `argv[1]`, then answers
/// `initialize`.
const BREAKAWAY_AGENT: &str = r#"
import json, subprocess, sys

CREATE_BREAKAWAY_FROM_JOB = 0x01000000
CREATE_NO_WINDOW = 0x08000000
worker = subprocess.Popen(
    [sys.executable, "-c", "import time; time.sleep(60)"],
    stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=sys.stderr,
    creationflags=CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW)
with open(sys.argv[1], "w") as pid_file:
    pid_file.write(str(worker.pid))
for line in sys.stdin:
    msg = json.loads(line)
    if msg.get("method") == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": {
            "protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}}) + "\n")
        sys.stdout.flush()
"#;

/// Below the 5 s join bound `kill` gives up at.
const KILL_BOUND: Duration = Duration::from_secs(4);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_worker_holding_stderr_outside_the_job_does_not_hold_the_driver_thread() {
    let Some(python) = find_python() else {
        if std::env::var(SKIP_ENV).as_deref() == Ok("1") {
            eprintln!("SKIP breakaway worker test: no python interpreter");
            return;
        }
        panic!("this test needs `python` on PATH; set {SKIP_ENV}=1 to skip it");
    };
    let dir = std::env::temp_dir().join(format!("termul-breakaway-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("agent.py");
    let pid_file = dir.join("worker.pid");
    std::fs::write(&script, BREAKAWAY_AGENT).unwrap();
    let acp = Arc::new(AcpManager::new(Vec::new()));
    let spawned = acp
        .spawn(AgentConfig {
            config_id: None,
            name: "breakaway-agent".to_string(),
            command: python.to_string(),
            args: vec![
                "-u".to_string(),
                script.to_string_lossy().to_string(),
                pid_file.to_string_lossy().to_string(),
            ],
            env: std::collections::HashMap::new(),
            allow_terminal: false,
        })
        .await
        .expect("agent initializes");
    let worker = read_pid_file(&pid_file);
    let _cleanup = KillOnFail(worker);

    let started = std::time::Instant::now();
    acp.kill(&spawned.agent_id).await.expect("kill the agent");
    let took = started.elapsed();

    assert!(
        is_alive(worker),
        "the worker did not survive the agent's job, so this test proves nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        took < KILL_BOUND,
        "kill took {took:?}: the driver thread waited on the worker's open stderr"
    );
}
