use client::ws::Command;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::menu::{self, Item, Row};

use crate::composer::Host;
use crate::composer_mentions::{MentionRecents, mention_recents_partition, mention_search_path, rebase_recent};
use crate::tests::loaded;

fn chat() -> (crate::State, Host) {
    let mut s = loaded();
    s.install_new_chat("chat-1", "agent-1");
    (s, Host::Chat("chat-1".into()))
}

fn store_keys(s: &crate::State, kind: WsRequestType) -> Vec<String> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: got, payload, .. } if *got == kind => payload.get("key").and_then(Value::as_str).map(str::to_owned),
            _ => None,
        })
        .collect()
}

fn store_writes(s: &crate::State) -> Vec<(String, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::StoreWrite, payload, .. } => Some((
                payload.get("key").and_then(Value::as_str).unwrap_or_default().to_owned(),
                payload.get("value").cloned().unwrap_or(Value::Null),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn mention_file_search_debounces_requeries_and_drops_stale_answers() {
    let (mut s, host) = chat();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    s.draft_mut(&host).edit.insert("@ru");
    s.composer_changed(&host);
    {
        let search = &s.draft(&host).expect("draft").mention_search;
        assert_eq!(search.query, "ru");
        assert_eq!(search.root.as_deref(), Some(root.as_str()));
        assert_eq!(search.due, Some(0.18), "a two-character query uses the long debounce");
    }
    assert_eq!(
        mention_search_path(&root, "ru"),
        "/search/file-names?root=%2Fw%2Falpha&query=ru&includeIgnored=true",
        "the GET route and encoding match the web facade"
    );
    let (changed, next) = s.mention_search_tick();
    assert!(!changed, "the debounce has not elapsed");
    assert_eq!(next, Some(0.18));
    s.now = 0.18;
    let (changed, next) = s.mention_search_tick();
    assert!(changed, "the due search fires");
    assert_eq!(next, None);
    assert!(!s.draft(&host).expect("draft").mention_search.pending, "without a host the fired search is not left loading");

    s.draft_mut(&host).edit.clear();
    s.draft_mut(&host).edit.insert("@rus");
    s.composer_changed(&host);
    let generation = s.draft(&host).expect("draft").mention_search.generation;
    assert_eq!(s.draft(&host).expect("draft").mention_search.due, Some(0.27), "three characters use the short debounce");
    {
        let search = &mut s.draft_mut(&host).mention_search;
        search.pending = true;
    }
    s.mention_searched(
        &host,
        generation - 1,
        &root,
        Ok(json!({ "files": [{ "path": "stale.rs", "kind": "file", "ignored": false }], "truncated": false })),
    );
    assert!(s.draft(&host).expect("draft").mention_search.pending, "an older generation cannot settle the current search");
    assert!(s.draft(&host).expect("draft").mention_search.matches.is_empty());
    s.mention_searched(
        &host,
        generation,
        &root,
        Ok(json!({ "files": [
            { "path": "src/main.rs", "kind": "file", "ignored": false },
            { "path": "src", "kind": "dir", "ignored": false }
        ], "truncated": false })),
    );
    let search = &s.draft(&host).expect("draft").mention_search;
    assert!(!search.pending);
    assert_eq!(search.matches.len(), 2, "file-name hits keep files and directories");
    assert_eq!(search.matches[0].abs_path, format!("{root}/src/main.rs"));
    assert_eq!(search.matches[1].abs_path, format!("{root}/src/"));
}

#[test]
fn mention_file_hits_render_files_then_folders_in_root_and_explorer() {
    let (mut s, host) = chat();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    let file = menu::Entry {
        name: "main.rs".into(),
        rel_path: "src/main.rs".into(),
        abs_path: format!("{root}/src/main.rs"),
        dir: false,
        ignored: false,
    };
    let dir = menu::Entry {
        name: "src".into(),
        rel_path: "src".into(),
        abs_path: format!("{root}/src/"),
        dir: true,
        ignored: false,
    };
    s.draft_mut(&host).edit.insert("@mai");
    s.draft_mut(&host).mention_search.matches = vec![file.clone(), dir.clone()];
    let view = s.menu_view(&host).expect("root mention menu");
    let headings: Vec<Option<&str>> = view.sections.iter().map(|section| section.heading.as_deref()).collect();
    assert_eq!(headings, [Some("Files"), Some("Folders")]);
    assert_eq!(view.sections[0].items[0].description.as_deref(), Some("src/main.rs"));
    assert_eq!(view.sections[1].items[0].description.as_deref(), Some("src"));
    assert!(matches!(view.sections[1].items[0].row, Row::Dir(_)));

    s.draft_mut(&host).mention_search.matches.clear();
    s.draft_mut(&host).mention_search.pending = true;
    assert_eq!(s.menu_view(&host).expect("loading mention menu").empty, menu::MENTION_SEARCHING);
    s.draft_mut(&host).mention_search.pending = false;
    assert_eq!(s.menu_view(&host).expect("empty mention menu").empty, menu::MENTION_EMPTY);

    s.draft_mut(&host).mention_search.matches = vec![file, dir];
    s.draft_mut(&host).panel = menu::Panel::Explorer(root);
    let view = s.menu_view(&host).expect("explorer mention menu");
    let headings: Vec<Option<&str>> = view.sections.iter().map(|section| section.heading.as_deref()).collect();
    assert_eq!(headings, [Some("Files"), Some("Folders")], "an Explorer query searches the project, not the open folder");
}

#[test]
fn mention_recents_read_scoped_then_legacy_and_render_at_the_explorer_root() {
    let (mut s, host) = chat();
    s.session.device_id = "dev-1".into();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    s.draft_mut(&host).edit.insert("@");
    s.composer_changed(&host);
    let scoped_key = "device/dev-1/acp/mention-recents/p-a%00%2Fw%2Falpha";
    assert!(
        store_keys(&s, WsRequestType::StoreRead).iter().any(|key| key == scoped_key),
        "the scoped recents key is read once the mention menu opens"
    );

    let partition = mention_recents_partition("p-a", &root);
    s.mention_recents_read(
        partition.clone(),
        false,
        Err(WsError { code: "KEY_NOT_FOUND".into(), message: "missing".into(), details: None }),
    );
    assert!(
        store_keys(&s, WsRequestType::StoreRead).iter().any(|key| key == "device/dev-1/acp/mention-recents"),
        "a missing scoped key falls back to the legacy map"
    );
    let mut legacy = serde_json::Map::new();
    legacy.insert(
        partition.clone(),
        json!([
            { "relPath": "src/main.rs", "name": "main.rs", "ignored": false },
            { "relPath": "src", "name": "src", "ignored": false, "kind": "dir" }
        ]),
    );
    s.mention_recents_read(
        partition.clone(),
        true,
        Ok(Some(json!({ "revision": 3, "value": Value::Object(legacy) }))),
    );
    let recents = &s.session.composer.mention_recents[&partition].entries;
    assert_eq!(recents.len(), 2);
    assert_eq!(recents[0].abs_path, format!("{root}/src/main.rs"));
    assert_eq!(recents[1].abs_path, format!("{root}/src/"));

    s.session.composer.listings.insert(root.clone(), menu::Listing::Ready(Vec::new()));
    s.draft_mut(&host).panel = menu::Panel::Explorer(root.clone());
    let view = s.menu_view(&host).expect("explorer root menu");
    assert_eq!(view.sections[0].heading.as_deref(), Some("Recent"));
    assert_eq!(view.sections[0].items[0].description.as_deref(), Some("src/main.rs"));
    assert_eq!(view.sections[1].heading.as_deref(), Some("alpha/"));
}

#[test]
fn picking_a_file_pushes_a_deduped_recent_and_writes_the_scoped_device_key() {
    let (mut s, host) = chat();
    s.session.device_id = "dev-1".into();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    let partition = mention_recents_partition("p-a", &root);
    let stale = menu::Entry {
        name: "main.rs".into(),
        rel_path: "src/main.rs".into(),
        abs_path: format!("{root}/src/main.rs"),
        dir: false,
        ignored: false,
    };
    s.session.composer.mention_recents.insert(partition.clone(), MentionRecents { entries: vec![stale.clone()], loaded: true, picked_early: false, failed: false });
    s.draft_mut(&host).edit.insert("@mai");
    let item = Item { label: "main.rs".into(), description: Some("src/main.rs".into()), row: Row::File(stale) };
    let mut tx = rune::Tx::default();
    s.composer_pick(&host, &item, &mut tx);
    let entries = &s.session.composer.mention_recents[&partition].entries;
    assert_eq!(entries.len(), 1, "the same file moves to the front instead of duplicating");
    let writes = store_writes(&s);
    let write = writes
        .iter()
        .find(|(key, _)| key == "device/dev-1/acp/mention-recents/p-a%00%2Fw%2Falpha")
        .expect("the scoped recents write");
    assert_eq!(
        model::persistence::unwrap_stored(write.1.clone()),
        json!([{ "relPath": "src/main.rs", "name": "main.rs", "ignored": false }]),
        "files omit kind in the stored shape"
    );
}

#[test]
fn a_pick_before_the_recents_read_lands_merges_into_the_stored_history() {
    let (mut s, host) = chat();
    s.session.device_id = "dev-1".into();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    let partition = mention_recents_partition("p-a", &root);
    s.draft_mut(&host).edit.insert("@new");
    let picked = menu::Entry {
        name: "new.rs".into(),
        rel_path: "src/new.rs".into(),
        abs_path: format!("{root}/src/new.rs"),
        dir: false,
        ignored: false,
    };
    let item = Item { label: "new.rs".into(), description: None, row: Row::File(picked) };
    let mut tx = rune::Tx::default();
    s.composer_pick(&host, &item, &mut tx);
    let recents_writes = |s: &crate::State| store_writes(s).into_iter().filter(|(key, _)| key.contains("mention-recents")).collect::<Vec<_>>();
    assert!(recents_writes(&s).is_empty(), "no write before the stored history is read");
    s.mention_recents_read(
        partition.clone(),
        false,
        Ok(Some(json!({ "revision": 1, "value": [{ "relPath": "src/old.rs", "name": "old.rs", "ignored": false }] }))),
    );
    let names: Vec<&str> = s.session.composer.mention_recents[&partition].entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["new.rs", "old.rs"], "the early pick sits on top of the stored history");
    let writes = recents_writes(&s);
    let (_, value) = writes.last().expect("the merged list is written");
    assert_eq!(
        model::persistence::unwrap_stored(value.clone()),
        json!([
            { "relPath": "src/new.rs", "name": "new.rs", "ignored": false },
            { "relPath": "src/old.rs", "name": "old.rs", "ignored": false }
        ])
    );
}

fn key(s: &mut crate::State, host: &Host, key: rune::Key) -> bool {
    let mut tx = rune::Tx::default();
    s.composer_key(host, &rune::KeyEvent { key, mods: rune::Mods::default() }, &mut tx)
}

fn highlight(s: &mut crate::State, host: &Host, label: &str) {
    let view = s.menu_view(host).expect("the mention menu is open");
    let row = menu::flat(&view.sections).iter().position(|item| item.label == label).expect("the row");
    s.draft_mut(host).highlight = row;
}

fn panel(s: &crate::State, host: &Host) -> menu::Panel {
    s.draft(host).map(|d| d.panel.clone()).expect("the draft")
}

fn notices(s: &crate::State, host: &Host) -> Vec<String> {
    let view = s.menu_view(host).expect("the mention menu is open");
    view.sections.iter().filter_map(|section| section.notice.clone()).collect()
}

fn folder(root: &str, rel: &str) -> menu::Entry {
    menu::Entry {
        name: rel.rsplit('/').next().unwrap_or(rel).into(),
        rel_path: rel.into(),
        abs_path: format!("{root}/{rel}/"),
        dir: true,
        ignored: false,
    }
}

#[test]
fn backspace_after_a_search_drill_pops_back_to_the_mention_root() {
    let (mut s, host) = chat();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    s.draft_mut(&host).edit.insert("@deep");
    s.draft_mut(&host).mention_search.matches = vec![folder(&root, "src/deep")];
    highlight(&mut s, &host, "deep");
    assert!(key(&mut s, &host, rune::Key::Right));
    assert_eq!(panel(&s, &host), menu::Panel::Explorer(format!("{root}/src/deep")));
    assert!(key(&mut s, &host, rune::Key::Backspace), "Backspace on the cleared query goes back");
    assert_eq!(panel(&s, &host), menu::Panel::Root, "back returns to the panel the drill started from");
    assert!(!s.session.composer.listings.contains_key(&format!("{root}/src")), "no unlisted parent folder opens");
    assert!(notices(&s, &host).is_empty(), "nothing waits on a listing that never loads");
    let labels: Vec<String> = menu::flat(&s.menu_view(&host).expect("root menu").sections).iter().map(|i| i.label.clone()).collect();
    assert!(labels.contains(&"Explorer".to_owned()));
}

#[test]
fn backspace_after_drilling_from_an_explorer_folder_returns_to_that_folder() {
    let (mut s, host) = chat();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    s.session.composer.listings.insert(root.clone(), menu::Listing::Ready(vec![folder(&root, "src")]));
    s.session.composer.listings.insert(format!("{root}/src"), menu::Listing::Ready(Vec::new()));
    s.draft_mut(&host).edit.insert("@");
    highlight(&mut s, &host, "Explorer");
    assert!(key(&mut s, &host, rune::Key::Right));
    highlight(&mut s, &host, "src");
    assert!(key(&mut s, &host, rune::Key::Enter));
    assert_eq!(panel(&s, &host), menu::Panel::Explorer(format!("{root}/src")));
    // From folder A (`src`), a project search drills into folder B elsewhere (`lib/zz`).
    s.draft_mut(&host).edit.insert("zz");
    s.draft_mut(&host).mention_search.matches = vec![folder(&root, "lib/zz")];
    highlight(&mut s, &host, "zz");
    assert!(key(&mut s, &host, rune::Key::Right));
    assert_eq!(panel(&s, &host), menu::Panel::Explorer(format!("{root}/lib/zz")));
    assert!(key(&mut s, &host, rune::Key::Backspace));
    assert_eq!(panel(&s, &host), menu::Panel::Explorer(format!("{root}/src")), "back pops to folder A, not B's parent");
    assert!(notices(&s, &host).iter().all(|n| n != menu::LISTING_LOADING), "folder A shows its kept listing");
    assert!(key(&mut s, &host, rune::Key::Left));
    assert_eq!(panel(&s, &host), menu::Panel::Explorer(root));
    assert!(key(&mut s, &host, rune::Key::Backspace));
    assert_eq!(panel(&s, &host), menu::Panel::Root);
    assert!(!key(&mut s, &host, rune::Key::Backspace), "the root has nowhere to go back to");
}

#[test]
fn escape_in_a_drilled_panel_closes_the_menu_and_reopens_at_the_root() {
    let (mut s, host) = chat();
    s.draft_mut(&host).edit.insert("@");
    highlight(&mut s, &host, "Conversations");
    assert!(key(&mut s, &host, rune::Key::Right));
    assert_eq!(panel(&s, &host), menu::Panel::Conversations);
    assert!(key(&mut s, &host, rune::Key::Escape));
    assert!(s.menu_view(&host).is_none(), "Escape closes the picker from any panel");
    assert_eq!(panel(&s, &host), menu::Panel::Root);
    assert!(s.draft(&host).is_some_and(|d| d.panel_stack.is_empty()));
}

#[test]
fn a_project_at_the_filesystem_root_keeps_explorer_and_lists_slash() {
    let (mut s, host) = chat();
    let mut list = s.session.chats.list().to_vec();
    list[0].cwd = Some("/".into());
    s.session.chats.replace(list);
    s.draft_mut(&host).edit.insert("@");
    highlight(&mut s, &host, "Explorer");
    assert!(key(&mut s, &host, rune::Key::Right));
    assert_eq!(panel(&s, &host), menu::Panel::Explorer(String::new()));
    assert_eq!(menu::listing_path(""), "/", "the normalized `/` root reads `/`");
    assert_eq!(s.session.composer.listings.get(""), Some(&menu::Listing::Loading));
    s.listing_read(String::new(), "", Ok(json!([{ "name": "etc", "type": "directory" }, { "name": "init", "type": "file" }])));
    let view = s.menu_view(&host).expect("the Explorer panel");
    let rows: Vec<(String, String)> = menu::flat(&view.sections)
        .iter()
        .map(|i| match &i.row {
            Row::Dir(e) | Row::File(e) => (i.label.clone(), e.abs_path.clone()),
            _ => (i.label.clone(), String::new()),
        })
        .collect();
    assert!(rows.contains(&("etc".to_owned(), "/etc/".to_owned())), "{rows:?}");
    assert!(rows.contains(&("init".to_owned(), "/init".to_owned())), "{rows:?}");
}

#[test]
fn a_failed_recents_read_stays_unresolved_and_retries_before_any_write() {
    let (mut s, host) = chat();
    s.session.device_id = "dev-1".into();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    let partition = mention_recents_partition("p-a", &root);
    s.draft_mut(&host).edit.insert("@new");
    let picked = menu::Entry {
        name: "new.rs".into(),
        rel_path: "src/new.rs".into(),
        abs_path: format!("{root}/src/new.rs"),
        dir: false,
        ignored: false,
    };
    let item = Item { label: "new.rs".into(), description: None, row: Row::File(picked) };
    let mut tx = rune::Tx::default();
    s.composer_pick(&host, &item, &mut tx);
    let recents_writes = |s: &crate::State| store_writes(s).into_iter().filter(|(key, _)| key.contains("mention-recents")).collect::<Vec<_>>();
    let scoped_reads = |s: &crate::State| store_keys(s, WsRequestType::StoreRead).iter().filter(|k| k.contains("mention-recents/")).count();
    assert_eq!(scoped_reads(&s), 1);
    s.mention_recents_read(
        partition.clone(),
        false,
        Err(WsError { code: "SOCKET_CLOSED".into(), message: "closed".into(), details: None }),
    );
    assert!(recents_writes(&s).is_empty(), "a failed read never writes the picks over the stored history");
    assert!(!s.session.composer.mention_recents[&partition].loaded);
    s.ensure_mention_recents(&host, false);
    assert_eq!(scoped_reads(&s), 1, "the search poll does not retry a failed read");
    s.draft_mut(&host).edit.insert(" @");
    s.composer_changed(&host);
    assert_eq!(scoped_reads(&s), 2, "the next menu open reads the stored history again");
    assert!(recents_writes(&s).is_empty());
    s.mention_recents_read(
        partition.clone(),
        false,
        Ok(Some(json!({ "revision": 1, "value": [{ "relPath": "src/old.rs", "name": "old.rs", "ignored": false }] }))),
    );
    let names: Vec<&str> = s.session.composer.mention_recents[&partition].entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["new.rs", "old.rs"], "the retried read merges the early pick on top");
    assert_eq!(recents_writes(&s).len(), 1);
}

