use rune::{Cx, El, Env, Runtime, col};

use super::{Tone, toned_notice};

struct S;

/// An MCP probe error as the host words it: one long run with no space to break at.
const LONG: &str = "[rmcp::transport::worker::WorkerTransport<rmcp::transport::streamable_http_client::StreamableHttpClientWorker<reqwest::async_impl::client::Client>> error: Client error: error sending request for url (https://mcp.example.invalid/mcp)";

fn view(_: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    col().w_full().child(toned_notice(t, "notice", Tone::Danger, LONG))
}

#[test]
fn a_long_unbroken_error_wraps_inside_the_notice() {
    let mut rt = Runtime::new(S, view, (320.0, 400.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.016);
    }
    let elements = rt.elements();
    let notice = elements.iter().find(|e| e.key.as_deref() == Some("notice")).expect("the notice").rect;
    assert!(notice[3] > 100.0, "the run breaks over several lines instead of one clipped line: height {}", notice[3]);
    let right = notice[0] + notice[2];
    for e in elements.iter().filter(|e| e.rect[0] >= notice[0] && e.rect[1] >= notice[1]) {
        assert!(e.rect[0] + e.rect[2] <= right + 0.5, "{:?} ({:?}) runs past the notice's right edge {right}", e.key, e.rect);
    }
}

const SHORT: &str = "Conflicts with \"Rename file\".";

fn with_action(_: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let action = |key: &str| Some(rune::row().key(key.to_owned()).w(60.0).h(28.0));
    let long = super::toned_notice_with(t, "long", Tone::Danger, LONG, action("fix-long"));
    let short = super::toned_notice_with(t, "notice", Tone::Danger, SHORT, action("fix"));
    col().w_full().child(short).child(long)
}

#[test]
fn an_action_sits_at_the_notices_right_edge() {
    let mut rt = Runtime::new(S, with_action, (480.0, 200.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.016);
    }
    let elements = rt.elements();
    let rect = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    let (notice, fix) = (rect("notice"), rect("fix"));
    // `px-3` (the edge takes no layout room): the action ends 12 px inside the right edge,
    // centred on the notice's height (`self-center`).
    assert!(((notice[0] + notice[2]) - (fix[0] + fix[2]) - 12.0).abs() < 0.5, "notice {notice:?} action {fix:?}");
    let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.0;
    assert!((middle(fix) - middle(notice)).abs() < 0.5, "notice {notice:?} action {fix:?}");
    // One line stands at the button's height. Many keep their place at the top.
    let said = |words: &str| elements.iter().find(|e| e.text.as_deref() == Some(words)).expect("the words").rect;
    assert!((middle(said(SHORT)) - middle(fix)).abs() < 0.5, "{:?} beside {fix:?}", said(SHORT));
    assert!((said(LONG)[1] - rect("long")[1] - 10.0).abs() < 0.5, "{:?} in {:?}", said(LONG), rect("long"));
}
