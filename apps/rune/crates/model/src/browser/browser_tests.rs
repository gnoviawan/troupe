use super::*;

#[test]
fn url_normalization_and_display_match_react() {
    assert_eq!(normalize_browser_input_url("  "), None);
    assert_eq!(
        normalize_browser_input_url("http://127.0.0.1:8199/test"),
        Some("http://127.0.0.1:8199/test".into())
    );
    assert_eq!(
        normalize_browser_input_url("localhost:3000/app"),
        Some("http://localhost:3000/app".into())
    );
    assert_eq!(
        normalize_browser_input_url(":5173/docs"),
        Some("http://localhost:5173/docs".into())
    );
    assert_eq!(
        normalize_browser_input_url("example.com/a?b=1"),
        Some("https://example.com/a?b=1".into())
    );
    assert_eq!(
        normalize_browser_input_url("about:blank"),
        Some("about:blank".into())
    );

    let parts = split_display_url("https://example.com:8443/path?x=1#h").unwrap();
    assert_eq!(parts.scheme, "https://");
    assert_eq!(parts.host, "example.com:8443");
    assert_eq!(parts.path, "/path?x=1#h");
    assert!(parts.is_https);

    let root = split_display_url("http://localhost:3000/").unwrap();
    assert_eq!(root.path, "");
    assert!(!root.is_https);

    assert_eq!(
        parse_localhost_port("http://127.0.0.1:8199/"),
        Some(("127.0.0.1:8199".into(), 8199))
    );
    assert_eq!(parse_localhost_port("https://example.com"), None);
}

#[test]
fn zoom_and_viewport_helpers_match_react() {
    assert_eq!(clamp_browser_zoom(0.1), 0.5);
    assert_eq!(clamp_browser_zoom(4.0), 2.0);
    assert_eq!(clamp_browser_zoom(f64::NAN), 1.0);
    assert_eq!(next_zoom_step(1.0, true), 1.1);
    assert_eq!(next_zoom_step(1.0, false), 0.9);
    assert_eq!(next_zoom_step(2.0, true), 2.0);
    assert_eq!(next_zoom_step(0.5, false), 0.5);

    assert_eq!(
        resolve_viewport_dimensions(ViewportPreset::Mobile, ViewportOrientation::Portrait, None),
        ViewportDimensions {
            target_width: Some(390),
            target_height: Some(844),
        }
    );
    assert_eq!(
        resolve_viewport_dimensions(
            ViewportPreset::Tablet,
            ViewportOrientation::Landscape,
            Some(900)
        ),
        ViewportDimensions {
            target_width: Some(900),
            target_height: Some(768),
        }
    );
}

#[test]
fn session_and_control_stores_handle_lifecycle() {
    let mut s = SessionState::default();
    step_session(
        &mut s,
        SessionEvent::CreateTab("t1".into(), "http://127.0.0.1:8199/".into()),
        1000,
    );
    assert_eq!(s.tabs["t1"].display_title(), "127.0.0.1:8199");
    assert_eq!(s.recent_urls.len(), 1);

    step_session(
        &mut s,
        SessionEvent::ApplyView(BrowserTabView {
            tab_id: "t1".into(),
            url: "http://127.0.0.1:8199/page".into(),
            title: "Local Demo".into(),
            loading: false,
            agent_controlled: true,
            epoch: Some(2),
            dialog: None,
        }),
        2000,
    );
    assert_eq!(s.tabs["t1"].display_title(), "Local Demo");
    assert_eq!(s.tabs["t1"].agent_controlled, Some(true));

    step_session(&mut s, SessionEvent::SetCrashed("t1".into(), true), 3000);
    assert!(s.tabs["t1"].crashed);

    let mut c = ControlState::default();
    step_control(
        &mut c,
        ControlEvent::TrackAgentTab("t1".into(), "s1".into()),
    );
    assert!(c.session_drives_browser("s1"));
    step_control(&mut c, ControlEvent::SetStopped("s1".into(), true));
    assert!(c.is_session_stopped("s1"));
    step_control(&mut c, ControlEvent::ForgetSession("s1".into()));
    assert!(!c.session_drives_browser("s1"));
    assert!(!c.is_session_stopped("s1"));
}

#[test]
fn policy_failure_copy_matches_known_reasons() {
    let f = parse_policy_failure("invalid_params", "invalid_origin: bad url");
    assert_eq!(f.reason.as_deref(), Some("invalid_origin"));
    assert!(describe_failure(&f).contains("https://example.com"));
}