#[test]
fn a_project_at_slash_searches_file_names_under_slash() {
    assert_eq!(mention_search_path("", "ma"), "/search/file-names?root=%2F&query=ma&includeIgnored=true");
    assert_eq!(mention_search_path("/w/alpha", "ma"), "/search/file-names?root=%2Fw%2Falpha&query=ma&includeIgnored=true");
}

#[test]
fn a_recent_picked_from_another_roots_listing_is_stored_relative_to_this_composer() {
    let (mut s, host) = chat();
    s.session.device_id = "dev-1".into();
    let mut list = s.session.chats.list().to_vec();
    list[0].cwd = Some("/w/alpha/src".into());
    s.session.chats.replace(list);
    let partition = mention_recents_partition("p-a", "/w/alpha/src");
    s.session.composer.mention_recents.insert(partition.clone(), MentionRecents { loaded: true, ..Default::default() });
    // The `/w/alpha/src` listing was read by a composer rooted at `/w/alpha`.
    let shared = menu::Entry {
        name: "main.rs".into(),
        rel_path: "src/main.rs".into(),
        abs_path: "/w/alpha/src/main.rs".into(),
        dir: false,
        ignored: false,
    };
    s.draft_mut(&host).edit.insert("@");
    let item = Item { label: "main.rs".into(), description: None, row: Row::File(shared) };
    let mut tx = rune::Tx::default();
    s.composer_pick(&host, &item, &mut tx);
    let entries = &s.session.composer.mention_recents[&partition].entries;
    assert_eq!(entries[0].rel_path, "main.rs");
    let stored = menu::recents_value(entries);
    let parsed = menu::parse_recent_entries(&stored, "/w/alpha/src").expect("stored recents parse");
    assert_eq!(parsed[0].abs_path, "/w/alpha/src/main.rs", "the reloaded recent points at the picked file");
}

