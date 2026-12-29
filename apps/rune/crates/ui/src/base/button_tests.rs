//! `Button`: the touch size's floor and slop, the pinned press, and the reserved loading slot.

use rune::{Cx, El, Env, Runtime, row};

use super::{Button, ButtonPin, ButtonSize, ButtonVariant, PRESS_SCALE};

struct S {
    presses: u32,
    build: fn() -> Button,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    row().padding(40.0).child((s.build)().build(t).key("b").on_press(|s: &mut S| s.presses += 1))
}

fn run(build: fn() -> Button) -> Runtime<S> {
    let mut rt = Runtime::new(S { presses: 0, build }, view, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn info(rt: &Runtime<S>) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("b")).expect("the button")
}

#[test]
fn a_touch_button_is_44_with_its_label_padded_and_its_icon_square() {
    let square = info(&run(|| Button::icon_only(theme::icons::named("X").expect("bundled icon"), "Close", ButtonSize::Touch).variant(ButtonVariant::Ghost))).rect;
    assert_eq!(square, [40.0, 40.0, 44.0, 44.0], "an icon-only touch button is the 44 px square, not wrapped");
    let one = info(&run(|| Button::new("A").size(ButtonSize::Touch))).rect;
    assert!(one[2] >= 44.0 && one[3] == 44.0, "a one-letter touch button is still 44 wide: {}", one[2]);
    let word = info(&run(|| Button::new("Paste").size(ButtonSize::Touch))).rect;
    assert!(word[2] >= 16.0 * 2.0 + 30.0, "a label keeps 16 px each side: {}", word[2]);
    let line = |build: fn() -> Button| {
        let rt = run(build);
        rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Paste")).expect("the label").rect[3]
    };
    assert_eq!((line(|| Button::new("Paste").size(ButtonSize::Touch)), line(|| Button::new("Paste"))), (24.0, 20.0), "15/24 on a phone, 14/20 elsewhere");
}

#[test]
fn an_icon_xs_button_draws_24_and_takes_40_with_a_mouse() {
    let r = info(&run(|| Button::icon_only(theme::icons::named("X").expect("bundled icon"), "Close", ButtonSize::IconXs))).rect;
    assert_eq!(r, [32.0, 32.0, 40.0, 40.0]);
}

/// `.side(28.0)` resizes the drawing, not the hit box: the button draws 28, a mouse reaches 40,
/// and the next sibling sits 28 on, as if nothing were wrapped. (Sizing after `build` used to
/// land on the box and collapse the footprint to 12.)
#[test]
fn an_icon_xs_button_with_side_28_draws_28_and_takes_40_with_a_mouse() {
    struct S;
    fn view(_: &S, _: &mut Cx<S>) -> El {
        let t = theme::tokens("termul", true);
        let b = Button::icon_only(theme::icons::named("X").expect("bundled icon"), "More", ButtonSize::IconXs).variant(ButtonVariant::Ghost).side(28.0);
        row().padding(40.0).child(b.build(t).key("b").on_press(|_: &mut S| {})).child(rune::el().key("next").w(10.0).h(10.0))
    }
    let mut rt = Runtime::new(S, view, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let by_key = |k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).unwrap_or_else(|| panic!("{k}"));
    let hit = by_key("b");
    assert_eq!(hit.rect, [34.0, 34.0, 40.0, 40.0], "a 40 px hit box centred on the drawing");
    let drawing = rt
        .elements()
        .into_iter()
        .find(|e| e.path.starts_with(&format!("{}/", hit.path)) && e.rect == [40.0, 40.0, 28.0, 28.0]);
    assert!(drawing.is_some(), "the drawing is 28 px at (40, 40)");
    assert_eq!(by_key("next").rect[0], 68.0, "the footprint is the 28 px drawing");
}

#[test]
fn a_pinned_press_squeezes_only_the_buttons_that_press() {
    let default = info(&run(|| Button::new("Save").pin(ButtonPin::Pressed)));
    assert_eq!(default.scale, PRESS_SCALE);
    let ghost = info(&run(|| Button::new("Save").variant(ButtonVariant::Ghost).pin(ButtonPin::Pressed)));
    assert_eq!(ghost.scale, 1.0, "a ghost answers with fill, not scale");
}

#[test]
fn loading_keeps_the_width() {
    let idle = info(&run(|| Button::new("Save").loading(false))).rect[2];
    let busy = info(&run(|| Button::new("Save").loading(true))).rect[2];
    assert_eq!(idle, busy);
}