#[test]
fn tab_view_carries_an_open_page_dialog_and_drops_answered_ones() {
    let mut state = SessionState::default();
    step_session(
        &mut state,
        SessionEvent::CreateTab("t".into(), "https://a.test/".into()),
        1,
    );
    let view = |dialog: serde_json::Value| {
        serde_json::from_value::<BrowserTabView>(serde_json::json!({
            "tabId": "t", "url": "https://a.test/", "title": "", "loading": false,
            "agentControlled": false, "epoch": 1, "dialog": dialog
        }))
        .unwrap()
    };
    // The host's DialogView spells `default_text` in snake case.
    let open = view(serde_json::json!({
        "kind": "prompt", "message": "Name?", "default_text": "Ada", "state": "open"
    }));
    step_session(&mut state, SessionEvent::ApplyView(open), 2);
    let dialog = state.tabs["t"].dialog.clone().expect("dialog shown");
    assert_eq!(dialog.kind, BrowserDialogKind::Prompt);
    assert_eq!(dialog.default_text, "Ada");

    let answered =
        view(serde_json::json!({ "kind": "prompt", "message": "Name?", "state": "accepted" }));
    step_session(&mut state, SessionEvent::ApplyView(answered), 3);
    assert!(state.tabs["t"].dialog.is_none());

    let before_unload = view(serde_json::json!({ "kind": "beforeunload", "message": "" }));
    step_session(&mut state, SessionEvent::ApplyView(before_unload), 4);
    assert_eq!(
        state.tabs["t"].dialog.as_ref().unwrap().kind,
        BrowserDialogKind::BeforeUnload
    );
    assert_eq!(
        dialog_title(BrowserDialogKind::BeforeUnload, "a.test"),
        "Leave this page?"
    );
    assert_eq!(
        dialog_title(BrowserDialogKind::Confirm, "a.test"),
        "a.test says"
    );
    assert_eq!(dialog_title(BrowserDialogKind::Alert, ""), "This page says");
}

#[test]
fn find_status_counts_and_reports_empty_searches() {
    assert_eq!(find_status(0, 0, false), "");
    assert_eq!(find_status(0, 0, true), "No results");
    assert_eq!(find_status(3, 12, true), "3/12");
    assert_eq!(find_status(9, 4, true), "4/4");
}

#[test]
fn chosen_files_resolve_against_the_project_root() {
    assert_eq!(
        resolve_chosen_files("/work/demo/", " docs/a.pdf, ./b.png\n/abs/c.txt ,, "),
        vec!["/work/demo/docs/a.pdf", "/work/demo/b.png", "/abs/c.txt"]
    );
    assert_eq!(
        resolve_chosen_files(r"C:\work\demo", r"a.txt, D:\x.txt"),
        vec![r"C:\work\demo\a.txt", r"D:\x.txt"]
    );
    assert!(resolve_chosen_files("/work", " , \n").is_empty());
}

#[test]
fn recent_age_matches_start_page_buckets() {
    let now = 10 * 24 * 60 * 60 * 1000;
    assert_eq!(super::format_recent_age(now, now - 20_000), "now");
    assert_eq!(super::format_recent_age(now, now - 5 * 60_000), "5m ago");
    assert_eq!(super::format_recent_age(now, now - 3 * 3_600_000), "3h ago");
    assert_eq!(
        super::format_recent_age(now, now - 2 * 86_400_000),
        "2d ago"
    );
}

#[test]
fn debug_console_keeps_the_newest_rows() {
    let mut rows = Vec::new();
    for n in 0..100 {
        super::push_debug_row(&mut rows, n);
    }
    assert_eq!(rows.len(), super::DEBUG_CONSOLE_ROWS);
    assert_eq!(rows.first(), Some(&20));
    assert_eq!(rows.last(), Some(&99));
}

