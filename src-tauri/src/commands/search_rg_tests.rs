use std::path::Path;
use std::process::Command;

use super::search::detect_rg_path;
use super::search_rg::{rg_start_error, rg_startup_warning};

fn missing_rg(dir: &Path) -> String {
    dir.join("no-such-rg").to_string_lossy().into_owned()
}

#[test]
fn a_missing_rg_answers_its_own_code_and_says_what_to_install() {
    let dir = tempfile::tempdir().unwrap();
    let rg = missing_rg(dir.path());
    let error = Command::new(&rg).spawn().unwrap_err();
    assert_eq!(
        rg_start_error(&rg, &error, "SEARCH_ERROR"),
        (
            "ripgrep is not installed on this computer. Install ripgrep (the rg command), then search again."
                .to_string(),
            "RG_NOT_INSTALLED"
        )
    );
}

#[cfg(unix)]
#[test]
fn an_rg_that_exists_but_cannot_start_keeps_the_callers_code() {
    let dir = tempfile::tempdir().unwrap();
    let rg = dir.path().join("rg");
    std::fs::write(&rg, "not executable").unwrap();
    let error = Command::new(&rg).spawn().unwrap_err();
    let (message, code) = rg_start_error("/opt/rg", &error, "RG_SPAWN_FAILED");
    assert_eq!(code, "RG_SPAWN_FAILED");
    assert!(message.starts_with("rg spawn failed (path: /opt/rg): "), "{message}");
}

#[test]
fn startup_warns_only_when_rg_does_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let warning = rg_startup_warning(&missing_rg(dir.path())).unwrap();
    assert!(warning.starts_with("ripgrep is not installed on this computer"), "{warning}");
    assert!(warning.contains("TROUPE_RG_PATH"), "{warning}");

    assert_eq!(rg_startup_warning(&detect_rg_path()), None);
}
