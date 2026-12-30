use super::Deferred;

#[test]
fn a_deferred_tray_is_made_once_at_the_first_ready_window() {
    let mut tray: Deferred<&str, String> = Deferred::new();
    tray.arm("handle");
    let mut made = 0;
    assert!(tray.fire(|h| {
        made += 1;
        Some(format!("tray for {h}"))
    }));
    assert!(!tray.fire(|_| {
        made += 1;
        Some("second".to_owned())
    }), "a second window's on_ready makes no second tray");
    assert_eq!(made, 1);
    assert_eq!(tray.made.as_deref(), Some("tray for handle"), "the first tray is kept alive");
}

#[test]
fn no_tray_is_made_when_none_was_deferred() {
    let mut tray: Deferred<&str, String> = Deferred::new();
    assert!(!tray.fire(|_| Some("tray".to_owned())), "headless, Linux and Windows defer nothing");
    assert_eq!(tray.made, None);
}

#[test]
fn a_refused_tray_is_not_retried() {
    let mut tray: Deferred<&str, String> = Deferred::new();
    tray.arm("handle");
    assert!(tray.fire(|_| None));
    assert!(!tray.fire(|_| Some("retry".to_owned())));
    assert_eq!(tray.made, None);
}
