use super::real_loop_tests::TIMEOUT_TEST_LOCK;
use super::*;

const ENV_NAMES: [&str; 8] = [
    "TROUPE_ACP_TURN_TIMEOUT_SECS",
    "TERMUL_ACP_TURN_TIMEOUT_SECS",
    "TROUPE_ACP_TURN_IDLE_TIMEOUT_SECS",
    "TERMUL_ACP_TURN_IDLE_TIMEOUT_SECS",
    "TROUPE_ACP_SESSION_NEW_TIMEOUT_SECS",
    "TERMUL_ACP_SESSION_NEW_TIMEOUT_SECS",
    "TROUPE_ACP_SESSION_REOPEN_TIMEOUT_SECS",
    "TERMUL_ACP_SESSION_REOPEN_TIMEOUT_SECS",
];

/// Clears the ambient limit env vars and overrides, and puts them back on drop.
/// The caller holds [`TIMEOUT_TEST_LOCK`].
struct CleanLimits(Vec<(&'static str, Option<std::ffi::OsString>)>);

impl CleanLimits {
    fn new() -> Self {
        let saved = ENV_NAMES
            .into_iter()
            .map(|name| {
                let previous = std::env::var_os(name);
                std::env::remove_var(name);
                (name, previous)
            })
            .collect();
        clear_overrides();
        Self(saved)
    }
}

impl Drop for CleanLimits {
    fn drop(&mut self) {
        clear_overrides();
        for (name, previous) in self.0.drain(..) {
            match previous {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
    }
}

fn clear_overrides() {
    for limit in [
        TimeLimit::Turn,
        TimeLimit::TurnIdle,
        TimeLimit::SessionNew,
        TimeLimit::SessionReopen,
    ] {
        set_time_limit(limit, None).expect("clearing is always allowed");
    }
}

#[test]
fn defaults_report_the_built_in_limits() {
    let _serial = TIMEOUT_TEST_LOCK.blocking_lock();
    let _clean = CleanLimits::new();
    let status = time_limits_status();
    assert_eq!(status.turn, TimeLimitStatus { secs: None, source: "default" });
    assert_eq!(status.turn_idle, TimeLimitStatus { secs: None, source: "default" });
    assert_eq!(
        status.session_new,
        TimeLimitStatus { secs: Some(SESSION_NEW_TIMEOUT.as_secs()), source: "default" }
    );
    assert_eq!(
        status.session_reopen,
        TimeLimitStatus { secs: Some(SESSION_REOPEN_TIMEOUT.as_secs()), source: "default" }
    );
}

#[test]
fn a_saved_choice_is_live_for_every_limit_and_clears_back_to_the_default() {
    let _serial = TIMEOUT_TEST_LOCK.blocking_lock();
    let _clean = CleanLimits::new();
    set_time_limit(TimeLimit::Turn, Some(3600)).expect("turn");
    set_time_limit(TimeLimit::TurnIdle, Some(300)).expect("idle");
    set_time_limit(TimeLimit::SessionNew, Some(120)).expect("new");
    set_time_limit(TimeLimit::SessionReopen, Some(180)).expect("reopen");

    let status = time_limits_status();
    assert_eq!(status.turn, TimeLimitStatus { secs: Some(3600), source: "setting" });
    assert_eq!(status.turn_idle, TimeLimitStatus { secs: Some(300), source: "setting" });
    assert_eq!(status.session_new, TimeLimitStatus { secs: Some(120), source: "setting" });
    assert_eq!(status.session_reopen, TimeLimitStatus { secs: Some(180), source: "setting" });
    // The values the turn loop and the session starts read are the same ones.
    assert_eq!(resolved_turn_timeout(), Some(Duration::from_secs(3600)));
    assert_eq!(turn_idle_timeout(), Some(Duration::from_secs(300)));
    assert_eq!(session_new_timeout(), Duration::from_secs(120));
    assert_eq!(session_reopen_timeout(), Duration::from_secs(180));

    clear_overrides();
    assert_eq!(time_limits_status().turn.source, "default");
    assert_eq!(resolved_turn_timeout(), None);
    assert_eq!(session_new_timeout(), SESSION_NEW_TIMEOUT);
}

#[test]
fn the_environment_beats_a_saved_choice_and_says_so() {
    let _serial = TIMEOUT_TEST_LOCK.blocking_lock();
    let _clean = CleanLimits::new();
    std::env::set_var("TROUPE_ACP_TURN_IDLE_TIMEOUT_SECS", "90");
    std::env::set_var("TERMUL_ACP_SESSION_NEW_TIMEOUT_SECS", "45");
    set_time_limit(TimeLimit::TurnIdle, Some(1800)).expect("idle");
    set_time_limit(TimeLimit::SessionNew, Some(1800)).expect("new");
    set_time_limit(TimeLimit::Turn, Some(7200)).expect("turn");

    let status = time_limits_status();
    assert_eq!(status.turn_idle, TimeLimitStatus { secs: Some(90), source: "env" });
    assert_eq!(status.session_new, TimeLimitStatus { secs: Some(45), source: "env" });
    // A limit the environment does not set still follows the saved choice.
    assert_eq!(status.turn, TimeLimitStatus { secs: Some(7200), source: "setting" });
    assert_eq!(turn_idle_timeout(), Some(Duration::from_secs(90)));
}

#[test]
fn a_blank_or_zero_environment_value_does_not_pin_the_limit() {
    let _serial = TIMEOUT_TEST_LOCK.blocking_lock();
    let _clean = CleanLimits::new();
    std::env::set_var("TROUPE_ACP_TURN_TIMEOUT_SECS", "0");
    std::env::set_var("TROUPE_ACP_SESSION_REOPEN_TIMEOUT_SECS", "soon");
    set_time_limit(TimeLimit::Turn, Some(600)).expect("turn");
    set_time_limit(TimeLimit::SessionReopen, Some(240)).expect("reopen");
    let status = time_limits_status();
    assert_eq!(status.turn, TimeLimitStatus { secs: Some(600), source: "setting" });
    assert_eq!(status.session_reopen, TimeLimitStatus { secs: Some(240), source: "setting" });
}

#[test]
fn zero_and_overlong_limits_are_refused_without_changing_the_saved_choice() {
    let _serial = TIMEOUT_TEST_LOCK.blocking_lock();
    let _clean = CleanLimits::new();
    set_time_limit(TimeLimit::SessionNew, Some(200)).expect("new");
    assert_eq!(set_time_limit(TimeLimit::SessionNew, Some(0)), Err(TimeLimitError::Zero));
    assert_eq!(
        set_time_limit(TimeLimit::Turn, Some(MAX_TIME_LIMIT_SECS + 1)),
        Err(TimeLimitError::TooLong)
    );
    assert_eq!(set_time_limit(TimeLimit::Turn, Some(u64::MAX)), Err(TimeLimitError::TooLong));
    assert_eq!(time_limits_status().session_new.secs, Some(200));
    assert_eq!(time_limits_status().turn.secs, None);
    set_time_limit(TimeLimit::Turn, Some(MAX_TIME_LIMIT_SECS)).expect("the longest limit is allowed");
}
