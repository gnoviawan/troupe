//! Path-traversal guards for the native per-host chat cache. Host and chat ids
//! come from the remote host's reported `AuthHost.id`, which nothing validates,
//! so `.`/`..`/empty components must never reach a join or `remove_dir_all`.

use crate::offline_chat_cache::{ChatCacheStore, NativeChatCacheStore};

#[test]
fn delete_host_refuses_dotdot_and_dot_and_leaves_siblings_untouched() {
    let root = std::env::temp_dir().join(format!("troupe-cache-guard-{}", std::process::id()));
    let base = root.join("chat-cache");
    let cache = NativeChatCacheStore::for_dir(base.clone());
    cache.put_json("host-a", "chat-1", "{}").unwrap();
    let sibling = root.join("client.json");
    std::fs::write(&sibling, b"{}").unwrap();

    for hostile in ["..", ".", ""] {
        let err = cache
            .delete_host(hostile)
            .expect_err("hostile host id must be refused");
        assert!(err.contains("refus"), "unexpected error: {err}");
        assert!(
            base.join("host-a").join("chat-1.json").is_file(),
            "cached chat payload untouched for {hostile:?}"
        );
        assert!(base.is_dir(), "cache base dir untouched for {hostile:?}");
        assert_eq!(
            std::fs::read_to_string(&sibling).as_deref().ok(),
            Some("{}"),
            "sibling client.json untouched for {hostile:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn put_and_entry_path_refuse_a_dotdot_host_or_chat() {
    let root = std::env::temp_dir().join(format!("troupe-cache-guard-put-{}", std::process::id()));
    let base = root.join("chat-cache");
    let cache = NativeChatCacheStore::for_dir(base.clone());
    let sibling = root.join("client.json");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(&sibling, b"{}").unwrap();

    assert!(cache.put_json("..", "client", "evil").is_err());
    assert!(cache.put_json("host-a", "..", "evil").is_err());
    assert!(cache.put_json("host-a", ".", "evil").is_err());
    assert!(cache.remove("..", "client").is_err());
    assert!(cache.get_json("..", "client").is_none());

    // Nothing was written through the traversal: the sibling at remote/
    // survives and no cache dir or entry landed under the base either.
    assert_eq!(std::fs::read_to_string(&sibling).as_deref().ok(), Some("{}"));
    assert!(!base.exists(), "no cache dir created through the traversal");
    let _ = std::fs::remove_dir_all(&root);
}
