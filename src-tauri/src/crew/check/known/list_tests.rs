#![allow(clippy::unwrap_used)]
//! The list in the settings, and what a person takes out of it. All addresses
//! are made up.

use std::path::Path;

use super::*;
use crate::crew::check::test_crew::{app_gives, crew, mail, open, site};
use crate::crew::check::{Address, Heard};
use crate::crew::model::CrewState;

const MIA: &str = "mia";
const RAKA: &str = "raka";
const SARI: &str = "sari@tokosari.example";
const SITE: &str = "tokosari.example";
const PHONE: &str = "+62 878 5555 1212";

fn two_chats() -> CrewState {
    crew(&[(MIA, None), (RAKA, None)], &[])
}

/// `mia` works in the group `board`, which keeps to itself, `raka` outside.
fn with_board() -> CrewState {
    crew(&[(MIA, Some("board")), (RAKA, None)], &[("board", true)])
}

/// Another start of the host.
fn again(known: &Known, dir: &Path, crew: &CrewState) -> Known {
    known.save();
    open(dir, crew)
}

fn addresses(page: &Value) -> Vec<&str> {
    let rows = page["addresses"].as_array().unwrap().iter();
    rows.map(|row| row["address"].as_str().unwrap()).collect()
}

fn phone() -> Address {
    crate::crew::check::test_crew::address(AddressKind::Phone, PHONE)
}

#[test]
fn the_list_says_how_and_when_and_of_which_group_an_address_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &with_board());
    let now = now_ms();
    known.wrote_before(None, SARI, now - 3_000);
    known.wrote_before(None, "https://tokosari.example/new", now - 2_000);
    known.wrote_before(Some("board"), "hendra@cafesenja.example", now - 1_000);
    known.went(RAKA, &[phone()], &[]);
    let went_at = known.held.lock().known.get(&Keys::of(&phone())).unwrap().at;

    let known = again(&known, dir.path(), &with_board());
    assert_eq!(
        known.page("", None),
        json!({
            "addresses": [
                { "address": PHONE, "how": "went", "lastAt": went_at },
                { "address": "hendra@cafesenja.example", "how": "wrote",
                  "lastAt": now - 1_000, "onlyIn": ["board"] },
                { "address": SITE, "how": "wrote", "lastAt": now - 2_000, "stays": true },
                { "address": SARI, "how": "wrote", "lastAt": now - 3_000 },
            ],
            "total": 4,
        })
    );
    assert!(known.forget(SARI));
    let page = known.page(SITE, None);
    assert_eq!(page["addresses"][0].get("stays"), None);
}

#[test]
fn a_typed_number_and_what_may_be_a_secret_are_not_in_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.wrote(
        None,
        "Pay 8877001223, the code is 482133, call 0812 1111 2222",
        "",
    );
    app_gives(&known, MIA, "list_customers", &json!([{ "email": SARI }]));
    let page = known.page("", None);
    assert_eq!(page, json!({ "addresses": [], "total": 0 }));
}

#[test]
fn a_page_has_a_hundred_and_the_next_goes_on_after_one_was_removed() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let now = now_ms();
    let name = |at: u64| format!("a{at}@shop.example");
    for at in 0..250 {
        known.wrote_before(None, &name(at), now - at);
    }
    let first = known.page("", None);
    let named: Vec<String> = (0..100).map(name).collect();
    assert_eq!(addresses(&first), named);
    assert_eq!(first["total"], 250);

    assert!(known.forget(&name(99)) && known.forget(&name(100)));
    let place = |page: &Value| read_place(page["next"].as_str().unwrap());
    let second = known.page("", place(&first));
    let named: Vec<String> = (101..201).map(name).collect();
    assert_eq!(addresses(&second), named);
    let last = known.page("", place(&second));
    assert_eq!(addresses(&last).len(), 49);
    assert_eq!(last.get("next"), None);
    assert_eq!(last["total"], 248);
}

#[test]
fn a_search_finds_a_part_of_an_address_and_a_number_however_it_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.wrote(None, &format!("{SARI} orders@roaster.example"), "");
    known.went(MIA, &[phone()], &[]);
    for (query, found) in [
        (" TokoSari ", &[SARI][..]),
        ("orders@", &["orders@roaster.example"]),
        ("0878-5555", &[PHONE]),
        ("87855551212", &[PHONE]),
        ("+62 878", &[PHONE]),
        ("nobody", &[]),
    ] {
        let page = known.page(query, None);
        assert_eq!(addresses(&page), found, "{query}");
        assert_eq!(page["total"], 3, "all that is known");
    }
}

#[test]
fn what_was_removed_goes_back_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &with_board());
    let before = now_ms() - 5_000;
    known.wrote_before(Some("board"), SARI, before);
    app_gives(&known, RAKA, "list_customers", &json!([{ "email": SARI }]));
    let listed = known.page("", None);

    assert!(known.forget(SARI));
    assert_eq!(known.page("", None)["total"], 0);
    let heard = known.heard(RAKA, &mail(SARI));
    assert!(!matches!(heard, Heard::Known | Heard::Party), "{heard:?}");
    assert!(known.put_back(SARI));
    assert!(known.put_back(SARI), "a second time changes nothing");
    let known = again(&known, dir.path(), &with_board());
    assert_eq!(known.page("", None), listed);
    let held = known.held.lock();
    assert!(held.parties.get(&Keys::of(&mail(SARI))).is_some());
}

