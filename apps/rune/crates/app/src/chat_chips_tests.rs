//! The bubble chips' skill index: read once per project root from `/skills-index`, keyed
//! case-insensitively with the first path winning, and the note colours by id.

use serde_json::json;

use super::{hooks, index_of};
use crate::composer_accounts_tests::{claude_chat, settle};

const CHAT: &str = "chat-1";
const ROOT: &str = "/w/alpha";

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
    rt.state.host = Some(crate::host::Host::quiet());
    rt.state.chat_changes_tick();
    assert!(rt.state.chat.skill_index.contains_key(ROOT), "the chat's project root is being indexed");
    assert_eq!(rt.state.skills_index_root(CHAT), ROOT);
    rt.state.skill_index_read(ROOT.into(), Ok(json!([{ "name": "review", "path": "/s/review/SKILL.md" }])));
    rt.state.chat_changes_tick();
    assert_eq!(rt.state.chat.skill_index.len(), 1, "a second tick reads nothing more");
    let chips = hooks(&rt.state, Some(CHAT));
    assert_eq!((chips.skill_file)("Review").as_deref(), Some("/s/review/SKILL.md"));
    assert_eq!((chips.skill_file)("missing"), None);
    settle(&mut rt);
}

#[test]
fn a_failed_read_leaves_every_chip_static() {
    let mut rt = claude_chat();
    rt.state.host = Some(crate::host::Host::quiet());
    rt.state.chat_changes_tick();
    rt.state.skill_index_read(ROOT.into(), Ok(json!({ "unexpected": true })));
    let chips = hooks(&rt.state, Some(CHAT));
    assert_eq!((chips.skill_file)("review"), None);
    assert!(rt.state.chat.skill_index.contains_key(ROOT), "and it is not retried every frame");
}

#[test]
fn a_note_chip_takes_its_notes_colour() {
    let mut rt = claude_chat();
    let note = model::notes::ThreadNote { id: "n-1".into(), chat_id: CHAT.into(), color: model::notes::NoteColor::Violet, ..Default::default() };
    rt.state.chat.notes.by_chat.insert(CHAT.into(), vec![note]);
    let chips = hooks(&rt.state, Some(CHAT));
    assert_eq!((chips.note_color)("n-1"), Some(model::notes::NoteColor::Violet));
    assert_eq!((chips.note_color)("n-2"), None);
}
