use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::connectors::{Brand, brand_of};
use super::menu::{Row, Section, Skill, commands_first, option_sections, rank_sections, skill_sections, slash_sections};

fn effort() -> Value {
    json!({ "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "low",
        "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High", "description": "Think longer" }] })
}

fn headings(sections: &[super::menu::Section]) -> Vec<String> {
    sections.iter().map(|s| s.heading.clone().unwrap_or_default()).collect()
}

#[test]
fn each_config_option_is_a_section_under_its_category_heading() {
    let model = json!({ "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "a",
        "options": [{ "value": "a", "name": "A" }] });
    let custom = json!({ "id": "tone", "name": "Tone", "type": "select", "currentValue": "x", "options": [{ "value": "x", "name": "X" }] });
    let sections = option_sections(&[model, effort(), custom], &BTreeMap::new(), None, "");
    assert_eq!(headings(&sections), ["Model", "Thinking Level", "Tone"]);
    assert_eq!(sections[1].items[1].description.as_deref(), Some("Think longer"));
}

#[test]
fn a_live_pick_marks_the_selected_value_over_the_advertised_one() {
    let live = BTreeMap::from([("effort".to_owned(), "high".to_owned())]);
    let sections = option_sections(&[effort()], &live, None, "");
    let rows: Vec<(String, bool)> = sections[0].items.iter().map(|i| (i.label.clone(), i.row.selected())).collect();
    assert_eq!(rows, [("Low".to_owned(), false), ("High".to_owned(), true)]);
    assert!(matches!(&sections[0].items[1].row, Row::Config { config_id, value_id, .. } if config_id == "effort" && value_id == "high"));
}

#[test]
fn a_duplicate_thinking_option_adds_no_second_section() {
    let mut second = effort();
    second["id"] = json!("effort-2");
    assert_eq!(headings(&option_sections(&[effort(), second], &BTreeMap::new(), None, "")), ["Thinking Level"]);
}

#[test]
fn the_filter_matches_value_names_descriptions_and_the_option_name() {
    let none = BTreeMap::new();
    let by_value = option_sections(&[effort()], &none, None, "hi");
    assert_eq!(by_value[0].items.len(), 1);
    assert_eq!(option_sections(&[effort()], &none, None, "longer")[0].items[0].label, "High");
    assert_eq!(option_sections(&[effort()], &none, None, "EFFORT")[0].items.len(), 2);
    assert!(option_sections(&[effort()], &none, None, "zzz").is_empty(), "an empty section is dropped");
}

#[test]
fn modes_show_only_without_config_options() {
    let modes = json!({ "currentModeId": "plan", "availableModes": [{ "id": "ask", "name": "Ask first" }, { "id": "plan", "name": "Plan", "description": "Read only" }] });
    let sections = option_sections(&[], &BTreeMap::new(), Some(&modes), "");
    assert_eq!(headings(&sections), ["Mode"]);
    assert!(matches!(&sections[0].items[1].row, Row::Mode { mode_id, selected: true } if mode_id == "plan"));
    assert_eq!(headings(&option_sections(&[effort()], &BTreeMap::new(), Some(&modes), "")), ["Thinking Level"]);
    assert!(option_sections(&[], &BTreeMap::new(), None, "").is_empty());
}

fn skill(name: &str, description: &str) -> Skill {
    Skill { name: name.into(), description: description.into(), scope: "project".into(), path: format!("/work/.agents/skills/{name}/SKILL.md") }
}

fn labels(sections: &[Section]) -> Vec<Vec<String>> {
    sections.iter().map(|s| s.items.iter().map(|i| i.label.clone()).collect()).collect()
}

#[test]
fn a_skill_name_typed_without_its_separators_still_matches() {
    let sections = slash_sections(&[], &[skill("poteto-mode", "Agent style"), skill("review", "Review code")], "potetomode");
    assert_eq!(labels(&sections), [["/poteto-mode"]]);
}

