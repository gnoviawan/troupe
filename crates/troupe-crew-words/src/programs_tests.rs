use super::is_program;

#[test]
fn what_some_computer_runs_is_a_program_and_what_people_read_is_none() {
    // Of Windows, the Mac, Linux and phones, and what is left to an interpreter.
    for ending in ["exe", "pif", "cpl", "command", "app", "desktop", "run", "bin", "apk", "ipa", "py", "js", "fish", "url"] {
        assert!(is_program(ending), "{ending}");
    }
    for ending in ["", "pdf", "xlsx", "epub", "tgz", "html", "txt"] {
        assert!(!is_program(ending), "{ending}");
    }
}
