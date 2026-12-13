//! The bubble chips' skill index: read per project root from `/skills-index`, again on a later
//! mount once stale or failed, keyed case-insensitively with the first path winning, and the
//! note colours by id.

use rune::Runtime;
use serde_json::json;

use super::{INDEX_TTL_SECS, hooks, index_of};
use crate::State;
use crate::composer_accounts_tests::{claude_chat, settle};

const CHAT: &str = "chat-1";
const ROOT: &str = "/w/alpha";

/// Opens and draws another chat of the same project: a mount of its skill index.
fn show_chat_of_the_project(rt: &mut Runtime<State>, id: &str) {
    rt.state.session.composer.launched.insert(id.into(), crate::composer::Launched { project_id: "p-a".into(), cwd: "/work".into() });
    rt.state.session.workspace.step(model::workspace::Event::AddAgentChatTab(id.into(), None));
    settle(rt);
}

fn fetched_at(rt: &Runtime<State>) -> f64 {
    rt.state.session.chat.skill_index.get(ROOT).map_or(f64::NAN, |entry| entry.fetched_at)
}

fn loading(rt: &Runtime<State>) -> bool {
    rt.state.session.chat.skill_index.get(ROOT).is_some_and(|entry| entry.loading)
}

#[test]
fn the_index_keys_names_case_insensitively_and_keeps_the_first_path() {
    let index = index_of(json!([
        { "name": " Review ", "path": "/a/review/SKILL.md" },
        { "name": "review", "path": "/b/review/SKILL.md" },
        { "name": "", "path": "/c/SKILL.md" },
    ]))
    .expect("entries");
    assert_eq!(index.len(), 1);
    assert_eq!(index.get("review").map(String::as_str), Some("/a/review/SKILL.md"));
}

#[test]
fn the_shown_chat_reads_its_projects_index_once_and_its_chips_resolve() {
    let mut rt = claude_chat();
    rt.state.session.host = Some(crate::host::Host::quiet());
    rt.state.chat_changes_tick();
    assert!(rt.state.session.chat.skill_index.contains_key(ROOT), "the chat's project root is being indexed");
    assert_eq!(rt.state.skills_index_root(CHAT), ROOT);
    rt.state.skill_index_read(ROOT.into(), Ok(json!([{ "name": "review", "path": "/s/review/SKILL.md" }])));
    rt.state.chat_changes_tick();
    assert_eq!(rt.state.session.chat.skill_index.len(), 1, "a second tick reads nothing more");
    let chips = hooks(&rt.state, Some(CHAT));
    assert_eq!((chips.skill_file)("Review").as_deref(), Some("/s/review/SKILL.md"));
    assert_eq!((chips.skill_file)("missing"), None);
    settle(&mut rt);
}

#[test]
fn a_failed_read_leaves_every_chip_static_until_a_chat_is_shown_again() {
    let mut rt = claude_chat();
    rt.state.session.host = Some(crate::host::Host::quiet());
    rt.state.chat_changes_tick();
    rt.state.skill_index_read(ROOT.into(), Ok(json!({ "unexpected": true })));
    let chips = hooks(&rt.state, Some(CHAT));
    assert_eq!((chips.skill_file)("review"), None);
    rt.state.chat_changes_tick();
    assert!(!loading(&rt), "it is not retried every frame");
    show_chat_of_the_project(&mut rt, "chat-2");
    rt.state.chat_changes_tick();
    assert!(loading(&rt), "showing a chat of the project reads it again");
    rt.state.skill_index_read(ROOT.into(), Ok(json!([{ "name": "review", "path": "/s/review/SKILL.md" }])));
    assert_eq!((hooks(&rt.state, Some(CHAT)).skill_file)("review").as_deref(), Some("/s/review/SKILL.md"));
}

