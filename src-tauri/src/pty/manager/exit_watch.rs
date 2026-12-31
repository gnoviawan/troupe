//! Shell-exit hang-up (#2363). When a PTY's own process (the shell) exits by
//! itself, the processes it leaves in its session (background jobs such as
//! `sleep 1000 &`) get SIGHUP, as they do when the pane is closed: there the
//! kill SIGHUPs the shell, which passes it on to its jobs. After `exit` the
//! shell is gone, so nobody did, and because those jobs still hold the PTY
//! slave open the reader never saw EOF: the jobs were orphaned, no exit event
//! fired, and the tab kept a dead PTY that only echoed what was typed.
//!
//! Once the jobs are gone the slave closes, the reader sees EOF and emits the
//! existing exit event, so every client shows its exited state through the
//! normal path. Unix only: a ConPTY child's job object already owns its tree.

#[cfg(unix)]
use super::*;

#[cfg(unix)]
impl PtyManager {
    /// Watch `instance`'s child on a detached thread and hang up its session
    /// when it exits on its own. The thread ends with the child: a kill or a
    /// sweep takes the child out first, and the watcher then leaves the
    /// teardown to them.
    pub(super) fn spawn_exit_watch(instance: Arc<TerminalInstance>) {
        let Ok(pid) = libc::pid_t::try_from(instance.pid) else {
            return;
        };
        if pid <= 0 {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("pty-exit-watch".into())
            .spawn(move || {
                if wait_until_exited(pid) {
                    hang_up_session(&instance, pid);
                }
            });
        if let Err(e) = spawned {
            log::warn!("[PtyManager] could not start the shell-exit watcher: {}", e);
        }
    }
}

/// Block until child `pid` has exited, without reaping it (`WNOWAIT`): the
/// zombie keeps the pid, which is also the session id, from being reused
/// while the session is hung up. False when it is not (or no longer) our
/// child to wait for.
#[cfg(unix)]
fn wait_until_exited(pid: libc::pid_t) -> bool {
    loop {
        // SAFETY: `siginfo_t` is plain data; all-zero is a valid value.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a valid out-parameter for `waitid`.
        let rc = unsafe {
            libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        if rc == 0 {
            return true;
        }
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EINTR) {
            log::debug!("[PtyManager] shell-exit watch ended: {}", err);
            return false;
        }
    }
}

/// Whether child `pid` is an unreaped zombie (`Some(true)`) or still runs
/// (`Some(false)`). `None` when it is no longer our child to wait for.
#[cfg(unix)]
fn poll_exited(pid: libc::pid_t) -> Option<bool> {
    // SAFETY: `siginfo_t` is plain data; all-zero is a valid value.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid out-parameter; WNOHANG makes this a poll.
    let rc = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOWAIT | libc::WNOHANG,
        )
    };
    // SAFETY: `waitid` filled `info` (or left it zeroed with WNOHANG).
    (rc == 0).then(|| unsafe { info.si_pid() } == pid)
}

/// SIGHUP (then SIGCONT, so stopped jobs see it) every process left in the
/// session the exited shell led. Holds the child lock so a concurrent kill or
/// sweep cannot reap the zombie mid-way; a child already taken by them means
/// the host is tearing the PTY down itself, so there is nothing to do.
#[cfg(unix)]
pub(super) fn hang_up_session(instance: &TerminalInstance, sid: libc::pid_t) -> usize {
    let guard = instance.child.blocking_lock();
    if guard.is_none() || poll_exited(sid) != Some(true) {
        return 0;
    }
    let leftovers = hang_up_leftovers(sid);
    drop(guard);
    leftovers
}

/// Before the reader reaps child `pid`, hang up the jobs it left. On macOS the
/// kernel closes the PTY while the shell exits, so the reader sees EOF and can
/// reap it before the watcher above gets here, and then the watcher has no
/// session left to hang up (#2683). Call it with the child lock held. False
/// while the child still runs: reaping it now would skip the hang-up.
#[cfg(unix)]
pub(super) fn hang_up_before_reap(pid: libc::pid_t) -> bool {
    match poll_exited(pid) {
        Some(true) => {
            hang_up_leftovers(pid);
            true
        }
        Some(false) => false,
        // Not ours to wait for (already reaped): nothing to hang up.
        None => true,
    }
}

/// The hang-up itself. The caller makes sure that `sid` is an unreaped zombie.
#[cfg(unix)]
fn hang_up_leftovers(sid: libc::pid_t) -> usize {
    let leftovers = session_members(sid);
    for &pid in &leftovers {
        // SAFETY: `kill` has no memory-safety preconditions; the session's
        // leader is an unreaped zombie, so `sid` (and these members' session)
        // cannot belong to anything else.
        unsafe {
            libc::kill(pid, libc::SIGHUP);
            libc::kill(pid, libc::SIGCONT);
        }
    }
    if !leftovers.is_empty() {
        log::info!(
            "[PtyManager] shell exited; hung up {} process(es) left in its session",
            leftovers.len()
        );
    }
    leftovers.len()
}

/// Live processes whose session id is `sid`, the exited leader excluded.
#[cfg(unix)]
fn session_members(sid: libc::pid_t) -> Vec<libc::pid_t> {
    all_pids()
        .into_iter()
        .filter(|&pid| pid > 0 && pid != sid)
        // SAFETY: `getsid` has no memory-safety preconditions.
        .filter(|&pid| unsafe { libc::getsid(pid) } == sid)
        .collect()
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn all_pids() -> Vec<libc::pid_t> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<libc::pid_t>().ok())
        .collect()
}

#[cfg(target_os = "macos")]
fn all_pids() -> Vec<libc::pid_t> {
    // SAFETY: a null buffer asks only for the count.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let Ok(count) = usize::try_from(count) else {
        return Vec::new();
    };
    // Room for processes started between the two calls.
    let mut pids: Vec<libc::pid_t> = vec![0; count + 64];
    let Ok(bytes) = libc::c_int::try_from(pids.len() * std::mem::size_of::<libc::pid_t>()) else {
        return Vec::new();
    };
    // SAFETY: `pids` holds `bytes` bytes of writable pid_t slots.
    let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    let Ok(got) = usize::try_from(got) else {
        return Vec::new();
    };
    pids.truncate(got.min(pids.len()));
    pids
}

#[cfg(all(
    unix,
    not(any(target_os = "linux", target_os = "android", target_os = "macos"))
))]
fn all_pids() -> Vec<libc::pid_t> {
    Vec::new()
}
