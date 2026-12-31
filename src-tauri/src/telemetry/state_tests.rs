use super::state::{self, Choice, RefusedAt, TelemetryState};

const INSTALL_ID: &str = "6f1c2a52-6f2e-4e43-9d4b-3f1f0e6e2a11";

fn load(text: &str) -> (TelemetryState, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(state::state_path(dir.path()), text).unwrap();
    (state::load_or_create(dir.path()).state, dir)
}

fn consent(state: &TelemetryState) -> (bool, Choice, Choice, Option<i64>, Option<i64>) {
    (
        state.anonymous,
        state.usage,
        state.errors,
        state.noticed_at_ms,
        state.last_ping_day,
    )
}

fn corrupt_copies(dir: &std::path::Path) -> Vec<Vec<u8>> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("state.json.corrupt-")
        })
        .map(|entry| std::fs::read(entry.path()).unwrap())
        .collect()
}

#[test]
fn a_fresh_host_mints_and_keeps_one_install_id() {
    let dir = tempfile::tempdir().unwrap();
    let first = state::load_or_create(dir.path()).state;
    let second = state::load_or_create(dir.path()).state;
    assert_eq!(first.install_id, second.install_id);
    assert_eq!(
        consent(&first),
        (true, Choice::Granted, Choice::Undecided, None, None)
    );
}

#[test]
fn a_state_file_that_is_not_json_turns_everything_off_and_is_kept_aside() {
    let (state, dir) = load("{not json");
    assert_eq!(
        consent(&state),
        (false, Choice::Denied, Choice::Undecided, None, None)
    );
    assert_eq!(corrupt_copies(dir.path()), vec![b"{not json".to_vec()]);
    let rewritten: TelemetryState =
        serde_json::from_str(&std::fs::read_to_string(state::state_path(dir.path())).unwrap())
            .unwrap();
    assert_eq!(rewritten, state);
}

#[test]
fn an_empty_state_file_turns_everything_off() {
    let (state, dir) = load("");
    assert_eq!(
        consent(&state),
        (false, Choice::Denied, Choice::Undecided, None, None)
    );
    assert_eq!(corrupt_copies(dir.path()), vec![Vec::<u8>::new()]);
}

#[test]
fn a_trailing_comma_keeps_the_install_id_and_the_ping_stays_off() {
    let (state, _dir) = load(&format!(
        r#"{{"install_id": "{INSTALL_ID}", "anonymous": false,}}"#
    ));
    assert_eq!(state.install_id.to_wire(), INSTALL_ID);
    assert_eq!(
        consent(&state),
        (false, Choice::Denied, Choice::Undecided, None, None)
    );
}

#[test]
fn a_file_from_a_later_build_keeps_every_field_that_parses() {
    let (state, dir) = load(&format!(
        r#"{{"install_id":"{INSTALL_ID}","anonymous":true,"usage":"ask_weekly","noticed_at_ms":1766000000000,"errors":"granted","last_ping_day":20442}}"#
    ));
    assert_eq!(state.install_id.to_wire(), INSTALL_ID);
    assert_eq!(
        consent(&state),
        (
            true,
            Choice::Denied,
            Choice::Granted,
            Some(1_766_000_000_000),
            Some(20442)
        )
    );
    assert_eq!(
        state::load_or_create(dir.path()).state,
        state,
        "rewritten file reloads as is"
    );
}

#[test]
fn a_truncated_file_keeps_an_earlier_no_and_the_notice() {
    let (state, _dir) = load(&format!(
        r#"{{"install_id":"{INSTALL_ID}","anonymous":true,"usage":"granted","noticed_at_ms":1766000000000,"errors":"denied","last_ping_day":20442,"reached":{{"first_chat":true}},"last_act"#
    ));
    assert_eq!(state.install_id.to_wire(), INSTALL_ID);
    assert_eq!(
        consent(&state),
        (
            true,
            Choice::Granted,
            Choice::Denied,
            Some(1_766_000_000_000),
            Some(20442)
        )
    );
    assert!(state.reached.is_some_and(|reached| reached.first_chat));
}

