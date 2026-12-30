use super::*;

fn dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("troupe-reminder-{}-{}", std::process::id(), std::thread::current().name().unwrap_or("t").replace("::", "-")));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_reminder_survives_a_restart() {
    let dir = dir();
    assert_eq!(read_from(&dir), None, "never set");
    write_to(&dir, 1_700_000_000_000.0).unwrap();
    assert_eq!(read_from(&dir), Some(1_700_000_000_000.0));
    write_to(&dir, 1_700_000_100_000.0).unwrap();
    assert_eq!(read_from(&dir), Some(1_700_000_100_000.0), "the newest wins");
    assert!(!dir.join(format!("{FILE}.tmp")).exists(), "the staging file is renamed away");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unreadable_file_reads_as_no_reminder() {
    let dir = dir();
    std::fs::write(dir.join(FILE), "not json").unwrap();
    assert_eq!(read_from(&dir), None);
    std::fs::write(dir.join(FILE), r#"{"remindedAtMs": -5}"#).unwrap();
    assert_eq!(read_from(&dir), None);
    let _ = std::fs::remove_dir_all(&dir);
}