#[test]
fn a_description_substring_matches_below_every_name_hit() {
    let sections = slash_sections(&[], &[skill("notes", "Write a review summary"), skill("review", "Review code")], "review");
    assert_eq!(labels(&sections), [["/review", "/notes"]]);
}

#[test]
fn an_exact_name_ranks_above_a_longer_name_it_prefixes() {
    let sections = slash_sections(&[], &[skill("review-helper", "Helps"), skill("review", "Review code")], "review");
    assert_eq!(labels(&sections), [["/review", "/review-helper"]]);
}

#[test]
fn the_section_holding_the_strongest_match_comes_first() {
    let commands = [json!({ "name": "clear", "description": "Clear the conversation" })];
    let mut sections = slash_sections(&commands, &[skill("thermo-nuclear-review", "Deep audit")], "clear");
    rank_sections(&mut sections);
    assert_eq!(headings(&sections), ["Commands", "Skills"]);

    let mut sections = slash_sections(&[], &[skill("highlight", "Mark text")], "high");
    sections.extend(option_sections(&[effort()], &BTreeMap::new(), None, "high"));
    rank_sections(&mut sections);
    assert_eq!(headings(&sections), ["Thinking Level", "Skills"], "option sections rank with the skills and commands");
}

#[test]
fn an_empty_filter_keeps_the_listed_order() {
    let commands = [json!({ "name": "zeta" }), json!({ "name": "alpha" })];
    let mut sections = slash_sections(&commands, &[skill("review", "Review code"), skill("investigate", "Run an investigation")], "");
    sections.extend(option_sections(&[effort()], &BTreeMap::new(), None, ""));
    rank_sections(&mut sections);
    assert_eq!(headings(&sections), ["Skills", "Commands", "Thinking Level"]);
    assert_eq!(labels(&sections), [vec!["/review", "/investigate"], vec!["/zeta", "/alpha"], vec!["Low", "High"]]);
}

#[test]
fn with_the_dollar_menu_the_slash_lists_commands_first() {
    let commands = [json!({ "name": "clear" }), json!({ "name": "Review" }), json!({ "name": "skill:review" }), json!({ "name": "skill:tidy", "description": "Tidy up" })];
    let skills = [skill("review", "Review code")];
    let slash = commands_first(&commands, &skills, "");
    assert_eq!(headings(&slash), ["Commands", "Skills"]);
    assert_eq!(labels(&slash), [vec!["/clear", "/skill:tidy"], vec!["/review"]]);
    let listed = skill_sections(&commands, &skills, "");
    assert_eq!(headings(&listed), ["Skills"]);
    assert_eq!(labels(&listed), [["$review", "$tidy"]]);
    assert!(matches!(&listed[0].items[1].row, Row::Command { name, .. } if name == "skill:tidy"), "a skill only the agent knows is its command");
    assert_eq!(labels(&skill_sections(&commands, &skills, "tid")), [["$tidy"]]);
    assert!(skill_sections(&commands, &skills, "clear").is_empty());
}

#[test]
fn connector_names_pick_their_brand_logo() {
    assert_eq!(brand_of("My Gmail"), Some(Brand::Gmail));
    assert_eq!(brand_of("github-mcp"), Some(Brand::Github));
    assert_eq!(brand_of("NOTION"), Some(Brand::Notion));
    assert_eq!(brand_of("linear"), None);
}


fn entry(name: &str, rel_path: &str, dir: bool) -> super::menu::Entry {
    super::menu::Entry {
        name: name.into(),
        rel_path: rel_path.into(),
        abs_path: if dir { format!("/w/alpha/{rel_path}/") } else { format!("/w/alpha/{rel_path}") },
        dir,
        ignored: false,
    }
}

