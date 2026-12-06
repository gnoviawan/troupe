use super::*;

#[test]
fn only_the_path_names_the_chat() {
    assert_eq!(session_of("#/c/abc"), Some("abc"));
    assert_eq!(session_of("#/c/abc?x=1"), Some("abc"));
    assert_eq!(session_of("#/c/abc#frag"), Some("abc"));
    assert_eq!(session_of("/c/abc"), Some("abc"));
    assert_eq!(session_of("#/c/"), None);
    assert_eq!(session_of("#/"), None);
    assert_eq!(session_of(""), None);
    assert_eq!(session_of("#/snapshots"), None);
    assert_eq!(hash_path("#/snapshots?x"), "/snapshots");
}

#[test]
fn a_chat_coming_on_screen_pushes_its_route_once() {
    assert_eq!(step("#/", None, Some("a")), Nav::Push("#/c/a".into()));
    assert_eq!(step("#/c/a", Some("b"), Some("a")), Nav::Stay, "the URL already names it");
    assert_eq!(step("#/c/a", Some("a"), Some("b")), Nav::Push("#/c/b".into()));
    assert_eq!(step("#/c/b", Some("b"), Some("b")), Nav::Stay, "nothing changed");
}

#[test]
fn a_tab_that_is_not_a_chat_keeps_the_route() {
    assert_eq!(step("#/c/a", Some("a"), None), Nav::Stay);
}

#[test]
fn leaving_a_project_clears_only_a_chat_route() {
    assert_eq!(project_left("#/c/a"), Nav::Root);
    assert_eq!(project_left("#/"), Nav::Stay);
    assert_eq!(project_left("#/snapshots"), Nav::Stay);
}
