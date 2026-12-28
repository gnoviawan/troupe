use super::catalog::{AgentKind, AgentSet, Heartbeat};
use super::heartbeat::{self, Tally, Tick};

const DAY: i64 = 20_808;

fn week_of(ticks: &[Tick]) -> Tally {
    let mut tally = Tally::default();
    tally.start_week(DAY);
    for tick in ticks {
        tally.note(*tick);
    }
    tally
}

#[test]
fn a_week_of_ticks_adds_up_to_these_totals() {
    let claude = AgentKind::ClaudeAcp;
    let mut tally = week_of(&[
        Tick::ChatStarted(claude),
        Tick::TerminalOpened,
        Tick::ChatStarted(AgentKind::Custom),
        Tick::SubagentStarted,
        Tick::TerminalOpened,
        Tick::ChatStarted(claude),
    ]);

    let totals = tally.close(DAY + 7, Some(140));

    assert_eq!(
        totals,
        Heartbeat {
            terminals: 2,
            subagents: 1,
            chats: 3,
            agents: [claude, AgentKind::Custom].into_iter().collect(),
            idle_rss_mb: Some(140),
        }
    );
    assert_eq!(
        tally,
        Tally {
            week_started_day: Some(DAY + 7),
            ..Tally::default()
        },
        "closing starts the next week empty"
    );
}

#[test]
fn the_week_is_due_after_seven_utc_days_or_when_forced() {
    let tally = week_of(&[]);
    assert!(!tally.due(DAY + 6, false));
    assert!(tally.due(DAY + 7, false));
    assert!(tally.due(DAY, true));
    assert!(!Tally::default().due(DAY + 30, false), "an unstarted week");
}

#[test]
fn the_tally_survives_a_restart_and_a_damaged_file_starts_fresh() {
    let dir = tempfile::tempdir().unwrap();
    let tally = week_of(&[Tick::ChatStarted(AgentKind::CodexAcp), Tick::TerminalOpened]);
    heartbeat::save(dir.path(), &tally).unwrap();
    assert_eq!(heartbeat::load(dir.path()), tally);

    std::fs::write(dir.path().join(heartbeat::FILE), b"{\"chats\":").unwrap();
    assert_eq!(heartbeat::load(dir.path()), Tally::default());
}

#[test]
fn an_agent_this_build_does_not_list_reads_back_as_registry_other() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(heartbeat::FILE),
        br#"{"week_started_day":20808,"chats":1,"agents":["an-agent-from-a-later-build"]}"#,
    )
    .unwrap();
    let mut tally = heartbeat::load(dir.path());
    assert_eq!(
        tally.close(DAY + 7, None).agents,
        [AgentKind::RegistryOther].into_iter().collect::<AgentSet>()
    );
}

#[cfg(unix)]
#[test]
fn the_saved_tally_is_readable_only_by_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    heartbeat::save(dir.path(), &week_of(&[])).unwrap();
    let mode = std::fs::metadata(dir.path().join(heartbeat::FILE))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}