#[test]
fn annotate_state_and_numbering_match_react() {
    let mut s = SessionState::default();
    step_session(
        &mut s,
        SessionEvent::CreateTab("t".into(), "https://a.test/".into()),
        1,
    );
    step_session(&mut s, SessionEvent::SetAnnotateMode("t".into(), true), 2);
    step_session(
        &mut s,
        SessionEvent::SetAnnotateTool("t".into(), AnnotateTool::ScreenshotArea),
        3,
    );
    step_session(
        &mut s,
        SessionEvent::SetStandaloneScreenshotArea("t".into(), true),
        4,
    );
    assert!(s.tabs["t"].annotate_mode);
    assert_eq!(s.tabs["t"].annotate_tool, AnnotateTool::ScreenshotArea);
    assert!(s.tabs["t"].standalone_screenshot_area);
    step_session(&mut s, SessionEvent::SetAnnotateMode("t".into(), false), 5);
    assert_eq!(s.tabs["t"].annotate_tool, AnnotateTool::Comment);
    assert!(!s.tabs["t"].standalone_screenshot_area);

    assert_eq!(
        step_session(&mut s, SessionEvent::BumpScreenshotAreaToken("t".into()), 6),
        Some(serde_json::json!(1))
    );
    assert_eq!(
        step_session(&mut s, SessionEvent::ToggleAnimationsPaused("t".into()), 7),
        Some(serde_json::json!(true))
    );
    assert_eq!(
        step_session(&mut s, SessionEvent::TogglePinsHidden("t".into()), 8),
        Some(serde_json::json!(true))
    );

    let item = |id: &str, comment: &str| PendingAnnotationItem {
        id: id.into(),
        kind: AnnotationKind::Feedback,
        element: "button".into(),
        element_path: "main > button".into(),
        comment: comment.into(),
        ..Default::default()
    };
    step_session(
        &mut s,
        SessionEvent::AddPendingAnnotation("t".into(), item("a", "first")),
        9,
    );
    step_session(
        &mut s,
        SessionEvent::AddPendingAnnotation("t".into(), item("b", "second")),
        10,
    );
    step_session(
        &mut s,
        SessionEvent::RemovePendingAnnotations("t".into(), vec!["a".into()]),
        11,
    );
    assert_eq!(s.tabs["t"].pending_annotations.len(), 1);
    assert_eq!(s.tabs["t"].pending_annotations[0].num, 1);
    assert_eq!(s.tabs["t"].pending_annotations[0].id, "b");
}

#[test]
fn annotations_clear_on_page_change_and_epoch_change() {
    let mut s = SessionState::default();
    step_session(
        &mut s,
        SessionEvent::CreateTab("t".into(), "https://a.test/one".into()),
        1,
    );
    step_session(
        &mut s,
        SessionEvent::AddPendingAnnotation(
            "t".into(),
            PendingAnnotationItem {
                id: "a".into(),
                kind: AnnotationKind::Feedback,
                element: "button".into(),
                element_path: "button".into(),
                comment: "note".into(),
                ..Default::default()
            },
        ),
        2,
    );
    step_session(
        &mut s,
        SessionEvent::SetRulerGuides(
            "t".into(),
            vec![RulerGuideItem {
                id: "g".into(),
                axis: RulerAxis::Vertical,
                position_px: 10.0,
                delta_px: None,
                target_selector: None,
                commented: false,
            }],
        ),
        3,
    );
    step_session(
        &mut s,
        SessionEvent::UpdateUrl("t".into(), "https://a.test/two".into()),
        4,
    );
    assert!(s.tabs["t"].pending_annotations.is_empty());
    assert!(s.tabs["t"].ruler_guides.is_empty());
}

#[test]
fn annotation_clipboard_markdown_matches_react() {
    let items = vec![
        PendingAnnotationItem {
            id: "a".into(),
            num: 1,
            kind: AnnotationKind::Feedback,
            element: "button.primary".into(),
            element_path: "main > button.primary".into(),
            comment: "Move this left".into(),
            delta_px: Some(-2.0),
            ..Default::default()
        },
        PendingAnnotationItem {
            id: "r".into(),
            num: 2,
            kind: AnnotationKind::Measurement,
            element: "Spacing".into(),
            element_path: "main".into(),
            comment: "Use this gap".into(),
            axis: Some(RulerAxis::Vertical),
            gap_px: Some(24.0),
            ..Default::default()
        },
    ];
    let guides = vec![
        RulerGuideItem {
            id: "g1".into(),
            axis: RulerAxis::Vertical,
            position_px: 100.0,
            delta_px: Some(3.0),
            target_selector: Some("main".into()),
            commented: false,
        },
        RulerGuideItem {
            id: "g2".into(),
            axis: RulerAxis::Vertical,
            position_px: 140.0,
            delta_px: None,
            target_selector: None,
            commented: false,
        },
        RulerGuideItem {
            id: "g3".into(),
            axis: RulerAxis::Vertical,
            position_px: 200.0,
            delta_px: None,
            target_selector: None,
            commented: true,
        },
    ];
    let md = format_annotations_for_clipboard("http://localhost:3000", &items, &guides);
    assert!(md.contains("Page annotations (4 items) on http://localhost:3000:"));
    assert!(md.contains("1. [Element] `main > button.primary` (-2px off)\n   Move this left"));
    assert!(md.contains("2. [Ruler vertical 24px] `main`\n   Use this gap"));
    assert!(md.contains("3. [Guide vertical x = 100px] near `main` (+3px off)"));
    assert!(md.contains("4. [Guide vertical x = 140px]"));
    assert!(!md.contains("200px]"));
    assert!(md.contains("- x 100px → 140px: 40px"));
    assert_eq!(copyable_ruler_guides(&guides).len(), 2);
}
