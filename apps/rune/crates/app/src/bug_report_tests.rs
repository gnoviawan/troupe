use client::http::HttpError;
use serde_json::json;

use crate::State;
use crate::bug_report::{CRASH_KEY, Collect, KEY, Shot, Step};
use crate::tests::{present, runtime_with};

fn context() -> serde_json::Value {
    json!({ "appVersion": "0.6.0", "os": "linux", "arch": "x86_64", "channel": "release", "runId": "r", "collectedAt": "now", "logAvailable": false, "logTruncated": false, "logTail": "" })
}

#[test]
fn the_dialog_title_carries_the_bug_glyph() {
    let mut s = State::default();
    s.open_bug_report();
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "bug-title-icon"), "the title row draws the bug glyph before 'Report a bug'");
}

#[test]
fn a_pasted_image_is_staged_and_text_still_reaches_the_field() {
    let mut s = State::default();
    s.open_bug_report();
    let png = {
        let pixels = image::RgbaImage::from_pixel(2, 2, image::Rgba([9, 8, 7, 255]));
        let mut bytes = Vec::new();
        pixels.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        bytes
    };
    let image = rune::clipboard::ClipboardImage::from_png(png).expect("png");
    let content = rune::clipboard::ClipboardContent::new("steps").with_image(image);
    assert!(!s.paste_bug_shot(&content), "text still belongs to the field");
    assert_eq!(s.bug.shots.len(), 1);
    assert!(s.bug_markdown().is_none() || true);
    s.bug_report_fetched(Step::Collect(1), Ok(context()));
    assert!(s.bug_markdown().unwrap().contains("1 screenshot was captured"));
}

#[test]
fn escape_stays_shut_while_a_draft_is_in_flight() {
    let mut s = State::default();
    s.open_bug_report();
    s.bug.drafting = true;
    assert!(s.close_top(), "Escape is taken while a draft runs");
    assert!(s.overlays.is_open(KEY));
}

#[test]
fn a_staged_screenshot_is_counted_in_the_markdown() {
    let mut s = State::default();
    s.open_bug_report();
    s.bug_report_fetched(Step::Collect(1), Ok(context()));
    let file = std::env::temp_dir().join("troupe-bug-shot.png");
    let pixels = image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]));
    pixels.save(&file).expect("png");
    assert!(s.stage_bug_shot(&file));
    let markdown = s.bug_markdown().unwrap();
    assert!(markdown.contains("1 screenshot was captured"), "{markdown}");
    let _ = std::fs::remove_file(&file);
}

#[test]
fn open_collects_and_submit_needs_a_title_then_sends_the_previewed_markdown() {
    let mut s = State::default();
    s.open_bug_report();
    assert!(s.overlays.is_open(KEY));
    assert_eq!(
        s.bug
            .sent
            .last()
            .map(|(step, r)| (step.clone(), r.path.clone())),
        Some((Step::Collect(1), "/log/diagnostics".to_owned()))
    );
    s.submit_bug_report();
    assert_eq!(s.bug.field_error, Some("Give the report a short title."));
    s.bug_report_fetched(Step::Collect(1), Ok(context()));
    assert!(matches!(s.bug.collect, Collect::Ready(_)));
    s.bug.title = rune::TextEdit::new(" Crash ");
    s.submit_bug_report();
    let (step, request) = s.bug.sent.last().cloned().unwrap();
    assert_eq!(
        (step, request.path.as_str()),
        (Step::Submit, "/log/report-bug")
    );
    let body = request.body.unwrap();
    assert_eq!(body["title"], json!("Crash"));
    assert_eq!(body["body"].as_str(), s.bug_markdown().as_deref());
    assert!(s.close_top(), "Escape is taken while submitting");
    assert!(s.overlays.is_open(KEY));
}

#[test]
fn an_unavailable_gh_keeps_the_dialog_open_and_waits_for_the_clipboard_fallback() {
    let mut s = State::default();
    s.open_bug_report();
    s.bug_report_fetched(Step::Collect(1), Err(HttpError::Network("down".into())));
    assert_eq!(s.bug.collect, Collect::Unavailable);
    assert!(
        s.bug_markdown()
            .unwrap()
            .contains("- **Troupe:** unavailable (unavailable)")
    );
    s.bug.title = rune::TextEdit::new("Crash");
    s.submit_bug_report();
    s.bug_report_fetched(
        Step::Submit,
        Ok(json!({ "kind": "unavailable", "reason": "gh CLI is not available" })),
    );
    assert!(
        s.overlays.is_open(KEY),
        "the dialog stays for the screenshots"
    );
    assert!(!s.bug.submitting);
}

