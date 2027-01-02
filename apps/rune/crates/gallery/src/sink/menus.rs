//! The menus of the composer on sample data. The slash and mention menus stand open; the Add, mode
//! and connectors menus take the keyboard while open, so a press opens them.

use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{El, TextEdit, col, row};
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::connectors::{ConnectorRow, Connectors, ConnectorsAct, Footnote};
use ui::composer::controls::{ControlAct, ModeRow, ModeView};
use ui::composer::menu::{
    CanvasListing, CanvasPage, CanvasPick, ChatRef, Entry, LISTING_EMPTY, Listing, MENTION_EMPTY, MENTION_SEARCHING, NoteRef, Panel, SKILLS_EMPTY, Section, Skill, mention_sections,
    commands_first, option_sections, skill_sections, slash_sections,
};
use ui::composer::view::{Hooks, MenuView, TOOLS_CLOSE, TOOLS_HOVER};

use super::{cell, composer};
use crate::{Ctx, State};

/// Each sample with the height its menu stands over the composer.
pub const STATES: &[(&str, f32)] = &[
    ("slash", 290.0),
    ("slash modes", 290.0),
    ("no commands", 60.0),
    ("dollar skills", 160.0),
    ("dollar commands", 290.0),
    ("no skills", 60.0),
    ("mention root", 210.0),
    ("mention search", 290.0),
    ("mention ignored", 130.0),
    ("mention searching", 60.0),
    ("no files", 60.0),
    ("conversations", 160.0),
    ("no chats", 90.0),
    ("notes", 130.0),
    ("no notes", 90.0),
    ("explorer", 320.0),
    ("explorer folder", 320.0),
    ("explorer loading", 120.0),
    ("explorer error", 120.0),
    ("explorer empty", 120.0),
    ("canvas", 230.0),
    ("canvas empty", 90.0),
    ("canvas error", 90.0),
    ("canvas no match", 90.0),
    ("add", 0.0),
    ("mode", 0.0),
    ("connectors", 0.0),
    ("connectors empty", 0.0),
    ("connectors blocked", 0.0),
    ("connectors launcher", 0.0),
];

pub fn section(c: &Ctx) -> El {
    let width = (c.window.0.min(1240.0) - 64.0).min(560.0);
    row()
        .w_full()
        .flex_wrap()
        .items_end()
        .gap(32.0)
        .children(STATES.iter().map(|&(name, over)| cell(c.t, name, col().w(width).pt(over).child(state(c.t, c.s, name)))))
}

/// The key of the part of a sample that is open, in [`State::overlays`].
pub fn open_key(name: &str, part: &str) -> String {
    format!("sink-menu-{name}-{part}")
}

fn hooks(name: &str) -> Hooks<State> {
    let toggle = |part: &str| {
        let key = open_key(name, part);
        move |s: &mut State, open: bool| {
            s.overlays.close(&key);
            if open {
                s.overlays.open(key.clone());
            }
        }
    };
    let (add_menu, tools, mode, connectors) = (toggle("add"), toggle("tools"), toggle("mode"), toggle("connectors"));
    Hooks {
        add_menu: Rc::new(add_menu),
        add: Rc::new(move |s, what, _| match what {
            TOOLS_CLOSE => tools(s, false),
            TOOLS_HOVER | "tools" => tools(s, true),
            _ => {}
        }),
        control: Rc::new(move |s, act| {
            if let ControlAct::ModeMenu(open) = act {
                mode(s, open);
            }
        }),
        connectors: Rc::new(move |s, act| {
            if let ConnectorsAct::Open(open) = act {
                connectors(s, open);
            }
        }),
        ..composer::hooks()
    }
}

/// The composer with one of [`STATES`] over it.
pub fn state(t: &'static Tokens, s: &State, name: &str) -> El {
    let menu = listed(name);
    let edit = TextEdit::new(match name {
        _ if menu.is_none() => "",
        "slash" | "slash modes" => "/",
        "no commands" => "/deploy-everything",
        "dollar skills" => "$",
        "dollar commands" => "/",
        "no skills" => "$deploy-everything",
        "mention search" | "mention ignored" => "@comp",
        "mention searching" | "no files" | "no chats" | "no notes" | "canvas no match" => "@zzz",
        _ => "@",
    });
    let open = |part: &str| s.overlays.is_open(&open_key(name, part));
    let key = format!("sink-menu-{}", name.replace(' ', "-"));
    composer::draw(t, &s.icons, &key, "empty", &edit, &hooks(name), |spec| {
        spec.menu = menu;
        spec.add_open = open("add");
        spec.tools_open = open("tools");
        spec.skills_by_dollar = name.starts_with("dollar");
        spec.mode = Some(modes(open("mode")));
        spec.connectors = connectors(name, open("connectors"));
    })
}

