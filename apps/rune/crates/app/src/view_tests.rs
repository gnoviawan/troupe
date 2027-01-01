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

/// Focus has its own dim colour, so walking a chat with Tab flashes no bright boxes: not on the button for earlier steps,
/// not on a message's own buttons, not in the composer or the rail.
#[test]
fn keyboard_focus_draws_the_dim_ring_on_every_control() {
    use serde_json::json;
    let t = theme::tokens("termul", true);
    let say = |id: String, role: &str, seq: usize| {
        let message = json!({ "id": id, "role": role, "streaming": false, "timestamp": seq, "seq": seq, "blocks": [{ "type": "text", "text": "step" }] });
        serde_json::from_value(message).expect("a message")
    };
    let steps = (2..60).map(|n| say(format!("m{n}"), "agent", n));
    let mut chat = std::iter::once(say("u1".into(), "user", 1)).chain(steps).collect::<Vec<_>>();
    let mut rt = crate::composer_accounts_tests::claude_chat();
    rt.update_if(|s, _| {
        s.session.chat.acp.messages.insert("chat-1".into(), std::mem::take(&mut chat));
        s.session.chat.loaded.insert("chat-1".into());
        s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").active_turn = true;
        true
    });
    rt.frame(0.5);
    // What is drawn is sRGB-encoded; the token is linear.
    let encode = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    let same = |a: [f32; 4], b: rune::Color| [b.r, b.g, b.b].iter().zip(a).all(|(b, a)| (encode(*b) - a).abs() < 0.01) && a[3] > 0.5;
    let edges = |rt: &rune::Runtime<crate::State>, ink: rune::Color| {
        rt.instances().iter().filter(|i| i.params[0] >= 1.0 && same(i.border, ink)).count()
    };
    let bright_at_rest = edges(&rt, t.colors.ring);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..100 {
        rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods::default() });
        rt.frame(0.1);
        let Some(e) = rt.elements().into_iter().find(|e| e.focused) else { continue };
        assert_eq!(edges(&rt, t.colors.ring), bright_at_rest, "a bright ring on {:?} {:?}", e.key, e.label);
        assert!(edges(&rt, t.colors.focus_ring) > 0, "no dim ring on {:?} {:?}", e.key, e.label);
        seen.insert(e.key.unwrap_or_default());
    }
    for wanted in ["activity-earlier-", "copy:message:", "composer-chat-chat-1-send", "rail-search", "tab-chat-"] {
        assert!(seen.iter().any(|k| k.starts_with(wanted)), "the walk reaches {wanted}: {seen:?}");
    }
}