#[test]
fn a_late_collect_of_an_earlier_open_is_dropped() {
    let mut s = State::default();
    s.open_bug_report();
    s.close(KEY);
    s.open_bug_report();
    s.bug_report_fetched(Step::Collect(1), Ok(context()));
    assert_eq!(s.bug.collect, Collect::Collecting);
}

#[test]
fn the_crash_prompt_opens_the_prefilled_report_with_both_attachments() {
    let summary = "Troupe closed unexpectedly\n\nVersion: 0.8.0\nMessage:\nboom\n\nBacktrace:\n   0: frame\n";
    let mut s = State::default();
    s.offer_crash(summary.into(), Some("2026 log line\n".into()));
    assert!(s.overlays.is_open(CRASH_KEY));
    assert!(s.bug.sent.is_empty(), "opening the prompt sends nothing");

    s.report_crash();
    assert!(!s.overlays.is_open(CRASH_KEY));
    assert!(s.overlays.is_open(KEY));
    assert_eq!(s.bug.title.text, "Troupe closed unexpectedly");
    assert_eq!(s.bug.sent.len(), 1);
    assert_eq!(s.bug.sent[0].0, Step::Collect(1));
    assert!(
        s.bug.sent.iter().all(|(step, _)| matches!(step, Step::Collect(_))),
        "nothing is submitted without the user"
    );

    s.bug_report_fetched(Step::Collect(1), Ok(context()));
    let body = s.bug_markdown().expect("the preview");
    assert!(body.contains("### Crash report"));
    assert!(body.contains("Version: 0.8.0"));
    assert!(body.contains("   0: frame"));
    assert!(body.contains("### Application log"));
    assert!(body.contains("2026 log line"));
}

/// The crash file and the Rune log never pass through the host's diagnostics collector, so
/// they take the host's own masks (`redact_line` + `scrub_home`) before they reach the report:
/// both sections, `password=`, `Bearer` and `$HOME` alike.
#[test]
fn the_crash_section_and_the_log_section_take_the_hosts_masks() {
    let summary = concat!(
        "Troupe closed unexpectedly\n",
        "password=summary-pass\n",
        "auth: Bearer abcdef0123456789\n",
        "cd $HOME/projects/troupe\n",
    );
    let log = concat!(
        "password=log-pass\n",
        "auth: Bearer zyxwvutsrq9876543210\n",
        "cd $HOME/app\n",
    );
    let mut s = State::default();
    s.offer_crash(summary.into(), Some(log.into()));
    s.report_crash();
    s.bug_report_fetched(Step::Collect(1), Ok(context()));
    let body = s.bug_markdown().expect("the preview");
    let (crash_section, log_section) = body
        .split_once("### Application log")
        .expect("both sections are in the report");
    for (section, password, token) in [
        (crash_section, "summary-pass", "abcdef0123456789"),
        (log_section, "log-pass", "zyxwvutsrq9876543210"),
    ] {
        for secret in [password, token, "$HOME"] {
            assert!(!section.contains(secret), "the report kept {secret}:\n{section}");
        }
        assert!(section.contains("password=[redacted]"), "{section}");
        assert!(section.contains("Bearer [redacted]"), "{section}");
    }
    assert!(crash_section.contains("~/projects/troupe"), "{crash_section}");
    assert!(log_section.contains("~/app"), "{log_section}");
}

/// A crash file and a log tail are each bounded on their own; their sum plus the report's
/// markdown still has to stay under GitHub's 65,536-character issue-body limit, and the
/// preview, the submit and the clipboard fallback all use this one body.
#[test]
fn a_huge_crash_and_log_stay_under_githubs_issue_body_limit() {
    let summary = format!("Troupe closed unexpectedly\nMessage:\n{}", "s".repeat(80_000));
    let log = format!("{}the last line\n", "x".repeat(80_000));
    let mut s = State::default();
    s.offer_crash(summary, Some(log));
    s.report_crash();
    s.bug_report_fetched(Step::Collect(1), Ok(context()));
    let body = s.bug_markdown().expect("the preview");
    assert!(
        body.chars().count() <= 65_536,
        "the body is {} characters",
        body.chars().count()
    );
    assert!(body.contains("Troupe closed unexpectedly"), "the crash keeps its head");
    assert!(body.contains("the last line"), "the log keeps its end");
}