/// The primary fill shows: nothing is laid over the button but its label. (Emboss overlays,
/// unfilled boxes carrying the shadow, once painted over the fill and turned it navy.)
#[test]
fn nothing_covers_the_primary_fill() {
    let t = theme::tokens("termul", true);
    let rt = run(|| Button::new("Save"));
    let b = info(&rt);
    assert_eq!(b.fill, t.colors.primary_fill, "the button fills with primary-fill");
    let over: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.starts_with(&format!("{}/", b.path)) && e.text.is_none() && e.rect == b.rect)
        .map(|e| e.path)
        .collect();
    assert!(over.is_empty(), "boxes laid over the whole button: {over:?}");
}

#[test]
fn icon_lg_is_44() {
    let r = info(&run(|| Button::icon_only(theme::icons::named("X").expect("bundled icon"), "Close", ButtonSize::IconLg))).rect;
    assert_eq!((r[2], r[3]), (44.0, 44.0));
}

#[test]
fn round_draws_a_circle_for_an_icon_size() {
    let b = info(&run(|| Button::icon_only(theme::icons::named("X").expect("bundled icon"), "Close", ButtonSize::Icon).round()));
    assert_eq!(b.radius, b.rect[3] / 2.0);
}

/// A long label beside a trailing chevron is cut with "…": the button keeps its width and the
/// chevron stays inside it.
#[test]
fn a_trailing_element_stays_inside_and_the_label_gives_way() {
    fn view(_: &S, _: &mut Cx<S>) -> El {
        let t = theme::tokens("termul", true);
        let chevron = rune::icon(theme::icons::named("ChevronDown").expect("bundled icon"), 14.0).key("chev");
        row().padding(40.0).child(
            row().w(160.0).child(
                Button::new("feature/a-very-long-branch-name-that-overflows")
                    .variant(ButtonVariant::Secondary)
                    .trailing(chevron)
                    .build(t)
                    .key("b")
                    .max_w(160.0),
            ),
        )
    }
    let mut rt = Runtime::new(S { presses: 0, build: || Button::new("") }, view, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let b = info(&rt);
    let chev = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("chev")).expect("chevron");
    assert!(b.rect[2] <= 160.0, "the button keeps to its room: {:?}", b.rect);
    assert!(chev.rect[0] + chev.rect[2] <= b.rect[0] + b.rect[2], "the chevron stays inside: {:?} in {:?}", chev.rect, b.rect);
}

#[test]
fn an_icon_only_wait_swaps_the_glyph_for_the_spinner_in_place() {
    let icons = |rt: &Runtime<S>| rt.elements().len();
    let idle = run(|| Button::icon_only(&theme::icons::ARROW_UP, "Send", ButtonSize::IconSm).loading(false));
    let busy = run(|| Button::icon_only(&theme::icons::ARROW_UP, "Send", ButtonSize::IconSm).loading(true));
    assert_eq!(info(&idle).rect, info(&busy).rect, "the button keeps its size");
    assert_eq!(icons(&idle), icons(&busy), "one mark at a time");
}

#[test]
fn a_wrapping_button_grows_instead_of_leaving_its_container() {
    fn narrow(_: &(), _: &mut Cx<()>) -> El {
        let t = theme::tokens("termul", true);
        let long = "Yes, and don't ask again for git push commands in this repository";
        let button = |label: &str, key: &str| Button::new(label).size(ButtonSize::Sm).wrap().build(t).key(key.to_owned());
        rune::col().items_start().child(rune::col().w(200.0).items_start().child(button(long, "b")).child(button("Allow", "short")))
    }
    let mut rt = Runtime::new((), narrow, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let rect = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect("the button").rect;
    let long = rect("b");
    assert!(long[2] <= 200.0 && long[3] > 36.0, "the long label wraps inside 200 points: {long:?}");
    assert_eq!(rect("short")[3], 36.0, "one line keeps the size's own height");
}

/// Dim, and it does not answer the pointer. What it holds back is its owner's to say.
#[test]
fn a_settling_button_is_dim_and_still_takes_the_focus() {
    let settles = info(&run(|| Button::new("Allow").settling(true)));
    let stands = info(&run(|| Button::new("Allow").settling(false)));
    assert!((settles.opacity - super::SETTLING_OPACITY).abs() < 0.01 && (stands.opacity - 1.0).abs() < 0.01);
    assert!(settles.focusable && !settles.disabled);
    assert_eq!(settles.rect, stands.rect);
}
