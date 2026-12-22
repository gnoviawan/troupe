use super::state::{self, Choice, TelemetryState};

const INSTALL_ID: &str = "6f1c2a52-6f2e-4e43-9d4b-3f1f0e6e2a11";

fn load(text: &str) -> (TelemetryState, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(state::state_path(dir.path()), text).unwrap();
    (state::load_or_create(dir.path()), dir)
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

fn corrupt_copies(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("state.json.corrupt-")
        })
        .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
        .collect()
}

#[test]
fn a_fresh_host_mints_and_keeps_one_install_id() {
    let dir = tempfile::tempdir().unwrap();
    let first = state::load_or_create(dir.path());
    let second = state::load_or_create(dir.path());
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
    assert_eq!(corrupt_copies(dir.path()), vec!["{not json".to_string()]);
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
    assert_eq!(corrupt_copies(dir.path()), vec![String::new()]);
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
        state::load_or_create(dir.path()),
        state,
        "rewritten file reloads as is"
    );
}