#[test]
fn file_name_entries_keep_directories_dedupe_and_cap_files_and_folders_independently() {
    let mut hits = vec![json!({ "path": "src/main.rs", "kind": "file", "ignored": false })];
    hits.push(json!({ "path": "src/main.rs", "kind": "file", "ignored": false }));
    for n in 1..110 {
        hits.push(json!({ "path": format!("src/file-{n}.rs"), "kind": "file", "ignored": false }));
    }
    for n in 0..25 {
        hits.push(json!({ "path": format!("src/dir-{n}"), "kind": "dir", "ignored": false }));
    }
    let entries = super::menu::file_name_entries("/w/alpha/", &json!({ "files": hits, "truncated": true })).expect("valid search hits");
    assert_eq!(entries.len(), 120, "100 files and 20 folders");
    assert_eq!(entries.iter().filter(|e| e.rel_path == "src/main.rs" && !e.dir).count(), 1, "duplicate paths collapse");
    assert!(entries[..100].iter().all(|e| !e.dir), "files come first");
    assert!(entries[100..].iter().all(|e| e.dir), "folders follow files");
    assert_eq!(entries[100].rel_path, "src/dir-0");
    assert_eq!(entries[119].rel_path, "src/dir-19");
    assert_eq!(entries[0].abs_path, "/w/alpha/src/main.rs");
    assert_eq!(entries[100].abs_path, "/w/alpha/src/dir-0/");
}

#[test]
fn mention_search_sections_order_local_hits_then_files_then_folders() {
    let chats = [super::menu::ChatRef { title: "alpha plan".into(), session_id: "chat-2".into(), agent: None, age: "now".into() }];
    let notes = [super::menu::NoteRef { id: "note-1".into(), title: "alpha note".into(), kind: "Note".into() }];
    let matches = vec![entry("main.rs", "src/main.rs", false), entry("src", "src", true)];
    let sections = super::menu::mention_sections(
        &super::menu::Panel::Root,
        Some("/w/alpha"),
        &chats,
        &notes,
        "alpha",
        None,
        &matches,
        &[],
        None,
    );
    let headings: Vec<Option<&str>> = sections.iter().map(|section| section.heading.as_deref()).collect();
    assert_eq!(headings, [Some("Conversations"), Some("Notes"), Some("Files"), Some("Folders")]);
    assert_eq!(sections[2].items[0].description.as_deref(), Some("src/main.rs"));
    assert_eq!(sections[3].items[0].description.as_deref(), Some("src"));
}

#[test]
fn explorer_root_places_recents_above_the_root_listing() {
    let recent = entry("main.rs", "src/main.rs", false);
    let listed = entry("Cargo.toml", "Cargo.toml", false);
    let sections = super::menu::mention_sections(
        &super::menu::Panel::Explorer("/w/alpha".into()),
        Some("/w/alpha"),
        &[],
        &[],
        "",
        Some(&super::menu::Listing::Ready(vec![listed])),
        &[],
        std::slice::from_ref(&recent),
        None,
    );
    assert_eq!(sections[0].heading.as_deref(), Some("Recent"));
    assert_eq!(sections[0].items[0].label, "main.rs");
    assert_eq!(sections[0].items[0].description.as_deref(), Some("src/main.rs"));
    assert_eq!(sections[1].heading.as_deref(), Some("alpha/"));
    assert_eq!(sections[1].items[0].label, "Cargo.toml");
    assert_eq!(sections[1].items[0].description, None);
}

#[test]
fn push_recent_dedupes_by_path_and_kind_moves_newest_first_and_caps_at_twenty() {
    let file = entry("same", "same", false);
    let dir = entry("same", "same", true);
    let mut list = vec![file.clone(), dir.clone()];
    for n in 0..25 {
        list.push(entry(&format!("f{n}"), &format!("f{n}"), false));
    }
    let next = super::menu::push_recent(&list, &file);
    assert_eq!(next.len(), 20);
    assert_eq!(next[0], file);
    assert_eq!(next.iter().filter(|e| e.rel_path == "same" && !e.dir).count(), 1, "the file dedupes itself");
    assert_eq!(next.iter().filter(|e| e.rel_path == "same" && e.dir).count(), 1, "a folder with the same relative path is distinct");
}

