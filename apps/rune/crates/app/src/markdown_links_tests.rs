//! A press on a link in the document view or a note asks before it opens, as React's
//! `requestExternalLinkOpen` does; a fragment asks nothing.

use rune::Tx;
use ui::markdown::{Hooks, LinkTarget, classify};

use crate::State;
use crate::markdown_links::{bind_note_links, editor_on_link};
use crate::tests::loaded;

#[test]
fn a_link_in_the_document_view_asks_before_it_opens() {
    let mut s = loaded();
    let on_link = editor_on_link();
    on_link(&mut s, classify("https://example.com/docs"), &mut Tx::default());
    assert_eq!(s.session.chat.link_confirm.as_deref(), Some("https://example.com/docs"));
}

#[test]
fn a_relative_link_in_the_document_view_goes_to_the_confirm_too() {
    let mut s = loaded();
    editor_on_link()(&mut s, classify("./notes/todo.md"), &mut Tx::default());
    assert_eq!(s.session.chat.link_confirm.as_deref(), Some("./notes/todo.md"), "React confirms every href but a fragment");
}

#[test]
fn a_fragment_link_in_the_document_view_asks_nothing() {
    let mut s = loaded();
    editor_on_link()(&mut s, LinkTarget::Fragment("intro".into()), &mut Tx::default());
    assert!(s.session.chat.link_confirm.is_none());
}

#[test]
fn a_url_in_a_note_asks_before_it_opens_and_a_file_path_does_not() {
    let mut hooks = Hooks::<State>::default();
    bind_note_links(&mut hooks);
    let mut s = loaded();
    (hooks.on_link)(&mut s, LinkTarget::File("src/main.rs".into()), &mut Tx::default());
    assert!(s.session.chat.link_confirm.is_none(), "a path is not a written link");
    (hooks.on_link)(&mut s, classify("https://example.com"), &mut Tx::default());
    assert_eq!(s.session.chat.link_confirm.as_deref(), Some("https://example.com"));
}

#[test]
fn a_second_press_while_one_waits_asks_nothing_more() {
    let mut s = loaded();
    let on_link = editor_on_link();
    on_link(&mut s, classify("https://a.example"), &mut Tx::default());
    on_link(&mut s, classify("https://b.example"), &mut Tx::default());
    assert_eq!(s.session.chat.link_confirm.as_deref(), Some("https://a.example"));
}

#[test]
fn a_note_asks_only_for_the_links_notecard_renders() {
    let mut hooks = Hooks::<State>::default();
    bind_note_links(&mut hooks);
    let mut s = loaded();
    (hooks.on_link)(&mut s, classify("ssh://example.com"), &mut Tx::default());
    assert!(s.session.chat.link_confirm.is_none(), "NoteCard shows an ssh: target as plain text");
    (hooks.on_link)(&mut s, LinkTarget::Url("https:example.com".into()), &mut Tx::default());
    assert!(s.session.chat.link_confirm.is_none(), "NoteCard needs https:// with its slashes");
    (hooks.on_link)(&mut s, LinkTarget::Url("MAILTO:123@example.com".into()), &mut Tx::default());
    assert_eq!(s.session.chat.link_confirm.as_deref(), Some("MAILTO:123@example.com"));
}

#[test]
fn a_note_reads_its_links_as_written() {
    let mut hooks = Hooks::<State>::default();
    bind_note_links(&mut hooks);
    assert!(hooks.href_as_written, "a digit-led mailto: would otherwise classify as a file");
}

/// The app with `text` open in a Markdown tab, as a document.
fn document(text: &str) -> rune::Runtime<State> {
    const FILE: &str = "/w/alpha/page.md";
    let mut s = crate::tests::showing_alpha();
    for call in [8, 9] {
        s.apply(client::ws::Output::Reply { call, result: Ok(None) });
    }
    s.session.workspace.step(model::workspace::Event::AddEditorTab(FILE.into(), None));
    s.sync_editors();
    s.editor_fetched(crate::host::Fetch::FileRead(FILE.into()), Ok(serde_json::json!({ "content": text, "modifiedAt": 1.0 })));
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    rt.frame(0.1);
    rt.frame(0.2);
    rt
}

#[test]
fn a_press_on_a_link_of_a_document_on_screen_asks_first() {
    let mut rt = document("[Docs](https://example.com/docs)\n");
    crate::tests::tap(&mut rt, "https://example.com/docs");
    assert_eq!(rt.state.session.chat.link_confirm.as_deref(), Some("https://example.com/docs"));
}

#[test]
fn a_diagram_of_a_document_on_screen_zooms() {
    let mut rt = document("```mermaid\nflowchart LR\n  A --> B\n```\n");
    crate::tests::tap(&mut rt, "diagram-zoom-in-editor-diagram-/w/alpha/page.md-0-0");
    let views: Vec<f32> = rt.state.session.editors.diagram_views.values().map(|view| view.zoom).collect();
    assert_eq!(views, [1.1]);
}
