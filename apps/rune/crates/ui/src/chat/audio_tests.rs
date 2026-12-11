use std::process::{Command, Stdio};

use super::imp::is_running;

/// A command that stays alive for a while on every platform. Windows has no `sleep` of its own
/// (only the one Git for Windows puts on `PATH`), but it always has `ping`.
fn long_lived_command() -> Command {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("ping");
        command.args(["-n", "30", "127.0.0.1"]);
        command
    } else {
        let mut command = Command::new("sleep");
        command.arg("30");
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[test]
fn a_live_process_is_still_running_and_a_finished_one_is_not() {
    let mut live = long_lived_command()
        .spawn()
        .expect("a long-lived command starts");
    assert!(
        is_running(&mut live),
        "a process that has not exited is still playing"
    );
    let _ = live.kill();
    let _ = live.wait();
    assert!(
        !is_running(&mut live),
        "Play must see a finished process as stopped"
    );
    // `playing` collects the status on each frame. A later Play still sees it as finished.
    assert!(!is_running(&mut live));
}