fn modes(open: bool) -> ModeView {
    let mode = |id: &str, name: &str, says: &str| ModeRow { id: id.into(), name: name.into(), description: Some(says.into()) };
    ModeView {
        current: "default".into(),
        modes: vec![
            mode("default", "Default", "Asks before edits and commands"),
            mode("plan", "Plan", "Reads and plans, changes nothing"),
            mode("acceptEdits", "Accept edits", "Edits files, asks before commands"),
            mode("bypassPermissions", "Bypass Permissions", "Runs everything without asking"),
        ],
        agent_name: Some("Claude Code".into()),
        open,
        opencode: false,
        disabled: false,
    }
}

fn connectors(name: &str, open: bool) -> Connectors {
    let server = |name: &str, on: bool| ConnectorRow { id: name.into(), name: name.into(), on, needs_sign_in: !on, icon: None };
    let started = vec![server("GitHub", true), server("Notion", true)];
    let (rows, footnote) = match name {
        "connectors empty" => (Vec::new(), Footnote::None),
        "connectors launcher" => (started, Footnote::NextChat),
        "connectors blocked" => (started, Footnote::ReloadChat { blocked: Some("Wait until this reply finishes.".into()) }),
        _ => (vec![server("GitHub", true), server("Notion", true), server("Playwright", true), server("Linear", false)], Footnote::ReloadChat { blocked: None }),
    };
    Connectors { rows, footnote, open, disabled: false }
}

const ROOT: &str = "/w/troupe";

fn entry(path: &str) -> Entry {
    let dir = path.ends_with('/');
    let rel = path.trim_end_matches('/');
    Entry { name: rel.rsplit('/').next().unwrap_or(rel).into(), rel_path: rel.into(), abs_path: format!("{ROOT}/{path}"), dir, ignored: rel.starts_with("out/") }
}

fn commands() -> Vec<Value> {
    vec![
        json!({ "name": "compact", "description": "Summarize the chat to free context", "input": { "hint": "<optional instructions>" } }),
        json!({ "name": "clear", "description": "Start fresh in this chat" }),
        json!({ "name": "init", "description": "Write a CLAUDE.md for this project" }),
    ]
}

fn slash(name: &str) -> Vec<Section> {
    let skill = |name: &str, says: &str| Skill { name: name.into(), description: says.into(), scope: "project".into(), path: format!("{ROOT}/{name}") };
    let skills = [
        skill("perf-toolkit", "Run Troupe performance benchmarks and compare runs"),
        skill("matrix-review", "Review a parity matrix run and list differences"),
        skill("show-me-your-work", "Write a decision trail for a PR"),
    ];
    let modes = json!({ "currentModeId": "default", "availableModes": [{ "id": "default", "name": "Default" }, { "id": "plan", "name": "Plan" }] });
    let (commands, skills) = if name == "slash modes" { (commands().split_off(2), &skills[..0]) } else { (commands(), &skills[..]) };
    if name == "dollar skills" {
        return skill_sections(&commands, skills, "");
    }
    let mut sections = if name == "dollar commands" { commands_first(&commands, skills, "") } else { slash_sections(&commands, skills, "") };
    sections.extend(option_sections(&[], &BTreeMap::new(), Some(&modes), ""));
    sections
}

