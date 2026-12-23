//! How the slash and mention menus draw their rows.

use std::collections::BTreeMap;

use rune::{ElementInfo, Env, Runtime};
use serde_json::json;

use super::menu::{CanvasListing, CanvasPage, CanvasPick, ChatRef, Entry, Listing, NoteRef, Panel, Section, Skill, mention_sections, option_sections, slash_sections};
use super::menu_view::menu_surface;
use super::view::MenuView;
use super::view_tests::{App, hooks};

const ROOT: &str = "/w/troupe";

fn view(s: &App, _: &mut rune::Cx<App>) -> rune::El {
    let menu = s.menu.as_ref().expect("a menu");
    rune::col().child(rune::col().w(560.0).child(menu_surface(theme::tokens("termul", true), "c", menu, &hooks())))
}

fn draw(sections: Vec<Section>, title: Option<&str>, empty: &'static str) -> Runtime<App> {
    let menu = MenuView { sections, highlight: 0, title: title.map(str::to_owned), crumb: "docs/".into(), empty };
    let mut rt = Runtime::new(App::showing(menu), view, (600.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn dividers(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("c-divider-")).collect()
}

/// The element that draws `words`.
fn words(rt: &Runtime<App>, words: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?}"))
}

fn entry(path: &str, ignored: bool) -> Entry {
    let rel = path.trim_end_matches('/');
    Entry { name: rel.rsplit('/').next().unwrap().into(), rel_path: rel.into(), abs_path: format!("{ROOT}/{path}"), dir: path.ends_with('/'), ignored }
}

fn mention(panel: Panel, filter: &str, listing: Option<Listing>, matches: &[Entry], canvas: CanvasListing) -> Vec<Section> {
    let chats = [ChatRef { title: "main plan".into(), session_id: "s".into(), agent: Some("Codex".into()), age: "5h".into() }];
    let notes = [NoteRef { id: "n".into(), title: "Findings".into(), kind: "markdown".into() }];
    mention_sections(&panel, Some(ROOT), &chats, &notes, filter, listing.as_ref(), matches, &[], Some(Some(&canvas)))
}

fn slash() -> Vec<Section> {
    let skills: Vec<Skill> = (0..12).map(|n| Skill { name: format!("skill-{n}"), description: "Does it".into(), scope: String::new(), path: String::new() }).collect();
    let modes = json!({ "currentModeId": "plan", "availableModes": [{ "id": "default", "name": "Default" }, { "id": "plan", "name": "Plan" }] });
    let mut sections = slash_sections(&[json!({ "name": "clear" })], &skills, "");
    sections.extend(option_sections(&[], &BTreeMap::new(), Some(&modes), ""));
    sections
}

#[test]
fn the_slash_menu_is_capped_and_parts_its_sections() {
    let rt = draw(slash(), None, "");
    assert_eq!(element(&rt, "c-menu").rect[3], 268.0, "a long list scrolls inside the cap");
    assert_eq!(element(&rt, "c-row-0").rect[3], 32.0);
    assert_eq!(dividers(&rt), ["c-divider-1", "c-divider-2"], "none over the first section");
}

#[test]
fn only_the_current_mode_ends_with_a_check() {
    let rt = draw(slash(), None, "");
    let glyphs = |key: &str| {
        let row = element(&rt, key);
        rt.elements().iter().filter(|e| e.path.starts_with(&format!("{}/", row.path)) && e.rect[2] == 14.0).count()
    };
    assert_eq!((glyphs("c-row-13"), glyphs("c-row-14")), (1, 2), "Default has its glyph, Plan a check too");
}

#[test]
fn mention_categories_are_two_line_rows() {
    let rt = draw(mention(Panel::Root, "", None, &[], CanvasListing::Loading), None, "");
    for (n, (name, detail)) in [("Conversations", "1 in this project"), ("Notes", "1 in this chat"), ("Explorer", "Files and folders in troupe/")].into_iter().enumerate() {
        assert_eq!(element(&rt, &format!("c-row-{n}")).rect[3], 44.0);
        let (name, detail) = (words(&rt, name).rect, words(&rt, detail).rect);
        assert!(detail[1] >= name[1] + name[3] && detail[0] == name[0], "the detail is under the name: {name:?} {detail:?}");
    }
}

#[test]
fn files_and_folders_are_one_result_and_chats_another() {
    let hits = [entry("src/main.rs", false), entry("out/main.js", true), entry("src/main/", false)];
    let mut sections = mention(Panel::Root, "main", None, &hits, CanvasListing::Loading);
    sections.sort_by_key(|s| s.heading.as_deref() == Some("Conversations"));
    let rt = draw(sections, None, "");
    assert_eq!(dividers(&rt), ["c-divider-2"], "Files, Folders, then a line and Conversations");
    let ignored = words(&rt, "main.js");
    assert_eq!(ignored.opacity, 0.5, "an ignored file is faded");
    assert_eq!(words(&rt, "main.rs").opacity, 1.0);
}

#[test]
fn a_canvas_selection_is_not_parted_from_its_page() {
    let layer = |label: &str, selection| (CanvasPick { label: label.into(), ids: vec!["1".into()], selection }, "FRAME".to_owned());
    let page = CanvasPage { page_name: Some("Page 1".into()), selection: Some(layer("Card", true)), layers: vec![layer("Row", false)] };
    let rt = draw(mention(Panel::Canvas, "", None, &[], CanvasListing::Ready(page)), Some("Canvas"), "");
    assert!(dividers(&rt).is_empty());
}

#[test]
fn use_this_folder_ends_with_its_path() {
    let listing = Listing::Ready(vec![entry("docs/a.md", false)]);
    let rt = draw(mention(Panel::Explorer(format!("{ROOT}/docs")), "", Some(listing), &[], CanvasListing::Loading), Some("Explorer"), "");
    let row = element(&rt, "c-row-0").rect;
    let end = |r: [f32; 4]| r[0] + r[2];
    let path = rt.elements().into_iter().filter(|e| e.text.as_deref() == Some("docs/")).map(|e| end(e.rect)).fold(0.0, f32::max);
    assert!((path - (end(row) - 10.0)).abs() <= 1.0, "the path ends at the row's inset: {path} in {row:?}");
    assert_eq!(element(&rt, "c-menu-back").label.as_deref(), Some("Back"));
}

#[test]
fn a_long_notice_wraps_inside_the_menu() {
    let long = "No files or folders match. Try another name. No files or folders match. Try another name. No files or folders match. Try another name.";
    let rt = draw(Vec::new(), None, long);
    let (menu, line) = (element(&rt, "c-menu").rect, words(&rt, long).rect);
    assert!(line[3] >= 32.0 && line[0] + line[2] <= menu[0] + menu[2] - 16.0, "{line:?} in {menu:?}");
}

#[test]
fn rows_and_back_grow_for_a_finger() {
    crate::pointer::sync_coarse(true);
    let rt = draw(mention(Panel::Notes, "", None, &[], CanvasListing::Loading), Some("Notes"), "");
    crate::pointer::sync_coarse(false);
    assert!(element(&rt, "c-row-0").rect[3] >= 44.0 && element(&rt, "c-menu-back").rect[3] >= 44.0);
}

#[test]
fn what_is_not_listed_is_said_under_the_rows_not_among_them() {
    let entries = (0..284).map(|n| entry(&format!("file-{n}.rs"), false)).collect();
    let listing = Listing::Ready(entries);
    let rt = draw(mention(Panel::Explorer(ROOT.into()), "", Some(listing), &[], CanvasListing::Loading), Some("Explorer"), "");
    let (list, more) = (element(&rt, "c-list").rect, words(&rt, "84 more not shown. Type a name to search.").rect);
    assert!(more[1] >= list[1] + list[3], "under the scroller: {list:?} {more:?}");
}
