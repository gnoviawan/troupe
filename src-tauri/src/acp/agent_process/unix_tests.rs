//! Unix transport tests for [`TreeKillAgent`].
//!
//! The regression test polls the transport the way an optimized build does
//! (see [`super::relinked_waker`]): an idle agent must leave the transport
//! parked (#1391).

use std::path::PathBuf;
use std::time::Duration;

use agent_client_protocol::schema::v1::{McpServer, McpServerStdio};
use agent_client_protocol::{Agent, Client, ConnectionTo, LineDirection};

use super::TreeKillAgent;

/// An agent that prints one startup line to stderr, then idles with its
/// stdio open. The line wakes the transport once; nothing follows.
fn idle_agent() -> TreeKillAgent {
    TreeKillAgent::new(McpServer::Stdio(
        McpServerStdio::new("idle-agent", PathBuf::from("sh")).args(vec![
            "-c".to_string(),
            "echo ready >&2; exec cat".to_string(),
        ]),
    ))
}

#[tokio::test]
async fn idle_transport_stays_parked_under_a_relinked_waker() {
    super::relinked_waker::assert_idle_transport_stays_parked(idle_agent()).await;
}

const PID_PREFIX: &str = "CHILD_PID=";
const PID_TIMEOUT: Duration = Duration::from_secs(30);
const EXIT_TIMEOUT: Duration = Duration::from_secs(10);

/// A launcher that starts a long-lived `sleep` grandchild (a stand-in for a
/// wrapper's self-spawned worker), prints its pid to stderr, then runs `tail`.
fn launcher_agent(tail: &str) -> (TreeKillAgent, tokio::sync::mpsc::UnboundedReceiver<u32>) {
    let script = format!("sleep 600 & echo {PID_PREFIX}$! >&2; {tail}");
    let server = McpServer::Stdio(
        McpServerStdio::new("fake-launcher", PathBuf::from("sh"))
            .args(vec!["-c".to_string(), script]),
    );
    let (pid_tx, pid_rx) = tokio::sync::mpsc::unbounded_channel();
    let agent = TreeKillAgent::new(server).with_debug(move |line, direction| {
        if direction == LineDirection::Stderr {
            if let Some(pid) = line.trim().strip_prefix(PID_PREFIX) {
                if let Ok(pid) = pid.trim().parse() {
                    let _ = pid_tx.send(pid);
                }
            }
        }
    });
    (agent, pid_rx)
}

/// A reaped or zombie process is not alive.
fn is_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(stat) => {
                let state = stat.rfind(')').map(|end| &stat[end + 2..]);
                !state.is_some_and(|state| state.starts_with('Z'))
            }
            Err(_) => false,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        // SAFETY: signal 0 only checks that the pid exists.
        unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
    }
}

fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while is_alive(pid) {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

struct KillOnFail(u32);

impl Drop for KillOnFail {
    fn drop(&mut self) {
        if is_alive(self.0) {
            // SAFETY: `kill` has no memory-safety preconditions.
            unsafe { libc::kill(self.0 as libc::pid_t, libc::SIGKILL) };
        }
    }
}

#[tokio::test]
async fn dropping_the_connection_kills_the_agent_grandchild() {
    let (agent, mut pid_rx) = launcher_agent("exec cat");
    let connection = tokio::spawn(async move {
        Client
            .builder()
            .connect_with(agent, async move |_cx: ConnectionTo<Agent>| {
                futures::future::pending::<()>().await;
                Ok(())
            })
            .await
    });

    let grandchild = tokio::time::timeout(PID_TIMEOUT, pid_rx.recv())
        .await
        .expect("fake launcher reported its grandchild in time")
        .expect("pid channel open");
    let _cleanup = KillOnFail(grandchild);
    assert!(
        is_alive(grandchild),
        "grandchild should run while connected"
    );

    connection.abort();
    let _ = connection.await;

    assert!(
        wait_for_exit(grandchild, EXIT_TIMEOUT),
        "grandchild {grandchild} survived the dropped connection"
    );
}

#[tokio::test]
async fn launcher_exit_kills_the_grandchild_and_reports_stderr() {
    let (agent, mut pid_rx) = launcher_agent("exit 3");
    let result = tokio::time::timeout(
        PID_TIMEOUT,
        Client
            .builder()
            .connect_with(agent, async move |_cx: ConnectionTo<Agent>| {
                futures::future::pending::<()>().await;
                Ok(())
            }),
    )
    .await
    .expect("connection settles after the launcher exits");

    let grandchild = pid_rx
        .try_recv()
        .expect("fake launcher reported its grandchild");
    let _cleanup = KillOnFail(grandchild);

    let error = format!("{:?}", result.expect_err("early non-zero exit is an error"));
    assert!(
        error.contains("Process exited with exit status: 3"),
        "unexpected error: {error}"
    );
    assert!(
        error.contains(PID_PREFIX),
        "stderr tail missing from: {error}"
    );
    assert!(
        wait_for_exit(grandchild, EXIT_TIMEOUT),
        "grandchild {grandchild} survived the launcher exit"
    );
}

#[tokio::test]
async fn protocol_shutdown_kills_a_launcher_that_ignores_stdin_eof() {
    // The `AcpManager::kill` path: the client's main closure returns `Ok(())`
    // and the protocol shuts down cleanly, but the launcher never exits on
    // stdin EOF. After the 1s grace the whole tree must be terminated.
    let (agent, mut pid_rx) = launcher_agent("exec sleep 600");
    let (grandchild_tx, grandchild_rx) = tokio::sync::oneshot::channel();
    let result = tokio::time::timeout(
        PID_TIMEOUT,
        Client
            .builder()
            .connect_with(agent, async move |_cx: ConnectionTo<Agent>| {
                let pid = pid_rx
                    .recv()
                    .await
                    .expect("fake launcher reported its grandchild");
                let _ = grandchild_tx.send(pid);
                Ok(())
            }),
    )
    .await
    .expect("connection settles after protocol shutdown");
    let grandchild = grandchild_rx.await.expect("grandchild pid forwarded");
    let _cleanup = KillOnFail(grandchild);

    assert!(
        result.is_ok(),
        "clean protocol shutdown is not an error: {result:?}"
    );
    assert!(
        wait_for_exit(grandchild, EXIT_TIMEOUT),
        "grandchild {grandchild} survived protocol shutdown"
    );
}

/// An agent that, like Antigravity's PyInstaller launcher, needs a moment
/// after stdin EOF to clean up (remove its unpack folder) before it exits.
/// Its cleanup is a marker file written 1.5s after EOF.
fn slow_cleanup_agent(marker: &std::path::Path) -> TreeKillAgent {
    TreeKillAgent::new(McpServer::Stdio(
        McpServerStdio::new("slow-cleanup", PathBuf::from("sh")).args(vec![
            "-c".to_string(),
            "cat >/dev/null; sleep 1.5; : > \"$1\"".to_string(),
            "slow-cleanup".to_string(),
            marker.display().to_string(),
        ]),
    ))
}

fn cleanup_marker(name: &str) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("troupe-exit-grace-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn wait_for_file(path: &std::path::Path, timeout: Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while !path.exists() {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

#[tokio::test]
async fn a_failed_protocol_still_lets_the_agent_finish_its_cleanup() {
    // An initialize timeout ends the client's main closure with an error and
    // the SDK drops the transport at once. The agent must still get its exit
    // grace after stdin EOF instead of having its tree terminated from Drop
    // (that left Antigravity's 143 MB unpack folder in %TEMP% every time).
    let marker = cleanup_marker("error");
    let agent = slow_cleanup_agent(&marker).with_exit_grace(Duration::from_secs(8));
    let result = tokio::time::timeout(
        PID_TIMEOUT,
        Client
            .builder()
            .connect_with(agent, async move |_cx: ConnectionTo<Agent>| {
                Err::<(), _>(agent_client_protocol::Error::internal_error())
            }),
    )
    .await
    .expect("connection settles after the failed protocol");

    assert!(result.is_err(), "the protocol error is still reported");
    assert!(
        wait_for_file(&marker, Duration::from_secs(6)),
        "the agent was terminated before it finished cleaning up"
    );
    let _ = std::fs::remove_file(&marker);
}

#[tokio::test]
async fn a_clean_shutdown_lets_the_agent_finish_its_cleanup() {
    let marker = cleanup_marker("clean");
    let agent = slow_cleanup_agent(&marker).with_exit_grace(Duration::from_secs(8));
    let result = tokio::time::timeout(
        PID_TIMEOUT,
        Client
            .builder()
            .connect_with(agent, async move |_cx: ConnectionTo<Agent>| Ok(())),
    )
    .await
    .expect("connection settles after protocol shutdown");

    assert!(result.is_ok(), "clean shutdown is not an error: {result:?}");
    assert!(
        wait_for_file(&marker, Duration::from_secs(6)),
        "the agent was terminated inside its exit grace"
    );
    let _ = std::fs::remove_file(&marker);
}

#[tokio::test]
async fn an_agent_that_ignores_stdin_eof_is_terminated_after_its_exit_grace() {
    let (agent, mut pid_rx) = launcher_agent("exec sleep 600");
    let agent = agent.with_exit_grace(Duration::from_secs(2));
    let (grandchild_tx, grandchild_rx) = tokio::sync::oneshot::channel();
    tokio::time::timeout(
        PID_TIMEOUT,
        Client
            .builder()
            .connect_with(agent, async move |_cx: ConnectionTo<Agent>| {
                let pid = pid_rx
                    .recv()
                    .await
                    .expect("fake launcher reported its grandchild");
                let _ = grandchild_tx.send(pid);
                Ok(())
            }),
    )
    .await
    .expect("connection settles after protocol shutdown")
    .expect("clean protocol shutdown is not an error");
    let grandchild = grandchild_rx.await.expect("grandchild pid forwarded");
    let _cleanup = KillOnFail(grandchild);

    assert!(
        is_alive(grandchild),
        "the tree was terminated before its exit grace ran"
    );
    assert!(
        wait_for_exit(grandchild, EXIT_TIMEOUT),
        "grandchild {grandchild} survived the exit grace"
    );
}