/// What the sample's slash or mention menu lists; `None` for a menu that a press opens.
fn listed(name: &str) -> Option<MenuView> {
    let chat = |title: &str, agent: &str, age: &str| ChatRef { title: title.into(), session_id: title.into(), agent: Some(agent.into()), age: age.into() };
    let note = |title: &str| NoteRef { id: title.into(), title: title.into(), kind: "markdown".into() };
    let layer = |label: &str, detail: &str, selection: bool| (CanvasPick { label: label.into(), ids: vec![label.into()], selection }, detail.to_owned());
    let chats = [chat("Composer V2 handoff review", "Claude Code", "2d"), chat("Agent completion prompts", "Codex", "5h"), chat("Release notes draft", "Gemini", "1w")];
    let notes = [note("Release checklist"), note("Composer findings")];
    let page = CanvasPage {
        page_name: Some("Page 1".into()),
        selection: Some(layer("Model Menu +1", "2 selected layers", true)),
        layers: vec![layer("Composer Stack", "FRAME · 768×92", false), layer("Model Menu", "FRAME · 340×546", false)],
    };
    let mention = |panel: Panel, filter: &str, listing: Option<Listing>, matches: &[Entry], recents: &[Entry], canvas: CanvasListing| {
        mention_sections(&panel, Some(ROOT), &chats, &notes, filter, listing.as_ref(), matches, recents, Some(Some(&canvas)))
    };
    let explorer = |dir: &str, listing: Listing, recents: &[Entry]| {
        let dir = format!("{ROOT}{dir}");
        mention(Panel::Explorer(dir), "", Some(listing), &[], recents, CanvasListing::Loading)
    };
    let canvas = |filter: &str, listing: CanvasListing| mention(Panel::Canvas, filter, None, &[], &[], listing);
    let search = |hits: &[&str]| {
        let hits: Vec<Entry> = hits.iter().map(|p| entry(p)).collect();
        mention(Panel::Root, "comp", None, &hits, &[], CanvasListing::Loading)
    };
    let (title, crumb, empty, sections) = match name {
        "slash" | "slash modes" | "dollar skills" | "dollar commands" => (None, "", "", slash(name)),
        "no skills" => (None, "", SKILLS_EMPTY, Vec::new()),
        "no commands" => (None, "", "No commands match. Try another name.", Vec::new()),
        "mention root" => (None, "", "", mention(Panel::Root, "", None, &[], &[], CanvasListing::Loading)),
        "mention search" => {
            let hits = ["src/renderer/components/chat/ChatInputBar.tsx", "src/renderer/components/chat/composer/ComposerFoot.tsx", "src/renderer/components/chat/composer/"];
            let mut sections = search(&hits);
            sections.sort_by_key(|s| ["Files", "Folders"].iter().position(|h| s.heading.as_deref() == Some(h)).unwrap_or(2));
            (None, "", "", sections)
        }
        "mention ignored" => {
            let mut sections = search(&["src/main/main.ts", "out/main/main.js"]);
            sections.retain(|s| s.heading.as_deref() == Some("Files"));
            (None, "", "", sections)
        }
        "mention searching" => (None, "", MENTION_SEARCHING, Vec::new()),
        "no files" => (None, "", MENTION_EMPTY, Vec::new()),
        "conversations" => (Some("Conversations"), "", "", mention(Panel::Conversations, "", None, &[], &[], CanvasListing::Loading)),
        "no chats" => (Some("Conversations"), "", "No chats match. Try another title.", Vec::new()),
        "notes" => (Some("Notes"), "", "", mention(Panel::Notes, "", None, &[], &[], CanvasListing::Loading)),
        "no notes" => (Some("Notes"), "", "No notes match. Try another title.", Vec::new()),
        "explorer" => {
            let listing = ["apps/", "docs/", "AGENTS.md", "package.json"].map(entry).to_vec();
            (Some("Explorer"), "", "", explorer("", Listing::Ready(listing), &["src/renderer/components/chat/ChatInputBar.tsx", "package.json"].map(entry)))
        }
        "explorer folder" => {
            let mut listing = ["agent-model-selector/", "composer/", "AgentChatPanel.tsx", "ChatInputBar.tsx", "ChatMessage.tsx"].map(entry).to_vec();
            listing.extend((0..279).map(|n| entry(&format!("Part{n}.tsx"))));
            (Some("Explorer"), "src/renderer/components/chat/", "", explorer("/src/renderer/components/chat", Listing::Ready(listing), &[]))
        }
        "explorer loading" => (Some("Explorer"), "apps/", "", explorer("/apps", Listing::Loading, &[])),
        "explorer error" => (Some("Explorer"), "dist/", "", explorer("/dist", Listing::Error, &[])),
        "explorer empty" => (Some("Explorer"), "tmp/", LISTING_EMPTY, explorer("/tmp", Listing::Ready(Vec::new()), &[])),
        "canvas" => (Some("Canvas"), "", "", canvas("", CanvasListing::Ready(page))),
        "canvas empty" => (Some("Canvas"), "", ui::composer::menu::CANVAS_EMPTY, canvas("", CanvasListing::Ready(CanvasPage::default()))),
        "canvas error" => (Some("Canvas"), "", "", canvas("", CanvasListing::Error)),
        "canvas no match" => (Some("Canvas"), "", ui::composer::menu::CANVAS_NO_MATCH, canvas("zzz", CanvasListing::Ready(page))),
        _ => return None,
    };
    Some(MenuView { sections, highlight: 0, title: title.map(str::to_owned), crumb: crumb.to_owned(), empty })
}
