use serde_json::json;

use super::*;

fn svg(id: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16"><path fill="currentColor" d="M0 0h16v16H0z" data-id="{id}"/></svg>"#)
}

#[test]
fn resolves_registry_icon_name_and_brand() {
    let catalog = AgentIconCatalog::new(&bundled_overrides());
    let got = resolve(
        &catalog,
        AgentIconInput { template_id: Some("claude-acp"), ..AgentIconInput::default() },
    );
    assert_eq!(got.display_name, "Claude Agent");
    assert!(got.svg.as_deref().is_some_and(|icon| icon.contains("<svg")));
    let brand = got.brand_color.expect("the Troupe overlay brands Claude");
    assert_eq!(brand.dark, "#D97757");
}

#[test]
fn custom_icon_wins_and_uploaded_icon_is_unbranded() {
    let catalog = AgentIconCatalog::new(&bundled_overrides());
    let custom = svg("custom");
    let got = resolve(
        &catalog,
        AgentIconInput {
            template_id: Some("claude-acp"),
            icon: Some(&custom),
            ..AgentIconInput::default()
        },
    );
    assert_eq!(got.svg.as_deref(), Some(custom.as_str()));
    assert_eq!(got.brand_color, None);
}

#[test]
fn overlay_only_agent_and_legacy_alias_resolve() {
    let own = AgentOverride {
        id: "made-up".into(),
        name: Some("Made Up".into()),
        icon: Some(svg("made")),
        ..AgentOverride::default()
    };
    let mut overrides = bundled_overrides();
    overrides.push(own);
    let catalog = AgentIconCatalog::new(&overrides);
    let got = resolve(&catalog, AgentIconInput { template_id: Some("made-up"), ..AgentIconInput::default() });
    assert_eq!(got.display_name, "Made Up");
    assert!(got.svg.as_deref().is_some_and(|icon| icon.contains("data-id=\"made\"")));

    let opencode = resolve(
        &catalog,
        AgentIconInput { agent_id: Some("acp-registry:opencode-v2"), ..AgentIconInput::default() },
    );
    assert_eq!(opencode.template_id.as_deref(), Some("opencode"));
    assert_eq!(opencode.display_name, "OpenCode");
}

#[test]
fn definition_icon_beats_catalog_and_letter_is_last_fallback() {
    let catalog = AgentIconCatalog::new(&bundled_overrides());
    let definition = svg("definition");
    let got = resolve(
        &catalog,
        AgentIconInput {
            template_id: Some("claude-acp"),
            definition_icon: Some(&definition),
            ..AgentIconInput::default()
        },
    );
    assert_eq!(got.svg.as_deref(), Some(definition.as_str()));

    let none = resolve(&catalog, AgentIconInput { name: Some("plain"), ..AgentIconInput::default() });
    assert_eq!(none.svg, None);
    assert_eq!(none.display_name, "plain");
}

#[test]
fn sanitizer_accepts_safe_svg_and_removes_root_size() {
    let clean = sanitize_svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="8" viewBox="0 0 9 8"><path fill="currentColor" d="M0 0h1v1H0z"/></svg>"#).expect("safe SVG");
    assert!(!clean.contains("width=\"9\""));
    assert!(!clean.contains("height=\"8\""));
    assert!(clean.contains("viewBox"));
}

