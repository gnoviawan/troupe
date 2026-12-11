use super::{forget_waiter, needs_waiter};

#[test]
fn a_replaced_notice_keeps_its_waiter() {
    assert!(needs_waiter(None, 7), "the first notice of a target gets a waiter");
    assert!(!needs_waiter(Some(7), 7), "a notice replaced in place keeps the waiting thread");
    assert!(needs_waiter(Some(7), 9), "a dismissed notice's replacement is new and needs one");
}

#[test]
fn an_ended_waiter_forgets_only_its_own_notice() {
    let mut shown = std::collections::BTreeMap::from([("chat:a".to_owned(), 9_u32)]);
    forget_waiter(&mut shown, "chat:a", 7);
    assert_eq!(shown.get("chat:a"), Some(&9), "a newer notice of the target stays");
    forget_waiter(&mut shown, "chat:a", 9);
    assert!(shown.is_empty());
}
