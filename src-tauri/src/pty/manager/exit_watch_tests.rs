//! #2363: a shell that exits on its own hangs up the jobs left in its session,
//! so the PTY closes and the exit event fires, as when the pane is closed.

use super::*;
use crate::trackers::terminal_events::TerminalEvent;
use tokio::sync::broadcast::error::RecvError;

/// `sh -c <script>` in project `p`. The scripts start with `set -m` (job
/// control, as in an interactive shell): a background job then gets its own
/// process group, so the kernel's hang-up of the exiting leader's foreground
/// group misses it, which is the case #2363 is about.
fn shell_running(script: String) -> SpawnOptions {
    SpawnOptions {
        project_id: Some("p".to_string()),
        program: Some("sh".to_string()),
        args: Some(vec!["-c".to_string(), script]),
        ..Default::default()
    }
}

/// The pid `sh` wrote to `path` (its `$!`), once it is there.
async fn read_pid(path: &std::path::Path) -> libc::pid_t {
    for _ in 0..200 {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(pid) = text.trim().parse() {
                return pid;
            }
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the shell never wrote its background job's pid");
}

/// Whether `pid` is gone. A zombie waiting for its new parent to reap it has
/// already died, so it counts as gone.
fn is_gone(pid: libc::pid_t) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    if unsafe { libc::kill(pid, 0) } != 0 {
        return std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
    }
    #[cfg(target_os = "linux")]
    if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        if let Some((_, rest)) = stat.rsplit_once(')') {
            return rest.trim_start().starts_with('Z');
        }
    }
    false
}

async fn wait_gone(pid: libc::pid_t) -> bool {
    for _ in 0..200 {
        if is_gone(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

#[tokio::test]
async fn a_shell_exiting_on_its_own_hangs_up_its_background_job_and_emits_exit() {
    let manager = crate::web::test_pty_manager();
    let mut events = manager.terminal_events().subscribe();
    let dir = tempfile::tempdir().expect("temp dir");
    let pid_file = dir.path().join("job.pid");
    let script = format!(
        "set -m; sleep 1000 & echo $! > '{}'; exit 0",
        pid_file.display()
    );

    let spawned = manager
        .spawn(shell_running(script), None)
        .await
        .expect("spawn");
    let id = spawned.info.id.clone();

    // Without the hang-up the job holds the PTY open for 1000 s, so the
    // reader never sees EOF and this times out.
    let exit_code = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match events.recv().await {
                Ok(TerminalEvent::Exit {
                    terminal_id,
                    exit_code,
                    ..
                }) if terminal_id == id => return exit_code,
                Ok(_) | Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => panic!("the event hub closed"),
            }
        }
    })
    .await
    .expect("the exit event never fired");

    assert_eq!(exit_code, Some(0));
    let job = read_pid(&pid_file).await;
    let gone = wait_gone(job).await;
    if !gone {
        // SAFETY: `kill` has no memory-safety preconditions.
        unsafe { libc::kill(job, libc::SIGKILL) };
    }
    assert!(gone, "the background job outlived its shell");
    let instance = manager.get(&id).expect("still tracked until the TTL");
    assert!(instance.has_exited());

    manager.force_kill(&id).await.unwrap();
}

#[tokio::test]
async fn a_running_shell_keeps_its_background_job() {
    let manager = crate::web::test_pty_manager();
    let dir = tempfile::tempdir().expect("temp dir");
    let pid_file = dir.path().join("job.pid");
    let script = format!(
        "set -m; sleep 1000 & echo $! > '{}'; sleep 1000",
        pid_file.display()
    );

    let spawned = manager
        .spawn(shell_running(script), None)
        .await
        .expect("spawn");
    let job = read_pid(&pid_file).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let alive = !is_gone(job);
    let instance = manager.get(&spawned.info.id).expect("tracked");
    let exited = instance.has_exited();
    manager.force_kill(&spawned.info.id).await.unwrap();
    // SAFETY: `kill` has no memory-safety preconditions.
    unsafe { libc::kill(job, libc::SIGKILL) };

    assert!(alive, "a live shell's job is left alone");
    assert!(!exited);
}

#[tokio::test]
async fn a_killed_terminal_leaves_the_hang_up_to_its_teardown() {
    let manager = crate::web::test_pty_manager();
    let spawned = manager
        .spawn(shell_running("sleep 1000".to_string()), None)
        .await
        .expect("spawn");
    let instance = manager.get(&spawned.info.id).expect("tracked");
    let sid = libc::pid_t::try_from(instance.pid).expect("pid");

    manager.force_kill(&spawned.info.id).await.unwrap();
    for _ in 0..200 {
        if instance.child.lock().await.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let hung_up =
        tokio::task::spawn_blocking(move || super::exit_watch::hang_up_session(&instance, sid))
            .await
            .expect("join");
    assert_eq!(hung_up, 0);
}

/// #2683: the reader reaps a shell whose PTY closed before the watcher ran. It
/// hangs up the shell's jobs first, and does not reap a shell that still runs.
#[test]
fn the_reader_hangs_up_a_shell_s_jobs_before_it_reaps_the_shell() {
    use std::os::unix::process::CommandExt;
    let dir = tempfile::tempdir().expect("temp dir");
    let (pid_file, go) = (dir.path().join("job.pid"), dir.path().join("go"));
    let script = format!(
        "set -m; sleep 1000 & echo $! > '{}'; while [ ! -e '{}' ]; do sleep 0.02; done; exit 0",
        pid_file.display(),
        go.display()
    );
    let mut command = std::process::Command::new("sh");
    command
        .args(["-c", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // SAFETY: `setsid` is async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut shell = command.spawn().expect("spawn");
    let sid = libc::pid_t::try_from(shell.id()).expect("pid");

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime");
    let job = runtime.block_on(read_pid(&pid_file));
    assert!(!super::exit_watch::hang_up_before_reap(sid), "still running");
    assert!(!is_gone(job), "a running shell's job is left alone");

    std::fs::write(&go, "").expect("let the shell exit");
    let reapable = (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(25));
        super::exit_watch::hang_up_before_reap(sid)
    });
    let gone = runtime.block_on(wait_gone(job));
    if !gone {
        // SAFETY: `kill` has no memory-safety preconditions.
        unsafe { libc::kill(job, libc::SIGKILL) };
    }
    let _ = shell.wait();
    assert!(reapable, "the shell never exited");
    assert!(gone, "the background job outlived its shell");
}

/// A job that does not hold the PTY open: EOF comes as the shell exits, so the
/// reader and the watcher race for it on every Unix, as they do on macOS for
/// any job (#2683).
#[tokio::test]
async fn a_job_that_does_not_hold_the_pty_is_hung_up_too() {
    let manager = crate::web::test_pty_manager();
    let dir = tempfile::tempdir().expect("temp dir");
    let mut survivors = 0;
    for round in 0..20 {
        let pid_file = dir.path().join(format!("job-{round}.pid"));
        let script = format!(
            "set -m; sleep 1000 </dev/null >/dev/null 2>&1 & echo $! > '{}'; exit 0",
            pid_file.display()
        );
        let spawned = manager
            .spawn(shell_running(script), None)
            .await
            .expect("spawn");
        let job = read_pid(&pid_file).await;
        if !wait_gone(job).await {
            survivors += 1;
            // SAFETY: `kill` has no memory-safety preconditions.
            unsafe { libc::kill(job, libc::SIGKILL) };
        }
        manager.force_kill(&spawned.info.id).await.unwrap();
    }
    assert_eq!(survivors, 0, "jobs outlived their shell");
}