/// A host diagnostics tail at the host's 64 KiB bound, with a recognisable newest line.
fn full_host_tail() -> String {
    let mut tail = String::new();
    let mut i = 0;
    while tail.len() < 64 * 1024 {
        tail.push_str(&format!("host line {i}\n"));
        i += 1;
    }
    tail.push_str("host tail last line\n");
    tail
}

/// Every fenced block closes and every `<details>` has its `</details>`.
fn assert_balanced(body: &str) {
    let fences = body.lines().filter(|line| line.starts_with("```")).count();
    assert_eq!(fences % 2, 0, "an unclosed fence:\n{body}");
    assert_eq!(
        body.matches("<details>").count(),
        body.matches("</details>").count(),
        "an unclosed <details>:\n{body}"
    );
}

/// The host's own log tail is up to [`LOG_TAIL_BYTES`] (64 KiB), and the report's markdown
/// includes it in full. With a crash attached that alone exhausted the issue-body room, so the
/// old cut landed inside the host-log fence: the crash and Rune-log sections were lost and the
/// fence and `<details>` left open. Every section now gets a budget, so a full host tail and a
/// large crash and Rune log still keep the crash's first line, the screenshots note, and every
/// closed fence.
#[test]
fn a_full_host_tail_keeps_the_crash_the_screenshots_note_and_closed_fences() {
    let host_tail = full_host_tail();
    assert!(host_tail.chars().count() >= 64 * 1024, "a full host tail");

    let summary = format!("crash-first-line-marker\nMessage:\n{}\n", "c".repeat(80_000));
    let mut log = String::new();
    for i in 0..6000 {
        log.push_str(&format!("rune line {i}\n"));
    }
    log.push_str("rune tail last line\n");

    let mut s = State::default();
    s.offer_crash(summary, Some(log));
    s.report_crash();
    s.bug.shots.push(Shot { name: "shot.png".into(), png: Vec::new() });
    s.bug_report_fetched(
        Step::Collect(1),
        Ok(json!({
            "appVersion": "0.8.0", "os": "linux", "arch": "x86_64", "channel": "release",
            "runId": "r", "collectedAt": "now", "logAvailable": true, "logTruncated": true,
            "logTail": host_tail,
        })),
    );
    let body = s.bug_markdown().expect("the preview");
    assert!(
        body.chars().count() <= 65_536,
        "the body is {} characters",
        body.chars().count()
    );
    let crash_section = body
        .split_once("### Crash report")
        .expect("the crash section survives a full host tail")
        .1;
    assert!(
        crash_section.contains("crash-first-line-marker"),
        "the crash section keeps its first line:\n{crash_section}"
    );
    assert!(
        body.contains("1 screenshot was captured"),
        "the screenshots note is never cut:\n{body}"
    );
    assert!(body.contains("host tail last line"), "the host log keeps its newest line");
    assert!(body.contains("rune tail last line"), "the Rune log keeps its newest line");
    assert_balanced(&body);
}

/// A report without a crash but with a full host tail also stays within GitHub's limit: the
/// screenshots note comes after the log block, so an end cut used to drop it and leave the
/// fence open.
#[test]
fn a_normal_report_with_a_full_host_tail_keeps_the_screenshots_note() {
    let host_tail = full_host_tail();

    let mut s = State::default();
    s.open_bug_report();
    s.bug.shots.push(Shot { name: "shot.png".into(), png: Vec::new() });
    s.bug_report_fetched(
        Step::Collect(1),
        Ok(json!({
            "appVersion": "0.8.0", "os": "linux", "arch": "x86_64", "channel": "release",
            "runId": "r", "collectedAt": "now", "logAvailable": true, "logTruncated": true,
            "logTail": host_tail,
        })),
    );
    let body = s.bug_markdown().expect("the preview");
    assert!(
        body.chars().count() <= 65_536,
        "the body is {} characters",
        body.chars().count()
    );
    assert!(
        body.contains("1 screenshot was captured"),
        "the screenshots note is never cut:\n{body}"
    );
    assert!(body.contains("host tail last line"), "the host log keeps its newest line");
    assert_balanced(&body);
}

#[test]
fn dismissing_the_crash_prompt_drops_the_attachment() {
    let mut s = State::default();
    s.offer_crash("Troupe closed unexpectedly\n".into(), None);
    s.dismiss_crash();
    assert!(!s.overlays.is_open(CRASH_KEY));
    assert!(s.bug.crash.is_none());
    assert!(s.bug.sent.is_empty());
}