#[test]
fn what_was_used_again_meanwhile_stays_the_newer_one() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.wrote_before(None, SARI, now_ms() - 5_000);
    assert!(known.forget(SARI));
    known.went(MIA, &[mail(SARI)], &[]);
    let listed = known.page("", None);
    assert!(known.put_back(SARI));
    assert_eq!(known.page("", None), listed);
}

#[test]
fn nothing_goes_back_after_a_while_or_once_a_group_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &with_board());
    known.begins(MIA, false, Some(SARI));
    assert!(known.forget(SARI));
    known.drop_gone(now_ms() + BACK_FOR_MS + 1_000);
    assert!(!known.put_back(SARI));

    known.begins(MIA, false, Some(SARI));
    assert!(known.forget(SARI));
    let after = crew(&[(RAKA, None)], &[]);
    let mut groups = crate::crew::private::Groups::default();
    groups.follow(&after);
    known.follow(&after, groups, true);
    assert!(!known.put_back(SARI));
    assert_eq!(known.heard(RAKA, &mail(SARI)), Heard::CannotTell);
}

#[test]
fn a_removed_address_does_not_come_back_with_the_saved_talks() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let talk = format!("Write to {SARI} and budi@biji.example, call 0878 5555 1212");
    let read = |known: &Known| known.wrote_before(None, &talk, now_ms() - 9_000);
    read(&known);
    known.went(MIA, &[phone()], &[]);
    assert!(known.forget(SARI) && known.forget(PHONE));

    // A start that ends in between reads all of them again.
    let known = again(&known, dir.path(), &two_chats());
    read(&known);
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::CannotTell);
    assert_eq!(known.heard(MIA, &phone()), Heard::CannotTell);
    assert_eq!(addresses(&known.page("", None)), ["budi@biji.example"]);

    known.adds(MIA, SARI);
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::Known, "written anew");
    known.talks_are_read();
    let known = again(&known, dir.path(), &two_chats());
    let is_out = |address: &Address| known.held.lock().removed.get(&Keys::of(address)).is_some();
    assert!(is_out(&phone()) && !is_out(&mail(SARI)));
}

/// The mailbox belongs to somebody else now, and its mails are still there.
#[test]
fn no_mail_makes_a_removed_address_a_party_again() {
    let letter = json!({ "from": SARI, "cc": "partner@tokosari.example", "subject": "Beans",
        "body": "Write to office@tokosari.example or budi@biji.example" });
    let ends: [fn(&Known); 3] = [
        |known| known.adds(MIA, SARI),
        |known| known.went(RAKA, &[mail(SARI)], &[]),
        |known| assert!(known.put_back(SARI)),
    ];
    for end in ends {
        let dir = tempfile::tempdir().unwrap();
        let known = open(dir.path(), &two_chats());
        known.talks_are_read();
        known.wrote(None, SARI, "");
        app_gives(&known, MIA, "read_mail", &letter);
        assert_eq!(
            known.heard(RAKA, &mail("office@tokosari.example")),
            Heard::Party
        );
        assert!(known.forget(SARI));

        app_gives(&known, MIA, "read_mail", &letter);
        app_gives(&known, RAKA, "list_customers", &json!([{ "email": SARI }]));
        assert!(matches!(known.heard(MIA, &mail(SARI)), Heard::Stood { .. }));
        end(&known);
        let known = again(&known, dir.path(), &two_chats());
        app_gives(&known, MIA, "read_mail", &letter);
        assert!(matches!(known.heard(MIA, &mail(SARI)), Heard::Known));
        assert_eq!(known.held.lock().removed.len(), 0);
    }
}

#[test]
fn a_removed_address_stays_out_over_a_start_and_names_nobody() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.wrote(None, SARI, "");
    assert!(known.forget(SARI));
    let long_ago = |known: &Known, days: u64| {
        let mut held = known.held.lock();
        let value = super::super::day(now_ms()) - days;
        held.removed.put(Row {
            keys: Keys::of(&mail(SARI)),
            value,
        });
    };
    long_ago(&known, 364);
    let known = again(&known, dir.path(), &two_chats());
    let letter = json!({ "from": SARI, "cc": "partner@tokosari.example", "subject": "Beans",
        "body": "Write to office@tokosari.example" });
    // It is heard again, so its year begins anew.
    app_gives(&known, MIA, "read_mail", &letter);
    let known = again(&known, dir.path(), &two_chats());
    app_gives(&known, MIA, "read_mail", &letter);
    for address in [SARI, "partner@tokosari.example", "office@tokosari.example"] {
        let heard = known.heard(MIA, &mail(address));
        assert!(matches!(heard, Heard::Stood { .. }), "{heard:?}");
    }

    // Two yeses to what stood in its mails count no more.
    let Heard::Stood { source, .. } = known.heard(MIA, &mail(SARI)) else {
        panic!("it stood in its mail");
    };
    for _ in 0..2 {
        known.went(MIA, &[], &[source]);
    }
    let quiet = Heard::Stood {
        source,
        is_quiet: true,
    };
    assert_ne!(known.heard(MIA, &mail(SARI)), quiet);

    long_ago(&known, 366);
    let known = again(&known, dir.path(), &two_chats());
    app_gives(&known, MIA, "read_mail", &letter);
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::Party);
}

#[test]
fn a_removed_site_is_new_only_without_a_mail_address_there() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.wrote(None, &format!("{SARI} https://{SITE}"), "");
    let link = site("https://tokosari.example/pay");
    assert!(known.forget(SITE));
    assert_eq!(known.heard(MIA, &link), Heard::Known);
    assert!(known.forget(SARI));
    assert_eq!(known.heard(MIA, &link), Heard::CannotTell);
}
