use super::*;

#[test]
fn every_page_reads_back_from_its_address() {
    let places = [
        Place::Today,
        Place::People,
        Place::Schedule,
        Place::Activity,
        Place::Done,
        Place::Hire,
        Place::Chat("run/7?x#y".into()),
        Place::Member { id: "leo".into(), about: false },
        Place::Member { id: "leo".into(), about: true },
        Place::Group { id: "shop team".into(), about: false },
        Place::Group { id: "shop team".into(), about: true },
        Place::Settings,
        Place::Approvals,
        Place::Apps,
        Place::Initiative,
        Place::Projects,
        Place::YourPhone,
    ];
    for place in places {
        assert_eq!(Place::of(&place.hash()), Some(place.clone()), "{}", place.hash());
    }
    assert_eq!(Place::Today.hash(), "#/crew");
    assert_eq!(Place::Schedule.hash(), "#/crew/schedule");
    assert_eq!(Place::Member { id: "leo".into(), about: false }.hash(), "#/crew/m/leo");
    assert_eq!(Place::Group { id: "shop".into(), about: false }.hash(), "#/crew/g/shop");
    assert_eq!(Place::Apps.hash(), "#/crew/settings/apps");
}

#[test]
fn an_address_typed_by_hand_or_from_a_newer_app_still_opens_crew() {
    assert_eq!(Place::of("#/crew/"), Some(Place::Today));
    assert_eq!(Place::of("#/crew/schedule/?from=mail"), Some(Place::Schedule));
    assert_eq!(Place::of("#/crew/reports/2030"), Some(Place::Today));
    assert_eq!(Place::of("#/crew/m/"), Some(Place::Today));
}

#[test]
fn the_other_routes_are_no_crew_page() {
    for hash in ["", "#/", "#/c/leo", "#/crewmates", "#/snapshots", "#token=crew"] {
        assert_eq!(Place::of(hash), None, "{hash}");
    }
}

#[test]
fn back_never_leads_down_again() {
    // A page opened from Today, and its arrow back.
    assert_eq!(step("#/crew/activity", "#/crew", &["#/crew".into()], true), Write::Back("#/crew".into()));
    // A member's settings close with a button of their own.
    assert_eq!(step("#/crew/m/leo/about", "#/crew/m/leo", &["#/crew/m/leo".into()], false), Write::Back("#/crew/m/leo".into()));
    // Opened from a link: there is nothing behind, and the link's page is not left there.
    assert_eq!(step("#/crew/m/leo", "#/crew/people", &[], true), Write::Replace("#/crew/people".into()));
    // To Code, whose root can have no hash.
    assert_eq!(step("#/crew/m/leo", "#/", &["".into()], true), Write::Back("#/".into()));
    assert_eq!(step("#/crew/m/leo", "#/", &[], true), Write::Push("#/".into()));
    // Settings close over the pages of them the user looked at.
    let settings = ["#/crew/m/leo".to_owned(), "#/crew/settings/approvals".to_owned()];
    assert_eq!(step("#/crew/settings/apps", "#/crew/m/leo", &settings, true), Write::Back("#/crew/m/leo".into()));
}

#[test]
fn a_page_the_user_opens_is_a_new_entry() {
    assert_eq!(step("#/crew", "#/crew/m/leo", &[], false), Write::Push("#/crew/m/leo".into()));
    assert_eq!(step("#/crew/schedule", "#/crew", &["#/crew".into()], false), Write::Push("#/crew".into()), "a tab");
    assert_eq!(step("#/c/a", "#/crew", &["#/".into()], false), Write::Push("#/crew".into()));
}

#[test]
fn the_hire_form_leaves_no_entry() {
    assert_eq!(step("#/crew/hire", "#/crew/m/ana", &["#/crew".into()], false), Write::Replace("#/crew/m/ana".into()));
    assert_eq!(step("#/crew/hire", "#/crew", &["#/crew".into()], true), Write::Back("#/crew".into()));
}