#[test]
fn malformed_dangerous_remote_and_oversized_svgs_are_refused() {
    assert_eq!(sanitize_svg("<svg viewBox='0 0 1 1'><path>"), None);
    assert_eq!(sanitize_svg(r#"<svg viewBox="0 0 1 1"><script>alert(1)</script></svg>"#), None);
    assert_eq!(sanitize_svg(r#"<svg viewBox="0 0 1 1"><image href="x.svg"/></svg>"#), None);
    assert_eq!(sanitize_svg(r#"<svg viewBox="0 0 1 1"><use href="https://example.invalid/x.svg#y"/></svg>"#), None);
    assert_eq!(sanitize_svg(r#"<svg width="1" height="1"><path fill="currentColor"/></svg>"#), None);
    let huge = format!(r#"<svg viewBox="0 0 1 1"><path d="{}"/></svg>"#, "M0".repeat(MAX_ICON_BYTES));
    assert_eq!(sanitize_svg(&huge), None);
}

#[test]
fn brand_gradient_and_fallback_colour_prepare_current_colour() {
    let brand = AgentBrandColor {
        light: "#111111".into(),
        dark: "#eeeeee".into(),
        gradient: Some(AgentBrandGradient { light: ["#111111".into(), "#222222".into()], dark: ["#eeeeee".into(), "#dddddd".into()] }),
    };
    let prepared = prepare_svg(&svg("brand"), Some(&brand), Color::WHITE, true).expect("prepared");
    assert!(prepared.contains("linearGradient"));
    assert!(prepared.contains("url(#rune-agent-brand)"));

    let plain = prepare_svg(&svg("plain"), None, Color::WHITE, false).expect("prepared");
    assert!(plain.contains("fill=\"#ffffffff\""));
}

#[test]
fn parses_host_overlay_reply() {
    let reply = json!({
        "overrides": [{
            "id": "claude-acp",
            "name": "Claude",
            "brandColor": {"light": "#111111", "dark": "#eeeeee"}
        }],
        "source": "cache"
    });
    let overrides = overlay_overrides(&reply);
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0].name.as_deref(), Some("Claude"));
    assert_eq!(overrides[0].brand_color.as_ref().map(|b| b.dark.as_str()), Some("#eeeeee"));
}

#[test]
fn host_overlay_replaces_bundled_logo_name_and_brand() {
    let reply = json!({
        "overrides": [{
            "id": "claude-acp",
            "name": "Hosted Claude",
            "icon": svg("host"),
            "brandColor": {"light": "#111111", "dark": "#eeeeee"}
        }]
    });
    let catalog = AgentIconCatalog::new(&overlay_overrides(&reply));
    let got = resolve(&catalog, AgentIconInput { template_id: Some("claude-acp"), ..AgentIconInput::default() });
    assert_eq!(got.display_name, "Hosted Claude");
    assert!(got.svg.as_deref().is_some_and(|icon| icon.contains("data-id=\"host\"")));
    assert_eq!(got.brand_color.as_ref().map(|brand| brand.dark.as_str()), Some("#eeeeee"));
}

#[test]
fn invalid_custom_icon_falls_through_to_the_catalog() {
    let catalog = AgentIconCatalog::new(&bundled_overrides());
    let bad = r#"<svg viewBox="0 0 1 1"><script>alert(1)</script></svg>"#;
    let got = resolve(
        &catalog,
        AgentIconInput { template_id: Some("claude-acp"), icon: Some(bad), ..AgentIconInput::default() },
    );
    assert!(got.svg.as_deref().is_some_and(|icon| icon.contains("<svg") && !icon.contains("script")));
}

#[test]
fn rejected_overlay_icon_drops_only_the_icon() {
    let reply = json!({
        "overrides": [{
            "id": "claude-acp",
            "name": "Hosted Claude",
            "hidden": true,
            "icon": "<svg viewBox='0 0 1 1'><script>alert(1)</script></svg>",
            "brandColor": {"light": "#111111", "dark": "#eeeeee"}
        }]
    });
    let overrides = overlay_overrides(&reply);
    assert_eq!(overrides[0].icon, None);
    let catalog = AgentIconCatalog::new(&overrides);
    let got = resolve(&catalog, AgentIconInput { template_id: Some("claude-acp"), ..AgentIconInput::default() });
    assert_eq!(got.display_name, "Hosted Claude");
    assert!(got.svg.as_deref().is_some_and(|icon| icon.contains("<svg") && !icon.contains("script")));
    assert_eq!(got.brand_color.as_ref().map(|brand| brand.dark.as_str()), Some("#eeeeee"));
}

#[test]
fn empty_host_overlay_replaces_the_bundled_seed() {
    let mut icons = AgentIcons::default();
    let seeded = icons.resolve(AgentIconInput { template_id: Some("claude-acp"), ..AgentIconInput::default() });
    assert!(seeded.brand_color.is_some());
    icons.apply_overlay(&json!({"overrides": []}));
    let replaced = icons.resolve(AgentIconInput { template_id: Some("claude-acp"), ..AgentIconInput::default() });
    assert_eq!(replaced.brand_color, None);
    assert_eq!(replaced.display_name, "Claude Agent");
}

#[test]
fn repeated_overlay_ids_use_the_first_entry() {
    let reply = json!({
        "overrides": [
            {"id": "made-up", "name": "First"},
            {"id": "made-up", "name": "Second"}
        ]
    });
    let overrides = overlay_overrides(&reply);
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0].name.as_deref(), Some("First"));
}

#[test]
fn sanitizer_keeps_local_references_and_refuses_encoded_or_remote_ones() {
    let local = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><defs><linearGradient id="g"/></defs><path fill="url(#g)" d="M0 0h1v1H0z"/></svg>"#;
    assert!(sanitize_svg(local).is_some());
    assert_eq!(sanitize_svg(r#"<svg viewBox="0 0 1 1"><path fill="URL(https://example.invalid/x)"/></svg>"#), None);
    assert_eq!(sanitize_svg(r#"<svg viewBox="0 0 1 1"><path fill="\75 rl(#x)"/></svg>"#), None);
    assert_eq!(
        sanitize_svg(r#"<svg xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 1 1"><use xlink:href="https://example.invalid/x.svg#y"/></svg>"#),
        None
    );
    assert_eq!(sanitize_svg(r#"<svg viewBox="0 0 1 1"><style>path{fill:red}</style></svg>"#), None);
}

#[test]
fn repeat_renders_do_not_parse_again() {
    let icons = AgentIcons::new(std::sync::Arc::new(|| {}));
    let t = theme::tokens("termul", true);
    let custom = svg("memoized");
    let input = AgentIconInput { template_id: Some("claude-acp"), icon: Some(custom.as_str()), ..AgentIconInput::default() };
    let parses = || super::SVG_PARSES.with(|count| count.get());

    super::SVG_PARSES.with(|count| count.set(0));
    icons.view(t, input, 16.0, 2.0, t.colors.foreground, true);
    let cold = parses();
    assert!(cold > 0, "the first render parses the custom icon");

    icons.view(t, input, 16.0, 2.0, t.colors.foreground, true);
    assert_eq!(parses(), cold, "a repeat render reuses the memoized SVG");

    icons.view(t, input, 28.0, 2.0, t.colors.foreground, true);
    assert_eq!(parses(), cold, "the prepared bytes are resolution-independent, so another size reuses them");

    icons.view(t, input, 16.0, 1.0, t.colors.foreground, true);
    let rescaled = parses();
    assert!(rescaled > cold, "a new scale prepares its own bytes once");
    icons.view(t, input, 16.0, 1.0, t.colors.foreground, true);
    assert_eq!(parses(), rescaled, "the rescaled repeat reuses its memo entry");

    let invalid = AgentIconInput { template_id: Some("claude-acp"), icon: Some("<svg viewBox='0 0 1 1'><script>alert(1)</script></svg>"), ..AgentIconInput::default() };
    icons.view(t, invalid, 16.0, 2.0, t.colors.foreground, true);
    let rejected = parses();
    icons.view(t, invalid, 16.0, 2.0, t.colors.foreground, true);
    assert_eq!(parses(), rejected, "an invalid icon caches its rejection instead of reparsing every frame");
}

#[test]
fn bundled_icons_resolve_and_sanitize() {
    let catalog = AgentIconCatalog::new(&bundled_overrides());
    for (id, name, raw) in data::BUNDLED {
        assert!(sanitize_svg(raw).is_some(), "bundled icon for {id} must sanitize");
        let got = resolve(&catalog, AgentIconInput { template_id: Some(id), ..AgentIconInput::default() });
        assert_eq!(got.display_name, *name);
        assert!(got.svg.is_some(), "bundled icon for {id} must resolve");
    }
    for id in ["bob", "hermes", "kimi-code", "kiro", "muse-code"] {
        assert!(
            data::BUNDLED.iter().any(|(entry_id, _, _)| *entry_id == id),
            "expected {id} in Rune bundled agent icon table"
        );
    }
}

/// The gallery's snapshot waits on this: a logo still decoding would draw over its fallback.
#[test]
fn a_followed_logo_decodes_until_it_is_ready() {
    let icons = AgentIcons::new(std::sync::Arc::new(|| {}));
    let t = theme::tokens("termul", true);
    let input = AgentIconInput { agent_id: Some("claude-acp"), ..AgentIconInput::default() };
    let draw = || icons.view_or_bot(t, input, 16.0, 2.0, t.colors.foreground, true);
    draw();
    assert!(!icons.is_decoding(), "a glyph nobody follows is not waited for");
    // Another size is another raster, so it starts undecoded.
    icons.following(|| icons.view_or_bot(t, input, 64.0, 2.0, t.colors.foreground, true));
    for _ in 0..500 {
        if !icons.is_decoding() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the bundled logo never decoded");
}