#[test]
fn recents_store_shape_round_trips_files_and_dirs() {
    let entries = vec![entry("main.rs", "src/main.rs", false), entry("src", "src", true)];
    let stored = super::menu::recents_value(&entries);
    assert_eq!(
        stored,
        json!([
            { "relPath": "src/main.rs", "name": "main.rs", "ignored": false },
            { "relPath": "src", "name": "src", "ignored": false, "kind": "dir" }
        ])
    );
    let parsed = super::menu::parse_recent_entries(&stored, "/w/alpha/").expect("stored recents parse");
    assert_eq!(parsed, entries);
}

#[test]
fn recents_past_the_store_cap_drop_the_oldest_first() {
    let entries = vec![entry("new.rs", "src/new.rs", false), entry("old.rs", "src/old.rs", false)];
    let one = super::menu::recents_value_with_cap(&entries[..1], usize::MAX);
    let cap = model::persistence::terminal_layout::stored_value_bytes(&one);
    let stored = super::menu::recents_value_with_cap(&entries, cap);
    assert_eq!(stored, json!([{ "relPath": "src/new.rs", "name": "new.rs", "ignored": false }]));
    assert_eq!(super::menu::recents_value_with_cap(&entries, usize::MAX).as_array().map(Vec::len), Some(2));
}

fn canvas_page() -> super::menu::CanvasListing {
    use super::menu::{CanvasPage, CanvasPick};
    let pick = |label: &str, id: &str, selection| CanvasPick { label: label.into(), ids: vec![id.into()], selection };
    super::menu::CanvasListing::Ready(CanvasPage {
        page_name: Some("ds4a".into()),
        selection: Some((pick("Button", "12", true), "INSTANCE · 64×24".into())),
        layers: vec![(pick("ds4a / Foundation", "1", false), "FRAME · 265×700".into()), (pick("Hero", "2", false), "FRAME".into())],
    })
}

fn mention(panel: &super::menu::Panel, filter: &str, canvas: Option<Option<&super::menu::CanvasListing>>) -> Vec<super::menu::Section> {
    super::menu::mention_sections(panel, Some("/w/alpha"), &[], &[], filter, None, &[], &[], canvas)
}

/// `categorySection` and `canvasSections`: an open canvas adds the Canvas category after
/// Explorer; its panel lists the selection, then the page's layers under the page name.
#[test]
fn an_open_canvas_lists_its_selection_and_page_layers() {
    use super::menu::{CanvasListing, Panel, Row};
    let labels = |sections: &[super::menu::Section]| sections.iter().flat_map(|s| s.items.iter().map(|i| i.label.clone())).collect::<Vec<_>>();
    assert_eq!(labels(&mention(&Panel::Root, "", None)), ["Conversations", "Explorer"], "no canvas open: no category");
    let root = mention(&Panel::Root, "", Some(None));
    assert_eq!(labels(&root), ["Conversations", "Explorer", "Canvas"]);
    assert_eq!(root[0].items[2].row, Row::Canvas);
    assert_eq!(mention(&Panel::Canvas, "", Some(None))[0].notice.as_deref(), Some(super::menu::LISTING_LOADING));
    assert_eq!(mention(&Panel::Canvas, "", Some(Some(&CanvasListing::Error)))[0].notice.as_deref(), Some(super::menu::CANVAS_ERROR));
    let page = canvas_page();
    let sections = mention(&Panel::Canvas, "", Some(Some(&page)));
    let headings: Vec<Option<&str>> = sections.iter().map(|s| s.heading.as_deref()).collect();
    assert_eq!(headings, [Some("Selection"), Some("ds4a")]);
    assert_eq!(labels(&sections), ["Button", "ds4a / Foundation", "Hero"]);
    assert_eq!(sections[0].items[0].description.as_deref(), Some("INSTANCE · 64×24"));
    assert!(matches!(&sections[0].items[0].row, Row::CanvasLayer(pick) if pick.selection && pick.ids == ["12"]));
    assert_eq!(labels(&mention(&Panel::Canvas, "her", Some(Some(&page)))), ["Hero"], "a query filters the layers by name");
    assert_eq!(labels(&mention(&Panel::Canvas, "select", Some(Some(&page)))), ["Button"], "the selection matches its own word");
}

