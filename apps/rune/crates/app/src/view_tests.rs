use super::Caption;

fn insets(leading: f32, trailing: f32, height: f32) -> rune::ChromeInsets {
    let mut insets = rune::ChromeInsets::default();
    insets.leading = leading;
    insets.trailing = trailing;
    insets.height = height;
    insets
}

/// The centre of the first live, enabled button named `name`.
fn button_named(rt: &rune::Runtime<crate::State>, name: &str) -> (f32, f32) {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "button" && e.accessible_name.as_deref() == Some(name) && !e.exiting && !e.disabled)
        .unwrap_or_else(|| panic!("no button named {name}"));
    (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
}

#[test]
fn every_pressable_shows_the_pointing_hand() {
    let mut rt = rune::Runtime::new(crate::tests::showing_alpha(), crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = button_named(&rt, "Search");
    rt.pointer_move(x, y);
    rt.frame(0.1);
    assert_eq!(rt.cursor(), rune::Cursor::Pointer, "a rail button shows the hand");
}

#[test]
fn on_macos_the_titlebar_only_places_the_traffic_lights() {
    let caption = Caption::on(insets(82.0, 0.0, 44.0), true);
    assert!(!caption.titlebar, "no drag band or caption room on macOS");
    assert_eq!(caption.width, 0.0);
    assert_eq!(caption.lights, 82.0);
}

#[test]
fn elsewhere_a_titlebar_height_makes_the_view_the_titlebar() {
    let caption = Caption::on(insets(0.0, 138.0, 44.0), false);
    assert!(caption.titlebar);
    assert_eq!(caption.width, 138.0);
    assert_eq!(caption.lights, 0.0);
    let native = Caption::on(insets(0.0, 138.0, 0.0), false);
    assert!(!native.titlebar);
    assert_eq!(native.width, 0.0);
}
