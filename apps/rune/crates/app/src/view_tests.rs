use super::Caption;

fn insets(leading: f32, trailing: f32, height: f32) -> rune::ChromeInsets {
    let mut insets = rune::ChromeInsets::default();
    insets.leading = leading;
    insets.trailing = trailing;
    insets.height = height;
    insets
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
