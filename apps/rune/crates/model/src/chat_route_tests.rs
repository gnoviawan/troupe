use super::*;

#[test]
fn only_the_path_names_the_chat() {
    assert_eq!(session_of("#/c/abc").as_deref(), Some("abc"));
    assert_eq!(session_of("#/c/abc?x=1").as_deref(), Some("abc"));
    assert_eq!(session_of("#/c/abc#frag").as_deref(), Some("abc"));
    assert_eq!(session_of("/c/abc").as_deref(), Some("abc"));
    assert_eq!(session_of("#/c/"), None);
    assert_eq!(session_of("#/"), None);
    assert_eq!(session_of(""), None);
    assert_eq!(session_of("#/snapshots"), None);
    assert_eq!(hash_path("#/snapshots?x"), "/snapshots");
}

#[test]
fn an_id_with_reserved_characters_reads_back_whole() {
    for id in ["run?42", "a#b", "x/y", "50%", "uuid-1234_abc"] {
        assert_eq!(session_of(&chat_hash(id)).as_deref(), Some(id), "{id}");
    }
    assert_eq!(chat_hash("uuid-1234"), "#/c/uuid-1234", "a plain id stays as React writes it");
    assert_eq!(chat_hash("run?42"), "#/c/run%3F42");
}

#[test]
fn navigate_pushes_once_and_replaces_a_switched_chat() {
    assert_eq!(navigate("#/", "a", None), Some(Write::Push("#/c/a".into())));
    assert_eq!(navigate("#/c/a", "a", None), None, "the URL already names it");
    assert_eq!(navigate("#/c/a", "b", Some("a")), Some(Write::Replace("#/c/b".into())));
    assert_eq!(navigate("#/c/x", "b", Some("a")), Some(Write::Push("#/c/b".into())), "replace only on that chat's route");
}

#[test]
fn clear_leaves_only_a_chat_route() {
    assert_eq!(clear("#/c/a", None), Some(Write::Push("#/".into())));
    assert_eq!(clear("#/c/a", Some("b")), None, "a stale caller keeps a newer route");
    assert_eq!(clear("#/c/a", Some("a")), Some(Write::Push("#/".into())));
    assert_eq!(clear("#/", None), None);
    assert_eq!(clear("#/snapshots", None), None);
}
