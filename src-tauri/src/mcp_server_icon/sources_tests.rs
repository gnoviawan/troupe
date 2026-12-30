use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use parking_lot::Mutex;
use url::Url;

use super::server_info::{McpServerInfo, McpServerInfoIcon, MAX_INLINE_ICON_BYTES};
use super::sources::{
    inline_icon, plan, registrable_domain, resolve_uncached, Fetchers, IconInput, Site, Step,
};
use super::{IconThemePreference, McpServerIconSource};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

fn png_uri() -> String {
    format!("data:image/png;base64,{}", B64.encode(PNG))
}

fn url(raw: &str) -> Url {
    Url::parse(raw).unwrap()
}

fn icon(src: &str, theme: Option<&str>) -> McpServerInfoIcon {
    McpServerInfoIcon {
        src: src.to_string(),
        theme: theme.map(str::to_string),
        ..Default::default()
    }
}

fn input(
    transport: &str,
    server_url: Option<&str>,
    catalog: Option<&str>,
    info: Option<McpServerInfo>,
) -> IconInput {
    IconInput::new(
        Some(transport),
        server_url,
        catalog,
        info.as_ref(),
        IconThemePreference::Dark,
    )
}

#[test]
fn the_main_domain_comes_from_the_public_suffix_list() {
    assert_eq!(
        registrable_domain("mcp.mobbin.com").as_deref(),
        Some("mobbin.com")
    );
    assert_eq!(
        registrable_domain("mobbin.com").as_deref(),
        Some("mobbin.com")
    );
    assert_eq!(
        registrable_domain("api.mcp.example.co.uk").as_deref(),
        Some("example.co.uk")
    );
    assert_eq!(
        registrable_domain("MCP.Example.COM.").as_deref(),
        Some("example.com")
    );
    assert_eq!(registrable_domain("co.uk"), None);
    assert_eq!(registrable_domain("203.0.114.7"), None);
    assert_eq!(registrable_domain("[2606:4700::1]"), None);
}

#[test]
fn a_server_lives_on_a_site_only_when_it_has_a_public_url() {
    assert_eq!(input("stdio", None, None, None).site(), Site::Stdio);
    assert_eq!(
        input("http", Some("https://mcp.mobbin.com/mcp"), None, None).site(),
        Site::Remote {
            host: "mcp.mobbin.com".to_string(),
            domain: Some("mobbin.com".to_string())
        }
    );
    for local in [
        "http://127.0.0.1:29979/mcp",
        "http://localhost:3845/mcp",
        "http://paper.local/mcp",
        "http://192.168.1.4/mcp",
        "http://[::1]:8080/mcp",
        "not a url",
    ] {
        assert_eq!(
            input("http", Some(local), None, None).site(),
            Site::Local,
            "{local}"
        );
    }
    assert_eq!(input("sse", None, None, None).site(), Site::Local);
}

#[test]
fn the_lookup_keeps_the_host_and_never_the_path_or_query() {
    let looked_up = input(
        "http",
        Some("https://mcp.example.com/sse/secret-path?token=secret-token"),
        None,
        None,
    );
    let facts = serde_json::to_string(&looked_up).unwrap();
    assert!(!facts.contains("secret"), "{facts}");
    assert_eq!(looked_up.host.as_deref(), Some("mcp.example.com"));
}

#[test]
fn a_remote_server_tries_every_source_best_first() {
    let info = McpServerInfo {
        website_url: Some("https://www.example.com/docs".to_string()),
        icons: vec![
            icon("https://cdn.example.com/light.png", Some("light")),
            icon("https://cdn.example.com/dark.png", Some("dark")),
            icon(&png_uri(), None),
            icon("https://tracker.other.net/pixel.png", None),
        ],
        ..Default::default()
    };
    let steps = plan(&input(
        "http",
        Some("https://mcp.example.com/mcp"),
        Some("io.example/server"),
        Some(info),
    ));
    assert_eq!(
        steps,
        vec![
            Step::Declared(url("https://cdn.example.com/dark.png")),
            Step::Inline(png_uri()),
            Step::Declared(url("https://cdn.example.com/light.png")),
            Step::Registry("io.example/server".to_string()),
            Step::Favicon(
                url("https://www.example.com/docs"),
                McpServerIconSource::Website
            ),
            Step::Favicon(url("https://mcp.example.com/"), McpServerIconSource::Origin),
            Step::Favicon(url("https://example.com/"), McpServerIconSource::Domain),
        ]
    );
}

