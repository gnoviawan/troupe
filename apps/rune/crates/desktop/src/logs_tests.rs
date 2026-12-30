use std::time::{Duration, UNIX_EPOCH};

use log::LevelFilter;

use super::{
    ATTACH_MAX_BYTES, FILE_NAME, MAX_BYTES, attached_log, clear_crash, crash_file, crash_text, default_export_dir,
    export, export_new, is_first_app_panic, level, open, read_crash, tail, timestamp, write_crash,
};

#[test]
fn timestamps_are_utc_iso_with_milliseconds() {
    assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
    let at = UNIX_EPOCH + Duration::from_millis(1_795_752_306_789);
    assert_eq!(timestamp(at), "2026-11-27T04:05:06.789Z");
    let leap = UNIX_EPOCH + Duration::from_secs(951_782_400);
    assert_eq!(timestamp(leap), "2000-02-29T00:00:00.000Z");
}

#[test]
fn rust_log_sets_the_global_level_and_ignores_module_scopes() {
    assert_eq!(level(Some("warn")), LevelFilter::Warn);
    assert_eq!(level(Some("hyper=trace,error")), LevelFilter::Error);
    assert_eq!(level(None), LevelFilter::Info);
    assert_eq!(level(Some("troupe_desktop=trace")), LevelFilter::Info);
    assert_eq!(level(Some("nonsense")), LevelFilter::Info);
}

