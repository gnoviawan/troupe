use std::process::Command;

use super::imp::is_running;

#[test]
fn a_live_process_is_still_running_and_a_finished_one_is_not() {
    let mut live = Command::new("sleep").arg("30").spawn().expect("sleep");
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
