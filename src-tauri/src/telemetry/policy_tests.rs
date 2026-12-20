use super::catalog::Tier;
use super::policy::{allowed, DisabledBy, EnvSwitches, OffSwitch, CI_MARKERS};
use super::state::{Choice, TelemetryState};

fn env(vars: &[(&str, &str)], config_enabled: Option<bool>) -> EnvSwitches {
    EnvSwitches::resolve(
        |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        },
        config_enabled,
    )
}

fn consent(usage: Choice, errors: Choice, noticed: bool, anonymous: bool) -> TelemetryState {
    TelemetryState {
        anonymous,
        usage,
        errors,
        noticed_at_ms: noticed.then_some(1_766_000_000_000),
        ..TelemetryState::fresh()
    }
}

#[test]
fn the_gate_follows_tier_consent_and_notice() {
    use Choice::{Denied, Granted, Undecided};
    let on = env(&[], None);
    // (usage, errors, noticed, anonymous) -> (anonymous, usage, errors)
    let table = [
        ((Granted, Undecided, false, true), (true, false, false)),
        ((Granted, Undecided, true, true), (true, true, false)),
        ((Undecided, Undecided, true, true), (true, true, false)),
        ((Denied, Undecided, true, true), (true, false, false)),
        ((Granted, Granted, false, true), (true, false, true)),
        ((Granted, Granted, true, true), (true, true, true)),
        ((Granted, Denied, true, true), (true, true, false)),
        ((Denied, Granted, true, false), (false, false, true)),
        ((Granted, Undecided, true, false), (false, true, false)),
    ];
    for ((usage, errors, noticed, anonymous), expected) in table {
        let state = consent(usage, errors, noticed, anonymous);
        let got = (
            allowed(Tier::Anonymous, &state, &on),
            allowed(Tier::Usage, &state, &on),
            allowed(Tier::Errors, &state, &on),
        );
        assert_eq!(
            got, expected,
            "usage={usage:?} errors={errors:?} noticed={noticed} anonymous={anonymous}"
        );
    }
}

#[test]
fn a_fresh_install_sends_only_the_anonymous_ping() {
    let state = TelemetryState::fresh();
    let on = env(&[], None);
    assert!(allowed(Tier::Anonymous, &state, &on));
    assert!(!allowed(Tier::Usage, &state, &on));
    assert!(!allowed(Tier::Errors, &state, &on));
}

#[test]
fn every_off_switch_beats_every_grant() {
    let everything = consent(Choice::Granted, Choice::Granted, true, true);
    let mut switches: Vec<(Vec<(&str, &str)>, Option<bool>, OffSwitch)> = vec![
        (vec![("DO_NOT_TRACK", "1")], None, OffSwitch::DoNotTrack),
        (
            vec![("DO_NOT_TRACK", "true")],
            Some(true),
            OffSwitch::DoNotTrack,
        ),
        (
            vec![("TROUPE_TELEMETRY", "off")],
            None,
            OffSwitch::TroupeTelemetryOff,
        ),
        (
            vec![("TROUPE_TELEMETRY", "OFF")],
            None,
            OffSwitch::TroupeTelemetryOff,
        ),
        (
            vec![("TROUPE_TELEMETRY", "0")],
            None,
            OffSwitch::TroupeTelemetryOff,
        ),
        (vec![], Some(false), OffSwitch::Config),
    ];
    for &marker in CI_MARKERS {
        switches.push((vec![(marker, "true")], None, OffSwitch::Ci(marker)));
    }
    for (vars, config, expected) in switches {
        let switches = env(&vars, config);
        assert_eq!(switches.off, Some(expected), "{vars:?} config={config:?}");
        for tier in [Tier::Anonymous, Tier::Usage, Tier::Errors] {
            assert!(!allowed(tier, &everything, &switches), "{vars:?} {tier:?}");
        }
    }
}

#[test]
fn env_beats_ci_and_ci_beats_the_config_file() {
    assert_eq!(
        env(&[("DO_NOT_TRACK", "1"), ("CI", "1")], Some(false)).off,
        Some(OffSwitch::DoNotTrack)
    );
    assert_eq!(
        env(&[("GITHUB_ACTIONS", "true")], Some(false)).off,
        Some(OffSwitch::Ci("GITHUB_ACTIONS"))
    );
    assert_eq!(
        env(&[("JENKINS_URL", "https://ci.example")], None).off,
        Some(OffSwitch::Ci("JENKINS_URL"))
    );
}

#[test]
fn spelled_out_no_values_do_not_switch_anything_off() {
    for vars in [
        vec![("DO_NOT_TRACK", "0")],
        vec![("DO_NOT_TRACK", "false")],
        vec![("DO_NOT_TRACK", "")],
        vec![("CI", "false")],
        vec![("CI", "0")],
        vec![("CI", "  ")],
        vec![("TROUPE_TELEMETRY", "on")],
        vec![("TROUPE_TELEMETRY", "")],
    ] {
        assert_eq!(env(&vars, Some(true)).off, None, "{vars:?}");
    }
    assert_eq!(env(&[], None).off, None);
}

#[test]
fn off_switches_report_their_coarse_reason_and_log_label() {
    let cases = [
        (OffSwitch::DoNotTrack, DisabledBy::Env, "DO_NOT_TRACK"),
        (
            OffSwitch::TroupeTelemetryOff,
            DisabledBy::Env,
            "TROUPE_TELEMETRY=off",
        ),
        (OffSwitch::Ci("CI"), DisabledBy::Ci, "CI"),
        (OffSwitch::Config, DisabledBy::Config, "server-config.json"),
    ];
    for (switch, reason, label) in cases {
        assert_eq!((switch.disabled_by(), switch.label()), (reason, label));
    }
    assert_eq!(serde_json::to_value(DisabledBy::Env).unwrap(), "env");
    assert_eq!(serde_json::to_value(DisabledBy::Ci).unwrap(), "ci");
}
