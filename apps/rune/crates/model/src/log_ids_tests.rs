use super::{redact_in, redact_session_id};

#[path = "log_scan.rs"]
mod log_scan;

#[test]
fn an_id_is_cut_to_its_first_eight_characters() {
    assert_eq!(redact_session_id("0197a3c1-secret-name"), "0197a3c1…");
    assert_eq!(redact_session_id("日本語のチャットです"), "日本語のチャット…");
    assert_eq!(redact_session_id("chat-1"), "chat-1");
    assert_eq!(redact_session_id("12345678"), "12345678");
}

#[test]
fn an_id_in_an_error_is_cut_too() {
    let error = "no session 0197a3c1-secret-name (0197a3c1-secret-name)";
    assert_eq!(redact_in(error, "0197a3c1-secret-name"), "no session 0197a3c1… (0197a3c1…)");
    assert_eq!(redact_in(error, ""), error);
}

/// The end of this log goes into public bug reports. The scan reads the source, so a new line that names a whole chat id
/// fails here and not in a report.
#[test]
fn no_log_line_of_the_client_names_a_whole_chat_id() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let scan = log_scan::whole_ids(&crates, &["session", "chat", "sid"]);
    assert!(scan.lines > 300, "the log lines are found: {}", scan.lines);
    assert_eq!(scan.whole, Vec::<String>::new(), "pass these through redact_session_id");
}

#[test]
fn the_scan_tells_a_whole_id_from_a_cut_one() {
    let whole = |line: &str| !log_scan::whole_ids_in(line, &["session"]).is_empty();
    for bad in [
        r#"log::info!("open {session_id}");"#,
        r#"log::info!("open {}", read.chat_id);"#,
        r#"log::warn!("open {}: {e}", session_id.0);"#,
        r#"log::warn!("a (b {session})");"#,
        r#"tracing::warn!(session_id = %sid.session_id, "refused");"#,
        r#"warn!(session_id, "refused");"#,
        r##"log::info!(r#"open "{session_id}""#);"##,
        r#"log::info!(r"open {session_id}");"#,
        r##"log::info!(r#"open ") {session_id}"#);"##,
        r#"log::info!(r"a\", r"{session_id}");"#,
        r#"log::info!("{} files in {}", files.len(), self.host.key());"#,
        "info!(\n    \"open {} of {}\",\n    &chat_id.clone(),\n    host\n);",
    ] {
        assert!(whole(bad), "{bad}");
    }
    for good in [
        r#"log::info!("open {session_id}", session_id = redact_session_id(&session_id));"#,
        r#"log::info!("open {}", crate::logging::redact_session_id(&read.chat_id));"#,
        r#"log::info!("{sessions} chats, session_id is missing");"#,
        r#"log::warn!("failed: {}", scrub(&error, &session_id));"#,
        r#"let session_id = open(session_id);"#,
        r##"log::info!(r#"a "quoted" word"#); open("{session_id}");"##,
        r#"log::info!("{} files in {}", files.len(), host.log_key());"#,
        r#"let session = redact_session_id(&id); log::info!("open {session}");"#,
    ] {
        assert!(!whole(good), "{good}");
    }
}
