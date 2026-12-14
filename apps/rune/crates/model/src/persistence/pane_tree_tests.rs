use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;

struct Seq(u32);

impl Ids for Seq {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("{:08x}-0000-4000-8000-{:012x}", self.0, self.0)
    }
}

const USER: &str = "tab-0b7c2d1e-5f60-4a1b-9c2d-3e4f5a6b7c8d";
const AGENT: &str = "agent-1c8d3e2f-6071-4b2c-8d3e-4f5a6b7c8d9e";

fn urls_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: BTreeMap<String, String> = pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    move |id| map.get(id).cloned()
}

fn leaf(tabs: Value) -> Value {
    json!({ "type": "leaf", "id": "l1", "tabs": tabs, "activeTabId": null })
}

#[test]
fn a_serialized_browser_tab_stores_no_page_until_the_session_gives_one() {
    let tree = deserialize(&leaf(json!([{ "type": "browser", "browserTabId": USER, "url": "https://example.com/a" }])), &mut Seq(0), &mut Vec::new());
    let mut stored = serde_json::to_value(serialize(&tree)).unwrap();
    assert_eq!(stored["tabs"], json!([{ "type": "browser", "browserTabId": USER }]));
    with_browser_urls(&mut stored, &urls_of(&[(USER, "https://example.com/a")]));
    assert_eq!(stored["tabs"], json!([{ "type": "browser", "browserTabId": USER, "url": "https://example.com/a" }]), "the shape the web client writes");
}

#[test]
fn pages_reach_the_browser_tabs_of_every_pane_and_leave_other_tabs_alone() {
    let mut stored = json!({
        "type": "split", "id": "s", "direction": "horizontal", "sizes": [50, 50],
        "children": [
            leaf(json!([{ "type": "editor", "filePath": "/p/a.md" }, { "type": "browser", "browserTabId": USER, "url": "stale" }])),
            leaf(json!([{ "type": "browser", "browserTabId": "tab-unknown" }, { "type": "browser", "browserTabId": "blank", "url": "stale" }])),
        ]
    });
    with_browser_urls(&mut stored, &urls_of(&[(USER, "https://example.com/"), ("blank", "")]));
    assert_eq!(stored["children"][0]["tabs"][0], json!({ "type": "editor", "filePath": "/p/a.md" }));
    assert_eq!(stored["children"][0]["tabs"][1]["url"], json!("https://example.com/"), "the live page replaces a stale one");
    assert!(stored["children"][1]["tabs"][0].get("url").is_none(), "a tab the session does not know has none");
    assert_eq!(stored["children"][1]["tabs"][1]["url"], json!(""), "a blank tab stores its empty page, as React does");
}

#[test]
fn a_user_tab_comes_back_under_its_label_at_its_page() {
    let mut urls = BTreeMap::new();
    let tree = deserialize_with_urls(
        &leaf(json!([{ "type": "browser", "browserTabId": USER, "url": "https://example.com/saved" }])),
        &mut Seq(0),
        &mut Vec::new(),
        &mut urls,
    );
    let PaneNode::Leaf(leaf) = tree else { panic!("a leaf") };
    assert!(matches!(&leaf.tabs[0], Tab::Browser { browser_tab_id, .. } if browser_tab_id == USER));
    assert_eq!(urls, BTreeMap::from([(USER.to_owned(), "https://example.com/saved".to_owned())]));
}

#[test]
fn an_agent_tab_whose_session_ended_reopens_as_a_user_tab_at_its_page() {
    let mut urls = BTreeMap::new();
    let tree = deserialize_with_urls(
        &leaf(json!([{ "type": "browser", "browserTabId": AGENT, "url": "https://example.com/agent" }])),
        &mut Seq(0),
        &mut Vec::new(),
        &mut urls,
    );
    let PaneNode::Leaf(leaf) = tree else { panic!("a leaf") };
    let Tab::Browser { browser_tab_id, id } = &leaf.tabs[0] else { panic!("a browser tab") };
    assert!(browser_tab_id.starts_with("tab-") && browser_tab_id != AGENT, "{browser_tab_id}");
    assert_eq!(id, &format!("browser-{browser_tab_id}"));
    assert_eq!(urls.get(browser_tab_id).map(String::as_str), Some("https://example.com/agent"), "the page follows the new label");
    assert!(!urls.contains_key(AGENT));
}

#[test]
fn a_tab_saved_without_a_page_restores_none_and_the_plain_entry_point_ignores_pages() {
    let mut urls = BTreeMap::new();
    deserialize_with_urls(&leaf(json!([{ "type": "browser", "browserTabId": USER }, { "type": "browser", "browserTabId": USER, "url": 7 }])), &mut Seq(0), &mut Vec::new(), &mut urls);
    assert!(urls.is_empty(), "no string page, none restored: {urls:?}");
    let tree = deserialize(&leaf(json!([{ "type": "browser", "browserTabId": USER, "url": "https://example.com" }])), &mut Seq(0), &mut Vec::new());
    assert!(matches!(tree, PaneNode::Leaf(l) if l.tabs.len() == 1));
}
