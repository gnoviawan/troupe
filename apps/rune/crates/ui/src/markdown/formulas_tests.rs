use std::time::{Duration, Instant};

use rune::{Color, Cx, El, Env, Runtime, col};

use super::{formula, repaired, unmarked};
use crate::markdown::{Formulas, Hooks, probe};
use crate::type_::TEXT_SM;

/// Each pair as the published library's `unescapeControls` answers it.
#[test]
fn commands_a_string_swallowed_come_back() {
    let pairs = [
        ("\u{c}rac{a}{b}", r"\frac{a}{b}"),
        ("a \times b", r"a \times b"),
        ("x\\\\\neq y", "x\\\\\neq y"),
        ("\theta \\\\ \nu", "\\theta \\\\ \nu"),
        ("a\nu b", "a\nu b"),
        ("a \nu b", r"a \nu b"),
        ("\nabla f", r"\nabla f"),
        ("\rho x", r"\rho x"),
        ("\\\\\text{a}", r"\\\text{a}"),
        ("a\tab", "a\tab"),
        ("\u{8}eta \neq 1", r"\beta \neq 1"),
        ("x\\\\ \right", "x\\\\ \right"),
        ("\times\neq", r"\times\neq"),
        (r"E = mc^2", r"E = mc^2"),
    ];
    for (written, meant) in pairs {
        assert_eq!(repaired(written), meant, "{written:?}");
    }
}

#[test]
fn an_inline_formula_holds_nothing_markdown_reads() {
    assert_eq!(unmarked("f(x)_{1} + g(x)_{2}"), "f(x) _{1} + g(x) _{2}");
    assert_eq!(unmarked("a*b*c\nd"), "a *b *c d");
    assert_eq!(unmarked(r"\_ \sqrt[3]{x} <y>"), r"\_ \sqrt[3] {x} < y>");
}

/// How often the formulas were asked for in a new color.
struct S(u8);
/// The kit rounds colors: further from full red, two can be the same, and a picture drawn for the
/// one would pass for the other's.
const COLORS: u8 = 40;

/// Two formulas inside one cached part, as a card's are inside its message row.
fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let part = || {
        probe::with_formulas("card", || {
            let one = |tex, inline| formula(t, tex, inline, TEXT_SM, Color::srgb_u8(255 - s.0, 0, 0));
            col().key("part").w_full().children(one(r"\frac{a}{b}", false)).children(one("f(x)_1 + g(x)_2", true))
        })
    };
    col().w_full().child(probe::cached("part".to_owned(), "part".to_owned(), u64::from(s.0), &Hooks::<S>::default(), part))
}

/// The kit gives up on a formula that takes 250 ms to draw and never tries the same one again. The
/// first one takes most of that in a debug build, and more beside other tests. In another color it
/// is a new one, so each that ended without a picture is followed by the next.
#[test]
fn a_formula_shows_its_source_until_its_picture_is_ready() {
    let formulas = Formulas::default();
    let mut rt = Runtime::new(S(0), view, (400.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.1);
    let pictured = |rt: &Runtime<S>| rt.elements().iter().any(|e| e.label.as_deref() == Some(r"\frac{a}{b}"));
    // A picture's text is its label, and the source it replaces stays listed while it fades out.
    let written = |rt: &Runtime<S>| rt.elements().iter().any(|e| !e.exiting && e.label.is_none() && e.text.as_deref().is_some_and(|t| t.contains(r"\frac")));
    assert!(written(&rt) != pictured(&rt));
    let late = Instant::now() + Duration::from_secs(120);
    let mut ended = None;
    while !pictured(&rt) {
        assert!(Instant::now() < late && rt.state.0 < COLORS, "no formula was ever drawn, in {} colors", rt.state.0);
        std::thread::sleep(Duration::from_millis(20));
        if formulas.changed() {
            ended.get_or_insert_with(Instant::now);
        }
        rt.update(|_, _| ());
        rt.frame(0.1);
        // What ended may be the other formula, or one in the color before: this one has its time too.
        if !pictured(&rt) && ended.is_some_and(|at| at.elapsed() > Duration::from_millis(500)) {
            assert!(written(&rt), "without a picture its source stays");
            ended = None;
            rt.update(|s, _| s.0 += 1);
            rt.frame(0.1);
        }
    }
    assert!(!written(&rt));
}