#[test]
fn the_composers_own_folder_is_not_stored_as_a_recent() {
    let folder = menu::Entry {
        name: "src".into(),
        rel_path: "src".into(),
        abs_path: "/w/alpha/src/".into(),
        dir: true,
        ignored: false,
    };
    assert_eq!(rebase_recent(&folder, "/w/alpha/src"), None, "no relative path to store");
    assert_eq!(rebase_recent(&folder, "/w/alpha").map(|e| e.rel_path), Some("src".to_owned()));
    let outside = menu::Entry { abs_path: "/x/y/".into(), ..folder.clone() };
    assert_eq!(rebase_recent(&outside, "/w/alpha"), Some(outside.clone()));
}

/// The host lists chat-2 (continuing chat-0 after a switch) with its agent config, never
/// opened here; chat-2's agent is "Chat Scenario Agent".
fn listed_with_agent(s: &mut crate::State) {
    let six_minutes_ago = crate::ids::now_ms() - 6.0 * 60_000.0 - 1_000.0;
    let row = |id: &str, from: Option<&str>, at: f64| {
        json!({ "sessionId": id, "projectId": "p-a", "title": format!("Title {id}"), "stableAgentNamespace": "config:scenario", "continuedFrom": from, "createdAt": at, "lastActivityAt": at })
    };
    s.chats_listed(Ok(Some(json!([row("chat-1", None, six_minutes_ago), row("chat-2", Some("chat-0"), six_minutes_ago), row("chat-0", None, 1.0)]))));
    s.session.chat.acp.agent_configs = vec![json!({ "id": "scenario", "name": "Chat Scenario Agent", "command": "x" }).as_object().cloned().expect("a config")];
}

