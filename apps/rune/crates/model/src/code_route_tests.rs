use super::{CrewAt, step};
use crate::chat_route::Write;
use crate::crew_route::Place;
use crate::workspace::CrewTab;

#[test]
fn what_code_shows_of_crew_reads_back_from_its_address() {
    let group = |id: &str, about| CrewAt::Group { id: id.into(), about };
    let about = |id: &str| CrewAt::Page(CrewTab::About { member: id.into() });
    let pages = [CrewTab::Home, CrewTab::Activity, CrewTab::Hire].map(CrewAt::Page);
    let all = [group("shop-team", false), group("shop team/7?x", true), about("leo"), about("a/b c")].into_iter().chain(pages);
    for at in all {
        assert_eq!(CrewAt::of(&at.hash()), Some(at.clone()), "{}", at.hash());
        assert_eq!(Place::of(&at.hash()), None, "no page of the Crew workspace");
    }
    assert_eq!(group("shop", true).hash(), "#/g/shop/about");
    assert_eq!(about("leo").hash(), "#/t/m/leo");
}

#[test]
fn the_other_addresses_are_nothing_of_crew_in_code() {
    let others = ["", "#/", "#/g", "#/g/", "#/g/shop/files", "#/t/m", "#/t/m/", "#/t/files", "#/c/g", "#/crew/g/shop", "#/snapshots"];
    for hash in others {
        assert_eq!(CrewAt::of(hash), None, "{hash}");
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
