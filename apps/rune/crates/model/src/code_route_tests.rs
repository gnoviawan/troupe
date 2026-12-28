use super::{GroupAt, step};
use crate::chat_route::Write;
use crate::crew_route::Place;

#[test]
fn a_group_in_code_reads_back_from_its_address() {
    for (id, about) in [("shop-team", false), ("shop team/7?x", true)] {
        let at = GroupAt { id: id.into(), about };
        assert_eq!(GroupAt::of(&at.hash()), Some(at.clone()), "{}", at.hash());
        assert_eq!(Place::of(&at.hash()), None, "no page of the Crew workspace");
    }
    assert_eq!(GroupAt { id: "shop".into(), about: true }.hash(), "#/g/shop/about");
}

#[test]
fn the_other_addresses_are_no_group_in_code() {
    for hash in ["", "#/", "#/g", "#/g/", "#/g/shop/files", "#/c/g", "#/crew/g/shop", "#/snapshots"] {
        assert_eq!(GroupAt::of(hash), None, "{hash}");
    }
}

#[test]
fn what_the_user_opens_is_a_new_entry() {
    assert_eq!(step("#/c/a", "#/g/shop", Some("#/"), false), Write::Push("#/g/shop".into()));
    assert_eq!(step("#/g/shop", "#/g/shop/about", None, false), Write::Push("#/g/shop/about".into()));
    assert_eq!(step("#/g/shop", "#/g/month", Some("#/g/month"), false), Write::Push("#/g/month".into()));
}

#[test]
fn what_the_user_closes_leaves_no_entry_to_go_back_to() {
    assert_eq!(step("#/g/shop/about", "#/g/shop", Some("#/g/shop"), false), Write::Back("#/g/shop".into()));
    // Opened from a link to the settings.
    assert_eq!(step("#/g/shop/about", "#/g/shop", None, false), Write::Replace("#/g/shop".into()));
    assert_eq!(step("#/g/shop", "#/c/a", Some("#/c/a"), true), Write::Back("#/c/a".into()));
    assert_eq!(step("#/g/shop", "#/c/a", Some("#/c/b"), true), Write::Replace("#/c/a".into()));
    assert_eq!(step("#/g/shop", "#/", Some(""), true), Write::Back("#/".into()), "the root can have no hash");
}