#[test]
fn a_conversation_row_names_its_agent_and_age_once_per_conversation() {
    let (mut s, host) = chat();
    listed_with_agent(&mut s);
    s.draft_mut(&host).edit.insert("@");
    highlight(&mut s, &host, "Conversations");
    assert!(key(&mut s, &host, rune::Key::Right));
    let view = s.menu_view(&host).expect("the conversations panel");
    let chats: Vec<menu::ChatRef> = menu::flat(&view.sections)
        .into_iter()
        .filter_map(|item| match &item.row {
            Row::Chat(chat) => Some(chat.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        chats,
        [menu::ChatRef { title: "Title chat-2".into(), session_id: "chat-2".into(), agent: Some("Chat Scenario Agent".into()), age: "6m".into() }],
        "the composer's own chat is left out and the switched chat-0 folds into chat-2"
    );
}

#[test]
fn landing_file_hits_move_the_highlight_back_to_the_top() {
    let (mut s, host) = chat();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    s.draft_mut(&host).edit.insert("@review");
    s.composer_changed(&host);
    let generation = s.draft(&host).expect("draft").mention_search.generation;
    s.draft_mut(&host).mention_search.pending = true;
    s.draft_mut(&host).highlight = 2;

    s.mention_searched(&host, generation - 1, &root, Ok(json!({ "files": [], "truncated": false })));
    assert_eq!(s.draft(&host).expect("draft").highlight, 2, "a stale answer leaves the highlight alone");

    s.mention_searched(
        &host,
        generation,
        &root,
        Ok(json!({ "files": [{ "path": "review", "kind": "file", "ignored": false }], "truncated": false })),
    );
    assert_eq!(s.draft(&host).expect("draft").highlight, 0, "the ranked rows can reorder sections, so the highlight restarts at the best row");
}

#[test]
fn an_empty_file_answer_keeps_the_highlight() {
    let (mut s, host) = chat();
    let root = s.root_of(&host).expect("chat-1 is in alpha");
    s.draft_mut(&host).edit.insert("@review");
    s.composer_changed(&host);
    let generation = s.draft(&host).expect("draft").mention_search.generation;
    s.draft_mut(&host).mention_search.pending = true;
    s.draft_mut(&host).highlight = 2;

    s.mention_searched(&host, generation, &root, Ok(json!({ "files": [], "truncated": false })));
    assert_eq!(s.draft(&host).expect("draft").highlight, 2, "no file rows landed, so the rows and the highlight stay put");
}