#[test]
fn export_goes_to_downloads_then_desktop() {
    let home = std::env::temp_dir().join(format!("r10a-home-{}", std::process::id()));
    std::fs::create_dir_all(home.join("Desktop")).unwrap();
    let env = |name: &str| (name == "HOME").then(|| home.to_string_lossy().into_owned());
    assert_eq!(default_export_dir(env), Some(home.join("Desktop")));
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    assert_eq!(default_export_dir(env), Some(home.join("Downloads")));
    assert_eq!(default_export_dir(|_: &str| None), None);
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn exporting_a_missing_log_says_so() {
    let missing = std::env::temp_dir().join("r10a-no-such.log");
    let dest = std::env::temp_dir().join("r10a-dest.log");
    assert_eq!(export(&missing, &dest).unwrap_err(), "Log file does not exist yet");
}

#[test]
fn an_export_to_the_default_folder_never_replaces_an_earlier_one() {
    let dir = std::env::temp_dir().join(format!("r10a-unique-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("source.log");
    std::fs::write(&log, "line\n").unwrap();
    let first = export_new(&log, &dir, "troupe-rune.log").unwrap();
    assert_eq!(first, dir.join("troupe-rune.log"));
    std::fs::write(&first, "a").unwrap();
    let second = export_new(&log, &dir, "troupe-rune.log").unwrap();
    assert_eq!(second, dir.join("troupe-rune (1).log"));
    assert_eq!(std::fs::read_to_string(&second).unwrap(), "line\n");
    assert_eq!(export_new(&log, &dir, "troupe-rune.log").unwrap(), dir.join("troupe-rune (2).log"));
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "a", "the earlier export is intact");
    assert_eq!(
        export_new(&dir.join("missing.log"), &dir, "x.log").unwrap_err(),
        "Log file does not exist yet"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_crash_file_names_the_version_os_message_and_backtrace() {
    assert_eq!(
        crash_text(
            "0.8.0",
            "linux",
            "x86_64",
            "2026-12-12T00:00:00.000Z",
            "panicked at src/main.rs:9:5:\nboom",
            "   0: std::panicking::begin_panic",
        ),
        "Troupe closed unexpectedly\n\nVersion: 0.8.0\nOS: linux x86_64\nTime: 2026-12-12T00:00:00.000Z\n\nMessage:\npanicked at src/main.rs:9:5:\nboom\n\nBacktrace:\n   0: std::panicking::begin_panic\n"
    );
}

#[test]
fn a_crash_file_is_written_read_and_cleared_once() {
    let dir = std::env::temp_dir().join(format!("l3-crash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let crash = crash_file(&dir);
    assert_eq!(read_crash(&dir), None);

    std::fs::write(&crash, "  \n").unwrap();
    assert_eq!(read_crash(&dir), None, "an empty crash file is no crash");

    write_crash(&crash, "panicked at src/main.rs:9:5:\nboom", "   0: frame");
    let text = read_crash(&dir).expect("the crash is waiting for the next start");
    assert!(text.contains(&format!("Version: {}", env!("CARGO_PKG_VERSION"))));
    assert!(text.contains(&format!("OS: {} {}", std::env::consts::OS, std::env::consts::ARCH)));
    assert!(text.contains("Message:\npanicked at src/main.rs:9:5:\nboom"));
    assert!(text.contains("Backtrace:\n   0: frame"));

    let shown = dir.join("last-crash.txt.shown");
    clear_crash(&crash);
    assert_eq!(read_crash(&dir), None, "the prompt shows once");
    assert!(!crash.exists());
    assert!(std::fs::read_to_string(&shown).unwrap().contains("boom"));
    clear_crash(&crash);
    assert!(!crash.exists(), "clearing an already cleared crash is a no-op");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_worker_thread_panic_is_not_a_crash_and_keeps_the_first_panic_slot() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let app = std::thread::current().id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(std::thread::current().id());
    })
    .join()
    .unwrap();
    let worker = rx.recv().unwrap();
    assert_ne!(worker, app);

    let first = AtomicBool::new(true);
    assert!(
        !is_first_app_panic(worker, app, &first),
        "a worker thread's panic is not the app closing unexpectedly"
    );
    assert!(
        first.load(Ordering::SeqCst),
        "and it does not use up the first-panic slot"
    );
    assert!(is_first_app_panic(app, app, &first), "the app's own first panic is the crash");
    assert!(!first.load(Ordering::SeqCst), "which consumes the slot");
    assert!(!is_first_app_panic(app, app, &first), "a later panic must not replace it");
}

#[test]
fn a_crash_shows_once_and_a_fresh_one_is_offered_again() {
    let dir = std::env::temp_dir().join(format!("l3-show-once-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let crash = crash_file(&dir);
    write_crash(&crash, "first crash", "   0: frame");
    assert!(read_crash(&dir).is_some());

    // `offer_last_crash` consumes the file right after reading it.
    clear_crash(&crash);
    assert_eq!(read_crash(&dir), None, "the same crash is never offered twice");
    assert_eq!(read_crash(&dir), None, "not even when a prompt or a quit runs again");
    assert!(dir.join("last-crash.txt.shown").exists());

    // A newer panic still leaves a crash for its own prompt: dismissing report A does not
    // consume report B.
    write_crash(&crash, "second crash", "   0: frame");
    let text = read_crash(&dir).expect("the new crash");
    assert!(text.contains("second crash"));
    clear_crash(&crash);
    assert_eq!(read_crash(&dir), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_log_over_the_launch_bound_rotates_and_the_crash_attachment_follows_it() {
    let dir = std::env::temp_dir().join(format!("l3-rotate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join(FILE_NAME);
    std::fs::write(&log, vec![b'x'; (MAX_BYTES + 1) as usize]).unwrap();

    let (file, rotated) = open(&log).expect("the log opens");
    drop(file);
    assert!(rotated);
    assert_eq!(std::fs::metadata(&log).unwrap().len(), 0);
    assert!(log.with_extension("log.prev").exists());
    assert_eq!(attached_log(&log, rotated), log.with_extension("log.prev"));
    assert_eq!(attached_log(&log, false), log.clone());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_application_log_tail_keeps_its_last_whole_lines() {
    let dir = std::env::temp_dir().join(format!("l3-tail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("troupe-rune.log");
    let long = format!("old line\n{}\nlast line\n", "x".repeat(200));
    std::fs::write(&log, &long).unwrap();

    let cut = tail(&log, 32).expect("the log");
    assert!(cut.truncated);
    assert_eq!(cut.text, "last line\n", "the partial first line is dropped");

    let whole = tail(&log, ATTACH_MAX_BYTES).expect("the log");
    assert!(!whole.truncated);
    assert_eq!(whole.text, long);
    assert_eq!(tail(&dir.join("missing.log"), 32), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_panic_the_crash_screen_recovered_leaves_no_crash_report_and_frees_the_first_slot() {
    use std::sync::atomic::Ordering;
    let dir = std::env::temp_dir().join(format!("troupe-recovered-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = crash_file(&dir);
    super::CRASH_PATH.set(path.clone()).ok();
    // Only when this test set the path (another test in the process may have set its own).
    if super::CRASH_PATH.get() == Some(&path) {
        write_crash(&path, "panicked at view", "backtrace");
        assert!(read_crash(&dir).is_some(), "the hook wrote it");
        super::FIRST_PANIC.store(false, Ordering::SeqCst);
        let text = super::recovered_panic().expect("the crash for the host's error reports");
        assert!(text.contains("Message:\npanicked at view\n\nBacktrace:\nbacktrace"), "{text}");
        assert!(read_crash(&dir).is_none(), "no 'closed unexpectedly' prompt at the next start");
        assert!(super::FIRST_PANIC.load(Ordering::SeqCst), "a later fatal panic is the first again");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
