use super::catalog::Tier;
use super::policy::{allowed, DisabledBy, EnvSwitches, OffSwitch, CI_MARKERS};
use super::state::{Choice, TelemetryState};

fn env(vars: &[(&str, &str)], config_off: bool) -> EnvSwitches {
    EnvSwitches::resolve(
        |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        },
        config_off,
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

struct Case {
    usage: Choice,
    errors: Choice,
    noticed: bool,
    anonymous: bool,
    sends: &'static [Tier],
}

#[test]
fn the_gate_follows_tier_consent_and_notice() {
    use Choice::{Denied, Granted, Undecided};
    use Tier::{Anonymous, Errors, Usage, Website};
    let case =
        |usage: Choice, errors: Choice, noticed: bool, anonymous: bool, sends: &'static [Tier]| {
            Case {
                usage,
                errors,
                noticed,
                anonymous,
                sends,
            }
        };
    let on = env(&[], false);
    let table = [
        case(Granted, Undecided, false, true, &[Anonymous]),
        case(Granted, Undecided, true, true, &[Anonymous, Usage]),
        case(Undecided, Undecided, true, true, &[Anonymous, Usage]),
        case(Denied, Undecided, true, true, &[Anonymous]),
        case(Granted, Granted, false, true, &[Anonymous, Errors]),
        case(Granted, Granted, true, true, &[Anonymous, Usage, Errors]),
        case(Granted, Denied, true, true, &[Anonymous, Usage]),
        case(Denied, Granted, true, false, &[Errors]),
        case(Granted, Undecided, true, false, &[Usage]),
    ];
    for Case {
        usage,
        errors,
        noticed,
        anonymous,
        sends,
    } in table
    {
        let state = consent(usage, errors, noticed, anonymous);
        let got: Vec<Tier> = [Anonymous, Usage, Errors, Website]
            .into_iter()
            .filter(|&tier| allowed(tier, &state, &on))
            .collect();
        assert_eq!(
            got, sends,
            "usage={usage:?} errors={errors:?} noticed={noticed} anonymous={anonymous}"
        );
    }
}

#[test]
fn a_fresh_install_sends_only_the_anonymous_ping() {
    let state = TelemetryState::fresh();
    let on = env(&[], false);
    assert!(allowed(Tier::Anonymous, &state, &on));
    assert!(!allowed(Tier::Usage, &state, &on));
    assert!(!allowed(Tier::Errors, &state, &on));
}

#[test]
fn every_off_switch_beats_every_grant() {
    let everything = consent(Choice::Granted, Choice::Granted, true, true);
    let mut switches = vec![
        (vec![("DO_NOT_TRACK", "1")], false, OffSwitch::DoNotTrack),
        (vec![("DO_NOT_TRACK", "true")], false, OffSwitch::DoNotTrack),
        (
            vec![("TROUPE_TELEMETRY", "off")],
            false,
            OffSwitch::TroupeTelemetryOff,
        ),
        (
            vec![("TROUPE_TELEMETRY", "OFF")],
            false,
            OffSwitch::TroupeTelemetryOff,
        ),
        (
            vec![("TROUPE_TELEMETRY", "0")],
            false,
            OffSwitch::TroupeTelemetryOff,
        ),
        (vec![], true, OffSwitch::Config),
    ];
    for &marker in CI_MARKERS {
        switches.push((vec![(marker, "true")], false, OffSwitch::Ci(marker)));
    }
    for (vars, config, expected) in switches {
        let switches = env(&vars, config);
        assert_eq!(switches.off, Some(expected), "{vars:?} config_off={config}");
        for tier in [Tier::Anonymous, Tier::Usage, Tier::Errors] {
            assert!(!allowed(tier, &everything, &switches), "{vars:?} {tier:?}");
        }
    }
}

#[test]
fn env_beats_ci_and_ci_beats_the_config_file() {
    assert_eq!(
        env(&[("DO_NOT_TRACK", "1"), ("CI", "1")], true).off,
        Some(OffSwitch::DoNotTrack)
    );
    assert_eq!(
        env(&[("GITHUB_ACTIONS", "true")], true).off,
        Some(OffSwitch::Ci("GITHUB_ACTIONS"))
    );
    assert_eq!(
        env(&[("JENKINS_URL", "https://ci.example")], false).off,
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
        assert_eq!(env(&vars, false).off, None, "{vars:?}");
    }
    assert_eq!(env(&[], false).off, None);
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

#[test]
fn ci_systems_that_never_set_ci_still_switch_everything_off() {
    for marker in ["TF_BUILD", "BITBUCKET_BUILD_NUMBER", "CODEBUILD_BUILD_ID"] {
        let value = if marker == "TF_BUILD" { "True" } else { "42" };
        assert_eq!(
            env(&[(marker, value)], false).off,
            Some(OffSwitch::Ci(marker)),
            "{marker}"
        );
    }
}
