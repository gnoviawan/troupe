use super::{Effect, Mode, Session, Shown, encode_component, is_html, preview_src};

fn update(token: &str, content: &str) -> Effect {
    Effect::Update { token: token.into(), content: content.into() }
}

fn open_session() -> Session {
    let (mut s, fx) = Session::new();
    assert_eq!(fx, vec![Effect::Open { generation: 0 }]);
    let fx = s.opened(0, Ok(("tok".into(), "index.html".into())), 1, "<p>one</p>".into());
    assert_eq!(fx, vec![update("tok", "<p>one</p>")]);
    assert_eq!(s.shown(), Shown::Opening, "the page waits for its first buffer");
    let fx = s.updated("tok", Ok(()));
    assert_eq!(fx, vec![Effect::Show { token: "tok".into(), reload: 0 }]);
    s
}

#[test]
fn html_files_and_their_modes() {
    assert!(is_html("/p/index.html"));
    assert!(is_html("C:\\p\\Page.HTM"));
    assert!(!is_html("/p/.html"));
    assert!(!is_html("/p/notes.md"));
    assert_eq!(Mode::default(), Mode::Split);
    assert_eq!(Mode::Split.on_phone(true), Mode::Preview);
    assert_eq!(Mode::Source.on_phone(true), Mode::Source);
    assert_eq!(Mode::ALL.map(Mode::label), ["Preview", "Split", "Source"]);
}

#[test]
fn the_page_path_encodes_the_entry_and_counts_reloads() {
    assert_eq!(encode_component("a b/c.html"), "a%20b%2Fc.html");
    assert_eq!(preview_src("t", "my page.html", 3), "/preview/t/my%20page.html?r=3");
}

#[test]
fn the_page_shows_the_unsaved_buffer_after_it_is_sent() {
    let s = open_session();
    assert_eq!(s.shown(), Shown::Open("/preview/tok/index.html?r=0".into()));
}

#[test]
fn an_edit_is_sent_after_a_pause_and_reloads_the_page() {
    let mut s = open_session();
    let (fx, wait) = s.tick(1000.0, 2, || unreachable!("not due yet"));
    assert!(fx.is_empty());
    assert_eq!(wait, Some(200.0));
    // Typing again restarts the pause.
    let (_, wait) = s.tick(1150.0, 3, || unreachable!("not due yet"));
    assert_eq!(wait, Some(200.0));
    let (fx, wait) = s.tick(1350.0, 3, || "<p>three</p>".into());
    assert_eq!(fx, vec![update("tok", "<p>three</p>")]);
    assert_eq!(wait, None);
    // One update at a time.
    let (fx, _) = s.tick(2000.0, 4, || unreachable!("one in flight"));
    assert!(fx.is_empty());
    assert_eq!(s.updated("tok", Ok(())), vec![Effect::Show { token: "tok".into(), reload: 1 }]);
}

#[test]
fn a_host_that_forgot_the_session_gets_a_new_one() {
    let mut s = open_session();
    s.tick(0.0, 2, String::new);
    let (fx, _) = s.tick(500.0, 2, || "x".into());
    assert_eq!(fx.len(), 1);
    let fx = s.updated("tok", Err("SESSION_NOT_FOUND".into()));
    assert_eq!(fx[1..], [Effect::Close { token: "tok".into() }, Effect::Open { generation: 1 }]);
    assert_eq!(s.shown(), Shown::Opening);
    // The late reply of the old generation closes what it opened.
    assert_eq!(s.opened(0, Ok(("old".into(), "i.html".into())), 2, "x".into()), vec![Effect::Close { token: "old".into() }]);
    assert_eq!(s.opened(1, Ok(("new".into(), "i.html".into())), 2, "x".into()), vec![update("new", "x")]);
}

#[test]
fn a_failed_open_shows_the_failure_and_reload_retries() {
    let (mut s, _) = Session::new();
    let fx = s.opened(0, Err("NOT_FOUND".into()), 1, String::new());
    assert!(matches!(fx[..], [Effect::Warn(_)]));
    assert_eq!(s.shown(), Shown::Failed);
    assert_eq!(s.reload(1, String::new()), vec![Effect::Open { generation: 1 }]);
    assert_eq!(s.generation(), 1);
}

#[test]
fn reload_resends_the_buffer_and_loads_the_page_again() {
    let mut s = open_session();
    assert_eq!(s.reload(1, "<p>one</p>".into()), vec![update("tok", "<p>one</p>")]);
    assert_eq!(s.updated("tok", Ok(())), vec![Effect::Show { token: "tok".into(), reload: 1 }]);
}

#[test]
fn closing_ends_the_host_session() {
    let s = open_session();
    assert_eq!(s.close(), vec![Effect::Close { token: "tok".into() }]);
    let (s, _) = Session::new();
    assert!(s.close().is_empty());
}

#[test]
fn a_refused_update_is_not_resent_until_the_buffer_changes() {
    let mut s = open_session();
    let (fx, _) = s.tick(1000.0, 2, || "<p>big</p>".into());
    assert!(fx.is_empty());
    let (fx, _) = s.tick(1200.0, 2, || "<p>big</p>".into());
    assert_eq!(fx, vec![update("tok", "<p>big</p>")]);
    let fx = s.updated("tok", Err("BUFFER_TOO_LARGE".into()));
    assert_eq!(fx, vec![Effect::Warn("html preview update failed: BUFFER_TOO_LARGE".into())]);
    assert_eq!(s.error(), Some("BUFFER_TOO_LARGE"), "the refusal is surfaced");
    // Polling with the same buffer sends nothing, however long it waits.
    for at in [1500.0, 5000.0, 60_000.0] {
        let (fx, wait) = s.tick(at, 2, || unreachable!("the refused buffer is not resent"));
        assert!(fx.is_empty());
        assert_eq!(wait, None);
    }
    // A change goes out after the pause; once it lands the error clears.
    let (fx, _) = s.tick(61_000.0, 3, || unreachable!("not due yet"));
    assert!(fx.is_empty());
    let (fx, _) = s.tick(61_200.0, 3, || "<p>small</p>".into());
    assert_eq!(fx, vec![update("tok", "<p>small</p>")]);
    assert_eq!(s.updated("tok", Ok(())), vec![Effect::Show { token: "tok".into(), reload: 1 }]);
    assert_eq!(s.error(), None);
}

#[test]
fn reload_resends_a_refused_buffer() {
    let mut s = open_session();
    let (_, _) = s.tick(1000.0, 2, || "x".into());
    let (fx, _) = s.tick(1200.0, 2, || "x".into());
    assert_eq!(fx.len(), 1);
    let _ = s.updated("tok", Err("READ_ERROR".into()));
    assert_eq!(s.reload(2, "x".into()), vec![update("tok", "x")]);
}
