use super::*;

#[test]
fn elapsed_reads_like_react() {
    assert_eq!(elapsed(4_200.0), "4s");
    assert_eq!(elapsed(187_000.0), "3m 07s");
    assert_eq!(elapsed(3_900_000.0), "1h 05m");
    assert_eq!(elapsed(-1.0), "0s");
}

#[test]
fn the_summary_counts_running_and_ended() {
    let cmd = |running| Command { tool_call_id: "t".into(), title: String::new(), command: None, running, started_ms: 0.0, ended_ms: None };
    assert_eq!(summary(&[cmd(true), cmd(false), cmd(false)]), "1 running, 2 ended");
    assert_eq!(summary(&[cmd(false)]), "1 ended");
}