#[test]
fn a_light_client_prefers_light_icons() {
    let info = McpServerInfo {
        icons: vec![
            icon("https://example.com/dark.png", Some("dark")),
            icon("https://example.com/any.png", None),
            icon("https://example.com/light.png", Some("light")),
        ],
        ..Default::default()
    };
    let light = IconInput::new(
        Some("http"),
        Some("https://example.com/mcp"),
        None,
        Some(&info),
        IconThemePreference::Light,
    );
    let declared: Vec<_> = plan(&light)
        .into_iter()
        .filter_map(|step| match step {
            Step::Declared(url) => Some(url.path().to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(declared, vec!["/light.png", "/any.png", "/dark.png"]);
}

#[test]
fn a_host_that_is_its_own_main_domain_is_tried_once() {
    let steps = plan(&input("http", Some("https://example.com/mcp"), None, None));
    assert_eq!(
        steps,
        vec![Step::Favicon(
            url("https://example.com/"),
            McpServerIconSource::Origin
        )]
    );
}

#[test]
fn a_website_on_another_site_is_not_fetched() {
    let info = McpServerInfo {
        website_url: Some("https://elsewhere.net/".to_string()),
        ..Default::default()
    };
    let steps = plan(&input(
        "http",
        Some("https://mcp.example.com/mcp"),
        None,
        Some(info),
    ));
    assert!(
        !steps
            .iter()
            .any(|step| step.source() == McpServerIconSource::Website),
        "{steps:?}"
    );
}

#[test]
fn a_stdio_server_takes_its_declared_icons_and_website_as_is() {
    let info = McpServerInfo {
        website_url: Some("https://paper.design/".to_string()),
        icons: vec![icon("https://cdn.paper.design/icon.png", None)],
        ..Default::default()
    };
    assert_eq!(
        plan(&input("stdio", None, None, Some(info))),
        vec![
            Step::Declared(url("https://cdn.paper.design/icon.png")),
            Step::Favicon(url("https://paper.design/"), McpServerIconSource::Website),
        ]
    );
}

#[test]
fn a_local_server_gets_only_inline_icons_and_no_network_step() {
    let info = McpServerInfo {
        website_url: Some("https://paper.design/".to_string()),
        icons: vec![
            icon("https://cdn.paper.design/icon.png", None),
            icon(&png_uri(), None),
        ],
        ..Default::default()
    };
    assert_eq!(
        plan(&input(
            "http",
            Some("http://127.0.0.1:29979/mcp"),
            None,
            Some(info)
        )),
        vec![Step::Inline(png_uri())]
    );
    assert!(plan(&input(
        "http",
        Some("http://localhost:3845/mcp"),
        None,
        None
    ))
    .is_empty());
}

#[test]
fn a_local_server_installed_from_the_catalog_still_gets_its_registry_icon() {
    assert_eq!(
        plan(&input("stdio", None, Some("io.example/server"), None)),
        vec![Step::Registry("io.example/server".to_string())]
    );
}

#[test]
fn at_most_three_declared_icons_are_fetched() {
    let info = McpServerInfo {
        icons: (0..8)
            .map(|i| icon(&format!("https://example.com/{i}.png"), None))
            .collect(),
        ..Default::default()
    };
    let declared = plan(&input("stdio", None, None, Some(info)))
        .into_iter()
        .filter(|step| matches!(step, Step::Declared(_)))
        .count();
    assert_eq!(declared, 3);
}

#[test]
fn an_inline_icon_must_really_be_an_image() {
    assert_eq!(inline_icon(&png_uri()), Some(png_uri()));
    // Labelled SVG, really a PNG: relabelled from the bytes.
    let mislabelled = format!("data:image/svg+xml;base64,{}", B64.encode(PNG));
    assert_eq!(inline_icon(&mislabelled), Some(png_uri()));
    let html = format!(
        "data:image/png;base64,{}",
        B64.encode("<html><script>alert(1)</script></html>")
    );
    assert_eq!(inline_icon(&html), None);
    assert_eq!(inline_icon("data:image/png,%89PNG"), None, "not base64");
    assert_eq!(inline_icon("data:image/png;base64,!!!"), None);
    let mut huge = PNG.to_vec();
    huge.resize(MAX_INLINE_ICON_BYTES + 1, 0);
    assert_eq!(
        inline_icon(&format!("data:image/png;base64,{}", B64.encode(&huge))),
        None
    );
}

/// Fakes that record each fetch and answer from a fixed list.
fn fakes(answers: &[&str]) -> (Fetchers, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let answers: Arc<Vec<String>> = Arc::new(answers.iter().map(|s| s.to_string()).collect());
    let answer = {
        let calls = Arc::clone(&calls);
        move |what: String| {
            calls.lock().push(what.clone());
            let hit = answers.contains(&what).then(png_uri);
            Box::pin(async move { hit }) as futures::future::BoxFuture<'static, Option<String>>
        }
    };
    let declared = answer.clone();
    let favicon = answer.clone();
    let registry = answer;
    (
        Fetchers {
            declared: Arc::new(move |url| declared(format!("declared {url}"))),
            registry: Arc::new(move |name| registry(format!("registry {name}"))),
            favicon: Arc::new(move |url| favicon(format!("favicon {url}"))),
        },
        calls,
    )
}

#[tokio::test]
async fn the_first_source_that_answers_wins_and_names_itself() {
    let (fetchers, calls) = fakes(&["favicon https://example.com/"]);
    let found = resolve_uncached(
        &input(
            "http",
            Some("https://mcp.example.com/mcp"),
            Some("io.example/x"),
            None,
        ),
        &fetchers,
    )
    .await
    .expect("icon");
    assert_eq!(found.source, McpServerIconSource::Domain);
    assert_eq!(found.data_uri, png_uri());
    assert_eq!(
        *calls.lock(),
        vec![
            "registry io.example/x",
            "favicon https://mcp.example.com/",
            "favicon https://example.com/",
        ]
    );
}

#[tokio::test]
async fn an_inline_icon_needs_no_fetch() {
    let (fetchers, calls) = fakes(&[]);
    let info = McpServerInfo {
        icons: vec![icon(&png_uri(), None)],
        ..Default::default()
    };
    let found = resolve_uncached(&input("stdio", None, None, Some(info)), &fetchers)
        .await
        .expect("icon");
    assert_eq!(found.source, McpServerIconSource::Declared);
    assert!(calls.lock().is_empty());
}

#[tokio::test]
async fn nothing_found_is_none_and_a_local_server_makes_no_request() {
    let (fetchers, calls) = fakes(&[]);
    assert_eq!(
        resolve_uncached(
            &input("http", Some("http://127.0.0.1:9/mcp"), None, None),
            &fetchers
        )
        .await,
        None
    );
    assert!(calls.lock().is_empty());
}