fn chat(title: &str, agent: Option<&str>) -> super::menu::ChatRef {
    super::menu::ChatRef { title: title.into(), session_id: format!("s-{title}"), agent: agent.map(str::to_owned), age: "now".into() }
}

fn mention_rows(panel: &super::menu::Panel, chats: &[super::menu::ChatRef], filter: &str, matches: &[super::menu::Entry]) -> Vec<(Option<String>, Vec<String>)> {
    super::menu::mention_sections(panel, Some("/w/alpha"), chats, &[], filter, None, matches, &[], None)
        .into_iter()
        .map(|s| (s.heading, s.items.into_iter().map(|i| i.label).collect()))
        .collect()
}

#[test]
fn a_chat_title_typed_without_its_spaces_still_matches() {
    use super::menu::Panel;
    let chats = [chat("Fix sidebar", None), chat("Fuzzy slash command search", None)];
    let hit = vec!["Fuzzy slash command search".to_owned()];
    assert_eq!(mention_rows(&Panel::Root, &chats, "fuzzyslash", &[]), [(Some("Conversations".to_owned()), hit.clone())]);
    assert_eq!(mention_rows(&Panel::Conversations, &chats, "fuzzyslash", &[]), [(None::<String>, hit)]);
}

#[test]
fn an_agent_name_only_hit_ranks_below_every_title_hit() {
    let chats = [chat("Unrelated", Some("Claude")), chat("Claude mention fix", Some("Gemini"))];
    let rows = mention_rows(&super::menu::Panel::Conversations, &chats, "claude", &[]);
    assert_eq!(rows, [(None::<String>, vec!["Claude mention fix".to_owned(), "Unrelated".to_owned()])]);
}

#[test]
fn the_root_keeps_the_best_five_chats_not_the_first_five() {
    let mut chats: Vec<super::menu::ChatRef> = (0..6).map(|i| chat(&format!("Chat {i}"), Some("comp"))).collect();
    chats.push(chat("Compare runs", None));
    let rows = mention_rows(&super::menu::Panel::Root, &chats, "comp", &[]);
    assert_eq!(rows[0].1, ["Compare runs", "Chat 0", "Chat 1", "Chat 2", "Chat 3"]);
}

#[test]
fn a_strong_file_name_leads_a_weak_chat_title_at_the_root() {
    let chats = [chat("Pause the chat", None)];
    let rows = mention_rows(&super::menu::Panel::Root, &chats, "usechat", &[entry("use-chat.ts", "src/use-chat.ts", false)]);
    let headings: Vec<Option<&str>> = rows.iter().map(|(h, _)| h.as_deref()).collect();
    assert_eq!(headings, [Some("Files"), Some("Conversations")]);
}

#[test]
fn an_empty_mention_filter_keeps_the_listed_order() {
    let chats = [chat("Zeta", None), chat("Alpha", None)];
    let rows = mention_rows(&super::menu::Panel::Conversations, &chats, "", &[]);
    assert_eq!(rows, [(None::<String>, vec!["Zeta".to_owned(), "Alpha".to_owned()])]);
}

/// An installed skill wins over the agent's command of the same name, which would only send text.
#[test]
fn a_command_named_like_an_installed_skill_is_not_shown_twice() {
    let commands = ["Review", "skill:review", "skill: REVIEW ", "other", "reviewer", "skill:"].map(|name| json!({ "name": name }));
    let sections = slash_sections(&commands, &[skill("review", "Review code")], "");
    assert_eq!(labels(&sections), [vec!["/review"], vec!["/other", "/reviewer", "/skill:"]]);
    assert!(matches!(&sections[0].items[0].row, Row::Skill(kept) if kept.name == "review"), "the skill is the one that stays");
}
