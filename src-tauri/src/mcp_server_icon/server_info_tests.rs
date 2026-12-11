use super::server_info::{McpServerInfo, McpServerInfoIcon, MAX_DATA_URI_CHARS, MAX_ICONS};

fn icon(src: &str) -> McpServerInfoIcon {
    McpServerInfoIcon {
        src: src.to_string(),
        ..Default::default()
    }
}

#[test]
fn only_https_and_inline_image_icons_are_kept() {
    let info = McpServerInfo {
        icons: vec![
            icon("https://example.com/a.png"),
            icon("data:image/png;base64,AAAA"),
            icon("http://example.com/plain.png"),
            icon("javascript:alert(1)"),
            icon("file:///etc/passwd"),
            icon("ftp://example.com/a.png"),
            icon("data:text/html;base64,PGgxPg=="),
            icon("https://user:pass@example.com/a.png"),
            icon("https://example.com/a\n.png"),
        ],
        ..Default::default()
    };
    let kept: Vec<_> = info
        .sanitized()
        .unwrap()
        .icons
        .into_iter()
        .map(|icon| icon.src)
        .collect();
    assert_eq!(
        kept,
        vec!["https://example.com/a.png", "data:image/png;base64,AAAA"]
    );
}

#[test]
fn caps_apply_to_count_size_theme_and_title() {
    let info = McpServerInfo {
        title: Some(format!("  A\t{}  ", "b".repeat(500))),
        website_url: Some("javascript:alert(1)".to_string()),
        icons: (0..20)
            .map(|i| McpServerInfoIcon {
                src: format!("https://example.com/{i}.png"),
                mime_type: Some("IMAGE/PNG".to_string()),
                sizes: vec!["48x48".to_string(), "x".repeat(40)],
                theme: Some("sepia".to_string()),
            })
            .collect(),
    }
    .sanitized()
    .unwrap();
    assert_eq!(info.icons.len(), MAX_ICONS);
    assert!(info.title.as_ref().unwrap().starts_with("A b"));
    assert_eq!(info.title.unwrap().chars().count(), 200);
    assert_eq!(info.website_url, None);
    assert_eq!(info.icons[0].mime_type.as_deref(), Some("image/png"));
    assert_eq!(info.icons[0].sizes, vec!["48x48".to_string()]);
    assert_eq!(info.icons[0].theme, None);
}

#[test]
fn an_oversized_inline_icon_is_dropped() {
    let src = format!("data:image/png;base64,{}", "A".repeat(MAX_DATA_URI_CHARS));
    let info = McpServerInfo {
        icons: vec![icon(&src)],
        ..Default::default()
    };
    assert_eq!(info.sanitized(), None);
}

#[test]
fn nothing_usable_is_none() {
    assert_eq!(McpServerInfo::default().sanitized(), None);
    let info = McpServerInfo {
        title: Some("   ".to_string()),
        icons: vec![icon("javascript:void(0)")],
        ..Default::default()
    };
    assert_eq!(info.sanitized(), None);
}

#[test]
fn the_wire_shape_is_camel_case_and_skips_empty_fields() {
    let info = McpServerInfo {
        website_url: Some("https://example.com/".to_string()),
        icons: vec![McpServerInfoIcon {
            src: "https://example.com/a.svg".to_string(),
            mime_type: Some("image/svg+xml".to_string()),
            sizes: vec!["any".to_string()],
            theme: Some("light".to_string()),
        }],
        ..Default::default()
    };
    assert_eq!(
        serde_json::to_value(&info).unwrap(),
        serde_json::json!({
            "websiteUrl": "https://example.com/",
            "icons": [{
                "src": "https://example.com/a.svg",
                "mimeType": "image/svg+xml",
                "sizes": ["any"],
                "theme": "light"
            }]
        })
    );
}