#[test]
fn a_stale_index_is_read_again_on_the_next_mount_only() {
    let mut rt = claude_chat();
    rt.state.session.host = Some(crate::host::Host::quiet());
    rt.state.chat_changes_tick();
    rt.state.skill_index_read(ROOT.into(), Ok(json!([{ "name": "review", "path": "/s/review/SKILL.md" }])));
    rt.state.now += INDEX_TTL_SECS - 1.0;
    show_chat_of_the_project(&mut rt, "chat-2");
    rt.state.chat_changes_tick();
    assert!(!loading(&rt), "a fresh index is reused");
    rt.state.now += 2.0;
    settle(&mut rt);
    rt.state.chat_changes_tick();
    assert!(!loading(&rt), "a shown chat does not poll its index");
    show_chat_of_the_project(&mut rt, "chat-3");
    rt.state.chat_changes_tick();
    assert!(loading(&rt), "the next mount reads the stale index again");
    assert_eq!(
        (hooks(&rt.state, Some(CHAT)).skill_file)("review").as_deref(),
        Some("/s/review/SKILL.md"),
        "the chips keep the last index while the read is out"
    );
}

#[test]
fn a_note_chip_takes_its_notes_colour() {
    let mut rt = claude_chat();
    let note = model::notes::ThreadNote { id: "n-1".into(), chat_id: CHAT.into(), color: model::notes::NoteColor::Violet, ..Default::default() };
    rt.state.session.chat.notes.by_chat.insert(CHAT.into(), vec![note]);
    let chips = hooks(&rt.state, Some(CHAT));
    assert_eq!((chips.note_color)("n-1"), Some(model::notes::NoteColor::Violet));
    assert_eq!((chips.note_color)("n-2"), None);
}

#[test]
fn a_note_chip_only_resolves_its_own_chats_notes() {
    let mut rt = claude_chat();
    let mine = model::notes::ThreadNote { id: "n-1".into(), chat_id: CHAT.into(), color: model::notes::NoteColor::Violet, ..Default::default() };
    let other = model::notes::ThreadNote { id: "n-2".into(), chat_id: "chat-2".into(), color: model::notes::NoteColor::Amber, ..Default::default() };
    rt.state.session.chat.notes.by_chat.insert(CHAT.into(), vec![mine]);
    rt.state.session.chat.notes.by_chat.insert("chat-2".into(), vec![other]);
    let chips = hooks(&rt.state, Some(CHAT));
    assert_eq!((chips.note_color)("n-1"), Some(model::notes::NoteColor::Violet));
    assert_eq!((chips.note_color)("n-2"), None, "another chat's note is not chipped here");
}

#[test]
fn a_new_host_drops_a_cached_index_before_its_ttl() {
    let mut rt = claude_chat();
    rt.state.session.host = Some(crate::host::Host::quiet());
    rt.state.chat_changes_tick();
    rt.state.skill_index_read(ROOT.into(), Ok(json!([{ "name": "review", "path": "/old/review/SKILL.md" }])));
    assert_eq!((hooks(&rt.state, Some(CHAT)).skill_file)("review").as_deref(), Some("/old/review/SKILL.md"));
    rt.state.skill_index_host_replaced();
    assert_eq!((hooks(&rt.state, Some(CHAT)).skill_file)("review"), None, "the old host's paths never resolve on the new host");
    rt.state.chat_changes_tick();
    assert!(loading(&rt), "the drawn chat reads the new host's index at once");
    rt.state.skill_index_read(ROOT.into(), Ok(json!([{ "name": "review", "path": "/new/review/SKILL.md" }])));
    assert_eq!((hooks(&rt.state, Some(CHAT)).skill_file)("review").as_deref(), Some("/new/review/SKILL.md"));
}

#[test]
fn a_read_out_is_never_repeated_until_a_new_host_drops_it() {
    let mut rt = claude_chat();
    rt.state.session.host = Some(crate::host::Host::quiet());
    let start = rt.state.now;
    rt.state.chat_changes_tick();
    assert!(loading(&rt));
    rt.state.now += INDEX_TTL_SECS + 1.0;
    show_chat_of_the_project(&mut rt, "chat-2");
    rt.state.chat_changes_tick();
    assert_eq!(fetched_at(&rt), start, "a slow read on the live host is not sent twice");
    rt.state.skill_index_host_replaced();
    rt.state.chat_changes_tick();
    assert_eq!(fetched_at(&rt), rt.state.now, "the new host reads it again for the drawn chat");
    assert!(loading(&rt));
}