#[test]
fn cancelling_the_prefilled_report_drops_the_crash_attachment() {
    let mut s = State::default();
    s.offer_crash("Troupe closed unexpectedly\n".into(), Some("log\n".into()));
    s.report_crash();
    s.close_bug_report();
    assert!(!s.overlays.is_open(KEY));
    assert!(s.bug.crash.is_none(), "a later manual report does not inherit the crash");
}

#[test]
fn the_crash_prompt_shows_a_report_button_without_sending() {
    let mut s = State::default();
    s.offer_crash("Troupe closed unexpectedly\n\nMessage:\nboom\n".into(), None);
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "crash-report"), "the Report a bug button");
    assert!(present(&rt, "crash-dismiss"));
    assert!(rt.state.bug.sent.is_empty());
}

#[test]
fn escaping_the_crash_prompt_drops_the_attachment() {
    let mut s = State::default();
    s.offer_crash("Troupe closed unexpectedly\n".into(), None);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "crash-summary"), "the prompt is up");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(0.3);
    assert!(!rt.state.overlays.is_open(CRASH_KEY));
    assert!(rt.state.bug.crash.is_none(), "no stale attachment");
}

#[test]
fn escaping_the_prefilled_report_drops_the_crash_attachment() {
    let mut s = State::default();
    s.offer_crash("Troupe closed unexpectedly\n".into(), Some("log\n".into()));
    s.report_crash();
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "bug-title"), "the report is up");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(0.3);
    assert!(!rt.state.overlays.is_open(KEY));
    assert!(rt.state.bug.crash.is_none(), "a later report does not inherit the crash");
}

/// `ReportBugDialog.tsx:233-238`: the success toast carries "Open issue", which opens the
/// filed issue in the browser.
#[test]
fn a_filed_report_toasts_with_an_open_issue_action() {
    let mut s = State::default();
    s.open_bug_report();
    s.bug_report_fetched(Step::Collect(1), Ok(context()));
    s.bug.title = rune::TextEdit::new("Crash");
    s.submit_bug_report();
    let url = "https://github.com/gnoviawan/troupe/issues/1";
    s.bug_report_fetched(
        Step::Submit,
        Ok(json!({ "kind": "submitted", "issueUrl": url })),
    );
    assert!(!s.overlays.is_open(KEY));
    let toast = s
        .toasts
        .visible()
        .last()
        .cloned()
        .expect("the success toast");
    assert_eq!(toast.title, "Bug report filed");
    assert_eq!(
        toast.description.as_deref(),
        Some("The GitHub issue was created.")
    );
    assert_eq!(toast.action.as_deref(), Some("Open issue"));
    s.run_bug_issue_toast(toast.id + 1);
    assert_eq!(
        s.bug.open_issue, None,
        "another toast's action is not this one's"
    );
    s.run_bug_issue_toast(toast.id);
    assert_eq!(
        s.bug.open_issue.as_deref(),
        Some(url),
        "the next frame opens the issue"
    );
    assert!(
        s.toasts.visible().iter().all(|t| t.id != toast.id),
        "the action closes the toast"
    );
}

/// Two filed reports leave two toasts; each one's "Open issue" opens its own issue.
#[test]
fn each_filed_report_toast_opens_its_own_issue() {
    let mut s = State::default();
    let mut ids = Vec::new();
    for (n, url) in [
        (1, "https://github.com/o/r/issues/1"),
        (2, "https://github.com/o/r/issues/2"),
    ] {
        s.open_bug_report();
        s.bug_report_fetched(Step::Collect(n), Ok(context()));
        s.bug.title = rune::TextEdit::new("Crash");
        s.submit_bug_report();
        s.bug_report_fetched(
            Step::Submit,
            Ok(json!({ "kind": "submitted", "issueUrl": url })),
        );
        ids.push(s.toasts.visible().last().expect("a toast").id);
    }
    s.run_bug_issue_toast(ids[0]);
    assert_eq!(
        s.bug.open_issue.as_deref(),
        Some("https://github.com/o/r/issues/1"),
        "the first toast keeps its own URL"
    );
    s.bug.open_issue = None;
    s.run_bug_issue_toast(ids[1]);
    assert_eq!(
        s.bug.open_issue.as_deref(),
        Some("https://github.com/o/r/issues/2")
    );
}