#[test]
fn a_trailing_comma_keeps_errors_denied_and_the_notice() {
    let (state, _dir) = load(&format!(
        r#"{{"install_id":"{INSTALL_ID}","usage":"denied","noticed_at_ms":1766000000000,"errors":"denied",}}"#
    ));
    assert_eq!(
        consent(&state),
        (
            false,
            Choice::Denied,
            Choice::Denied,
            Some(1_766_000_000_000),
            None
        )
    );
}

#[test]
fn a_file_that_is_not_utf8_is_kept_aside_with_its_install_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = format!(r#"{{"install_id":"{INSTALL_ID}","errors":"denied","#).into_bytes();
    bytes.extend([0xff, 0xfe, b'}']);
    std::fs::write(state::state_path(dir.path()), &bytes).unwrap();

    let state = state::load_or_create(dir.path()).state;

    assert_eq!(state.install_id.to_wire(), INSTALL_ID);
    assert_eq!(state.errors, Choice::Denied);
    assert_eq!(corrupt_copies(dir.path()), vec![bytes]);
}

#[test]
fn wizard_answers_record_the_notice_and_both_choices() {
    let cases = [
        ((true, false), (Choice::Granted, Choice::Denied)),
        ((false, false), (Choice::Denied, Choice::Denied)),
        ((true, true), (Choice::Granted, Choice::Granted)),
        ((false, true), (Choice::Denied, Choice::Granted)),
    ];
    for ((usage, errors), expected) in cases {
        let mut state = TelemetryState::fresh();
        state.answer(usage, errors, 1_700_000_000_000);
        assert_eq!(
            (state.usage, state.errors, state.noticed_at_ms),
            (expected.0, expected.1, Some(1_700_000_000_000)),
            "usage={usage} errors={errors}"
        );
    }
}

#[test]
fn a_second_wizard_run_keeps_the_first_notice_time() {
    let mut state = TelemetryState::fresh();
    state.answer(true, false, 10);
    state.answer(false, true, 20);
    assert_eq!(
        (state.usage, state.errors, state.noticed_at_ms),
        (Choice::Denied, Choice::Granted, Some(10))
    );
}

#[test]
fn saved_wizard_answers_land_in_the_telemetry_state_file() {
    let state_dir = tempfile::tempdir().unwrap();
    let saved = state::save_answers(state_dir.path(), false, true).unwrap();
    let on_disk: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(state_dir.path().join("telemetry").join("state.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(on_disk["usage"], "denied");
    assert_eq!(on_disk["errors"], "granted");
    assert_eq!(on_disk["install_id"], saved.install_id.to_wire().as_str());
    assert!(on_disk["noticed_at_ms"].as_i64().is_some());
}

#[test]
fn a_state_file_from_before_the_consent_count_loads_as_it_is() {
    let (state, dir) = load(&format!(
        r#"{{"install_id":"{INSTALL_ID}","anonymous":true,"usage":"denied","noticed_at_ms":1766000000000,"errors":"denied","last_ping_day":null}}"#
    ));
    assert_eq!(corrupt_copies(dir.path()), Vec::<Vec<u8>>::new());
    assert_eq!(
        (state.usage, state.errors),
        (Choice::Denied, Choice::Denied)
    );
    assert_eq!(
        (state.consent_count, state.refused_at),
        (0, RefusedAt::default())
    );
}

#[test]
fn a_damaged_file_keeps_the_consent_count_that_parses() {
    let (state, _dir) = load(&format!(
        r#"{{"install_id":"{INSTALL_ID}","usage":"denied","consent_count":7,"refused_at":{{"usage":6}},}}"#
    ));
    assert_eq!(state.consent_count, 7);
    assert_eq!(
        state.refused_at,
        RefusedAt {
            usage: 6,
            ..RefusedAt::default()
        }
    );
}

#[test]
fn a_refusal_in_the_wizard_counts() {
    let mut state = TelemetryState::fresh();
    state.answer(false, false, 10);
    state.answer(true, false, 20);
    assert_eq!(state.consent_count, 2);
    assert_eq!(
        state.refused_at,
        RefusedAt {
            anonymous: 0,
            usage: 1,
            errors: 2
        }
    );
}
