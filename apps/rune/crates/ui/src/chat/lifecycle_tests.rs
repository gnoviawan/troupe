use rune::{Env, Runtime};

use super::update_cta;

struct S {
    busy: bool,
    phone: bool,
    pressed: u32,
}

fn view(s: &S, _: &mut rune::Cx<S>) -> rune::El {
    let t = theme::tokens("termul", true);
    let label = if s.busy { "Updating…" } else { "Update to v0.18" };
    rune::row().child(update_cta(t, "cta".into(), label, "Update Codex to v0.18", s.busy, s.phone, |s: &mut S| s.pressed += 1))
}

/// The button after a press on it.
fn pressed(busy: bool, phone: bool) -> (Runtime<S>, rune::ElementInfo) {
    let mut rt = Runtime::new(S { busy, phone, pressed: 0 }, view, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("cta").expect("the button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let cta = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("cta")).expect("the button");
    (rt, cta)
}

#[test]
fn an_agent_update_is_a_plain_button_that_waits_while_it_runs() {
    let c = &theme::tokens("termul", true).colors;
    let (rt, cta) = pressed(false, false);
    assert_eq!((cta.role, cta.label.as_deref(), rt.state.pressed), ("button", Some("Update Codex to v0.18"), 1));
    assert!(cta.radius <= 8.0, "a rounded rectangle, not a pill: {}", cta.radius);
    let label = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Update to v0.18")).expect("its words");
    assert!(label.rect[0] - cta.rect[0] <= 32.0, "one glyph before the words, and no empty slot: {:?} in {:?}", label.rect, cta.rect);
    assert_ne!(cta.fill, c.connection.alpha(0.15));
    let (rt, cta) = pressed(true, false);
    assert_eq!((cta.disabled, rt.state.pressed), (true, 0), "one update at a time");
    let shown = rt.elements();
    assert!(shown.iter().any(|e| e.text.as_deref() == Some("Updating…")) && shown.iter().any(|e| e.loop_phase.is_some()), "it says so beside a spinner");
    assert!(pressed(false, true).1.target[3] >= 44.0);
}