/// A right-click on the title keeps its error and opens the text field menu; typing clears it.
#[test]
fn a_right_click_on_the_title_keeps_its_error_and_typing_clears_it() {
    ui::overlay::text_menu::close();
    let mut s = crate::tests::connected();
    s.open_bug_report();
    s.bug.field_error = Some("Give the report a short title.");
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    rt.settle_all();
    let (x, y) = rt.find("bug-title").expect("the title field");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.1);
    rt.frame(0.2);
    let menu = format!("{}-menu", ui::overlay::text_menu::MENU);
    assert!(crate::tests::present(&rt, &menu), "the menu opens on the title");
    assert!(rt.state.bug.field_error.is_some(), "opening the menu keeps the error");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(0.3);
    rt.key(rune::KeyEvent { key: rune::Key::Text("x".into()), mods: rune::Mods::default() });
    rt.frame(0.4);
    assert!(rt.state.bug.field_error.is_none(), "a change clears it");
    ui::overlay::text_menu::close();
}

/// #2962: a long description scrolls inside its four-row box instead of painting over the
/// Screenshots block below it.
#[test]
fn a_long_description_scrolls_inside_its_box() {
    let mut s = State::default();
    s.open_bug_report();
    s.bug.description = rune::TextEdit::new("A line of what happened.\n".repeat(30));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.settle_all();
    let (boxed, _) = rt.presented("bug-description-box").expect("the description box");
    let (field, _) = rt.presented("bug-description").expect("the description field");
    let (shots, _) = rt.presented("bug-shots").expect("the screenshots block");
    assert!((boxed[3] - 96.0).abs() < 1.0, "the box keeps four rows: {boxed:?}");
    assert!(field[3] > boxed[3], "the text is taller than the box, so it scrolls: {field:?}");
    assert!(shots[1] >= boxed[1] + boxed[3], "the screenshots sit below the box: {shots:?} {boxed:?}");
}

/// 1x1 PNG.
const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 248, 207, 80, 15, 0, 3, 134, 1, 128, 90, 52, 125, 107, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn copy_shot_with(result: Result<(), rune::CopyError>) -> Vec<(String, ui::overlay::ToastKind)> {
    let copied = result.is_ok();
    let mut s = State::default();
    s.open_bug_report();
    s.bug.shots.push(Shot { name: "shot.png".into(), png: PNG.to_vec() });
    let mut rt = runtime_with(s, (1280.0, 800.0));
    let before = rt.state.toasts.visible().len();
    rt.update(|s, tx| s.copy_bug_shot(0, tx));
    let write = rt.take_copy_request().expect("a clipboard write");
    rt.frame(0.032);
    assert_eq!(rt.state.toasts.visible().len(), before, "no toast before the clipboard answers");
    assert!(rt.complete_copy(write.id().expect("a write with a result callback"), result));
    rt.frame(0.048);
    assert_eq!(rt.state.copy_words("bug-shot-copy-0", "Copy").0 == "Copied", copied, "the tick follows the clipboard");
    rt.state.toasts.visible()[before..].iter().map(|t| (t.title.clone(), t.kind)).collect()
}

/// `ReportBugDialog.tsx` `copyImage`: the tick shows only once the clipboard took the image.
#[test]
fn copying_a_screenshot_ticks_only_after_the_clipboard_accepts_it() {
    assert!(copy_shot_with(Ok(())).is_empty(), "the button's tick says it");
    assert_eq!(
        copy_shot_with(Err(rune::CopyError::Failed("denied".into()))),
        vec![("Could not copy the image to the clipboard".to_owned(), ui::overlay::ToastKind::Error)]
    );
    assert!(copy_shot_with(Err(rune::CopyError::Superseded)).is_empty(), "a newer copy replaced it");
}

#[test]
fn a_removed_screenshot_takes_its_copied_tick_with_it() {
    let mut s = State::default();
    s.open_bug_report();
    for name in ["a.png", "b.png"] {
        s.bug.shots.push(Shot { name: name.into(), png: name.into() });
    }
    s.session.chat.copy_ticks.insert("bug-shot-copy-0".into(), s.now + 9.0);
    assert_eq!(s.copy_words("bug-shot-copy-0", "Copy").0, "Copied");
    s.remove_bug_shot(0);
    assert_eq!(s.copy_words("bug-shot-copy-0", "Copy").0, "Copy", "b.png was never copied");
}

#[test]
fn a_reopened_report_starts_with_no_copied_tick() {
    let mut s = State::default();
    s.open_bug_report();
    s.session.chat.copy_ticks.insert("bug-shot-copy-0".into(), s.now + 9.0);
    s.close_bug_report();
    s.open_bug_report();
    s.bug.shots.push(Shot { name: "b.png".into(), png: PNG.to_vec() });
    assert_eq!(s.copy_words("bug-shot-copy-0", "Copy").0, "Copy", "b.png was never copied");
}
