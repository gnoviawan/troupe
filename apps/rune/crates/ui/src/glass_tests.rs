use rune::Color;

use super::*;

fn dark() -> impl Iterator<Item = &'static Tokens> {
    theme::all().iter().filter(|t| t.dark)
}

fn with(look: Glass, check: impl FnOnce()) {
    sync(look);
    check();
    sync(Glass::default());
}

#[test]
fn every_surface_is_the_solid_one_without_glass() {
    with(Glass { on: false, desktop: true, opacity: 0.5 }, || {
        for t in theme::all() {
            assert_eq!(window(t), t.colors.background, "{}", t.id);
            assert_eq!(pane(t.colors.terminal_bg), t.colors.terminal_bg, "{}", t.id);
            assert_eq!(line(t, t.colors.border), t.colors.border, "{}", t.id);
        }
    });
}

#[test]
fn the_window_tint_takes_the_opacity_only_over_the_desktop() {
    let t = theme::tokens("termul", true);
    with(Glass { on: true, desktop: true, opacity: 0.4 }, || assert!((window(t).a - 0.4).abs() < 1e-6));
    with(Glass { on: true, desktop: false, opacity: 0.4 }, || assert_eq!(window(t).a, 1.0, "never a hole"));
}

#[test]
fn a_pane_shows_the_card_under_it() {
    with(Glass { on: true, desktop: false, opacity: 1.0 }, || assert_eq!(pane(Color::WHITE), Color::TRANSPARENT));
}

#[test]
fn text_on_a_floating_surface_reads_over_white_in_every_dark_theme() {
    let encode = rune::color::extended_srgb_encode;
    let decode = rune::color::extended_srgb_decode;
    for t in dark() {
        for (name, fill) in [("popover", t.colors.popover), ("card", t.colors.card)] {
            let a = float_alpha(t, fill);
            assert!((0.6..=0.95).contains(&a), "{} {name}: {a}", t.id);
            let over = |c: f32| decode(encode(c) * a + BRIGHTEST * (1.0 - a));
            let ground = Color { r: over(fill.r), g: over(fill.g), b: over(fill.b), a: 1.0 };
            let ratio = crate::paint::contrast(t.colors.popover_foreground, ground);
            assert!(ratio >= 4.5, "{} {name}: {ratio:.2} at {a:.2}", t.id);
        }
    }
}

#[test]
fn a_cached_chat_row_builds_again_when_glass_turns_on() {
    let t = theme::tokens("termul", true);
    let solid = crate::markdown::probe::tokens_id(t);
    with(Glass { on: true, desktop: false, opacity: 1.0 }, || assert_ne!(crate::markdown::probe::tokens_id(t), solid));
    assert_eq!(crate::markdown::probe::tokens_id(t), solid);
}
