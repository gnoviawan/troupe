//! The three older-page lines, and Try again asking for the page again.

use model::acp::Event;
use rune::{Cx, El, Env, Runtime};

use super::older_status::{self, OlderBanner};

struct S {
    kind: OlderBanner,
    retries: usize,
}

fn on_step(s: &mut S, event: Event) {
    if matches!(event, Event::LoadOlderMessages(_, 50)) {
        s.retries += 1;
    }
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    older_status::banner(theme::tokens("termul", true), s.kind, "c1", on_step)
}

fn show(kind: OlderBanner) -> Runtime<S> {
    let mut rt = Runtime::new(
        S { kind, retries: 0 },
        view,
        (800.0, 200.0),
        Env::new(true, 1.0),
    );
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn has_text(rt: &Runtime<S>, value: &str) -> bool {
    rt.elements().into_iter().any(|element| {
        !element.exiting
            && (element.text.as_deref() == Some(value) || element.label.as_deref() == Some(value))
    })
}

#[test]
fn the_three_older_page_lines() {
    assert!(has_text(
        &show(OlderBanner::Loading),
        "Loading earlier messages"
    ));
    assert!(has_text(&show(OlderBanner::Start), "Start of this chat"));
    assert!(has_text(
        &show(OlderBanner::Error),
        "Earlier messages did not load."
    ));
    assert!(has_text(&show(OlderBanner::Error), "Try again"));
}

#[test]
fn try_again_asks_for_the_page() {
    let mut rt = show(OlderBanner::Error);
    let (x, y) = rt
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.label.as_deref() == Some("Try again"))
        .map(|element| {
            (
                element.rect[0] + element.rect[2] / 2.0,
                element.rect[1] + element.rect[3] / 2.0,
            )
        })
        .expect("Try again");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.retries, 1);
}
