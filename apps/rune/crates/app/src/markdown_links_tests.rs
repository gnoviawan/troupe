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
