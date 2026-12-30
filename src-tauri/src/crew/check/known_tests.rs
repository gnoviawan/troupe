#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What counts as known, for whom, and what the file says of it. All addresses
//! are made up.

use serde_json::json;

use super::*;
use crate::crew::check::test_crew::{
    address, app_gives, crew, mail, open, site, tool_ends, tool_gives,
};
use crate::crew::check::SourcePlace;

const MIA: &str = "mia";
const RAKA: &str = "raka";
const SARI: &str = "sari@tokosari.example";
const PHONE: &str = "0878 5555 1212";
const ACCOUNT: &str = "8877001223";

fn two_chats() -> CrewState {
    crew(&[(MIA, None), (RAKA, None)], &[])
}

fn file(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(record::FILE_NAME)).unwrap()
}

fn phone(text: &str) -> Address {
    address(AddressKind::Phone, text)
}

fn account(text: &str) -> Address {
    address(AddressKind::Account, text)
}

/// Another start of the host.
fn again(known: &Known, dir: &Path, crew: &CrewState) -> Known {
    known.save();
    open(dir, crew)
}

#[test]
fn what_the_user_wrote_is_known_in_every_chat_and_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    assert_eq!(known.heard(RAKA, &mail(SARI)), Heard::CannotTell);

    known.begins(MIA, false, Some(&format!("Write to {SARI}, please")));
    for known in [&known, &again(&known, dir.path(), &two_chats())] {
        assert_eq!(known.heard(RAKA, &mail(SARI)), Heard::Known);
        let shop = site("https://shop.tokosari.example/new");
        assert_eq!(known.heard(RAKA, &shop), Heard::Known, "by its site");
        let other = mail("office@tokosari.example");
        assert_eq!(known.heard(RAKA, &other), Heard::CannotTell);
    }
}

#[test]
fn what_was_typed_on_the_phone_is_known_nowhere_and_gone_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.adds_from_phone(MIA, &format!("Write to {SARI} or call {PHONE}"));
    for typed in [mail(SARI), phone(PHONE)] {
        assert_eq!(known.heard(MIA, &typed), Heard::OnPhone);
        assert_eq!(known.heard(RAKA, &typed), Heard::CannotTell);
    }
    let known = again(&known, dir.path(), &two_chats());
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::CannotTell);

    // What was known before stays so.
    known.begins(MIA, false, Some(SARI));
    known.adds_from_phone(MIA, SARI);
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::Known);
    known.adds_from_phone(MIA, PHONE);
    known.went(MIA, &[phone(PHONE)], &[]);
    assert_eq!(known.heard(RAKA, &phone(PHONE)), Heard::Known);
}

#[test]
fn a_typed_number_is_in_the_file_as_a_hash_until_something_went_there() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.begins(MIA, false, Some(&format!("Pay {ACCOUNT}, call {PHONE}")));

    let known = again(&known, dir.path(), &two_chats());
    let saved = file(dir.path());
    for digits in [ACCOUNT, "87855551212"] {
        assert!(!saved.contains(digits));
    }
    assert_eq!(known.heard(RAKA, &account(ACCOUNT)), Heard::Known);
    for same in [PHONE, "+62 878 5555 1212"] {
        assert_eq!(known.heard(RAKA, &phone(same)), Heard::Known, "{same}");
    }

    known.went(MIA, &[phone("+62 878 5555 1212"), account(ACCOUNT)], &[]);
    let known = again(&known, dir.path(), &two_chats());
    let saved = file(dir.path());
    assert!(saved.contains("6287855551212") && saved.contains(ACCOUNT));
    assert_eq!(known.heard(RAKA, &phone(PHONE)), Heard::Known);
}

#[test]
fn a_code_and_what_stands_beside_a_secret_never_get_into_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let words = format!("Take 482133 for it\nPassword: kopi-pagi {ACCOUNT}\nAsk {SARI}");
    known.begins(MIA, false, Some(&words));
    // It may be the account to pay to, so it counts for as long as this start.
    assert_eq!(known.heard(MIA, &account("482133")), Heard::Known);
    assert_eq!(known.heard(MIA, &account(ACCOUNT)), Heard::CannotTell);

    let known = again(&known, dir.path(), &two_chats());
    assert_eq!(known.heard(MIA, &account("482133")), Heard::CannotTell);
    let saved: serde_json::Value = serde_json::from_str(&file(dir.path())).unwrap();
    let rows = saved["known"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "the mail address alone");
    assert_eq!(rows[0]["value"]["text"]["key"], SARI);
}

/// "Sandi" is a password in Indonesian, and the name of many customers.
#[test]
fn the_number_of_a_customer_called_sandi_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.begins(MIA, false, Some("Bu Sandi: 0878-5555-1212"));
    assert_eq!(known.heard(MIA, &phone(PHONE)), Heard::Known);
    known.begins(RAKA, false, Some(&format!("Kata sandi: {ACCOUNT}")));
    assert_eq!(known.heard(RAKA, &account(ACCOUNT)), Heard::CannotTell);
}

#[cfg(unix)]
#[test]
fn only_its_owner_may_read_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.begins(MIA, false, Some(SARI));
    known.save();
    let file = std::fs::metadata(dir.path().join(record::FILE_NAME)).unwrap();
    assert_eq!(file.permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_party_is_one_in_every_chat_but_never_as_an_account() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let answer = json!([{ "email": SARI, "phone": PHONE, "customer": ACCOUNT }]);
    app_gives(&known, MIA, "list_customers", &answer);

    let known = again(&known, dir.path(), &two_chats());
    assert_eq!(known.heard(RAKA, &mail(SARI)), Heard::Party);
    assert_eq!(known.heard(RAKA, &phone(PHONE)), Heard::Party);
    assert_eq!(known.heard(RAKA, &account(ACCOUNT)), Heard::CannotTell);
    let saved = file(dir.path());
    assert!(!saved.contains("sari") && !saved.contains("87855551212"));
}

#[test]
fn what_the_member_put_into_a_call_is_no_party_because_it_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let call = json!({
        "toolCallId": "t1",
        "kind": "other",
        "title": "create_contact",
        "status": "completed",
        "rawInput": { "email": SARI },
        "rawOutput": { "id": 7, "email": SARI },
    });
    tool_gives(&known, MIA, call);
    let is_party = |known: &Known| known.heard(MIA, &mail(SARI)) == Heard::Party;
    let list = json!([{ "email": SARI }]);
    app_gives(&known, MIA, "list_contacts", &list);
    assert!(!is_party(&known));
    // Another chat, and another start.
    app_gives(&known, RAKA, "list_contacts", &list);
    assert!(!is_party(&known));
    let known = again(&known, dir.path(), &two_chats());
    app_gives(&known, RAKA, "list_contacts", &list);
    assert!(!is_party(&known));
    let heard = known.heard(RAKA, &mail(SARI));
    assert!(matches!(heard, Heard::Stood { .. }), "{heard:?}");
    assert!(!file(dir.path()).contains("sari"));

    // Now it comes from outside.
    let letter = json!({ "from": SARI, "subject": "Beans", "body": "Hello" });
    app_gives(&known, MIA, "read_mail", &letter);
    assert!(is_party(&known));
}

#[test]
fn what_a_member_only_looked_for_is_a_party_when_an_app_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let call = json!({
        "toolCallId": "look",
        "kind": "other",
        "title": "search_contacts",
        "status": "completed",
        "rawInput": { "query": SARI },
        "rawOutput": { "query": SARI, "email": SARI },
    });
    tool_gives(&known, MIA, call);
    assert_ne!(known.heard(MIA, &mail(SARI)), Heard::Party, "an echo");
    app_gives(&known, MIA, "list_contacts", &json!([{ "email": SARI }]));
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::Party);
}

#[test]
fn when_not_all_that_members_wrote_down_is_noted_nobody_new_is_a_party() {
    let key = |at: usize| Address {
        kind: AddressKind::Mail,
        key: format!("a{at}@shop.example"),
        shown: String::new(),
    };
    let full = Gave {
        asked: (0..=MAX_OWN).map(|at| Keys::of(&key(at))).collect(),
        ..Gave::default()
    };
    let too_long = Gave {
        is_asked_cut: true,
        ..Gave::default()
    };
    for missed in [full, too_long] {
        let dir = tempfile::tempdir().unwrap();
        let known = open(dir.path(), &two_chats());
        let list = |known: &Known, who: &str| {
            app_gives(known, MIA, "list_customers", &json!([{ "email": who }]));
        };
        list(&known, "old@biji.example");
        known.gets(MIA, missed, now_ms());
        let known = again(&known, dir.path(), &two_chats());
        list(&known, "old@biji.example");
        list(&known, SARI);
        assert_eq!(known.heard(MIA, &mail("old@biji.example")), Heard::Party);
        let heard = known.heard(MIA, &mail(SARI));
        assert!(matches!(heard, Heard::Stood { .. }), "{heard:?}");

        known.held.lock().own_missed = Some(day(now_ms()) - OWN_DAYS - 1);
        list(&known, SARI);
        assert_eq!(known.heard(MIA, &mail(SARI)), Heard::Party);
    }
}

#[test]
fn what_tools_gave_is_heard_in_its_order_whoever_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let made = json!({
        "toolCallId": "t1",
        "kind": "other",
        "title": "create_contact",
        "status": "completed",
        "rawInput": { "email": SARI, "note": "beans ".repeat(20_000) },
    });
    let listed = json!({
        "toolCallId": "t2",
        "kind": "other",
        "title": "list_contacts",
        "status": "completed",
        "rawOutput": [{ "email": SARI }, { "email": "budi@biji.example" }],
    });
    tool_ends(&known, MIA, made);
    tool_ends(&known, RAKA, listed);
    assert_eq!(known.heard(RAKA, &mail(SARI)), Heard::CannotTell);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                known.catch_up();
                // Each waits also for what another one reads.
                let budi = known.heard(RAKA, &mail("budi@biji.example"));
                assert_eq!(budi, Heard::Party);
                assert_ne!(known.heard(RAKA, &mail(SARI)), Heard::Party);
            });
        }
    });
}

#[test]
fn a_number_belongs_to_the_answer_in_which_a_tool_gave_it() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.begins(MIA, false, None);
    let call = json!({
        "toolCallId": "t1",
        "kind": "other",
        "title": "get_order",
        "status": "completed",
        "rawOutput": { "total": 612_500 },
    });
    tool_ends(&known, MIA, call);
    known.begins(MIA, false, None);
    let figures = known.talk(MIA).figures;
    assert!(figures.read.is_empty());
    assert_eq!(shown(&figures.before), ["612500"]);
}

#[test]
fn a_file_of_a_newer_troupe_is_left_alone_and_the_host_cannot_tell() {
    let dir = tempfile::tempdir().unwrap();
    let newer = r#"{"version":2,"known":{"all":"new"}}"#;
    std::fs::write(dir.path().join(record::FILE_NAME), newer).unwrap();
    let known = open(dir.path(), &crew(&[(MIA, None)], &[]));
    known.follow(&two_chats(), Groups::default(), true);
    known.talks_are_read();
    known.begins(RAKA, false, Some(SARI));
    assert_eq!(known.heard(RAKA, &mail(SARI)), Heard::Known);
    let other = mail("budi@biji.example");
    assert_eq!(known.heard(RAKA, &other), Heard::CannotTell);
    assert!(!known.talk(RAKA).figures.heard_all);
    known.save();
    assert_eq!(file(dir.path()), newer);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn a_source_is_quiet_after_two_yeses_and_only_that_one() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let source = |place, id| Source { place, id };
    let form = source(SourcePlace::Mail, 7);
    let other = source(SourcePlace::Other, 0);
    known.went(MIA, &[mail("one@x.example")], &[form, form, other]);
    assert!(!known.held.lock().is_quiet(form), "one yes");
    known.went(RAKA, &[mail("two@y.example")], &[form, other]);

    let known = again(&known, dir.path(), &two_chats());
    let held = known.held.lock();
    assert!(held.is_quiet(form));
    for loud in [
        source(SourcePlace::Mail, 8),
        source(SourcePlace::Page, 7),
        other,
    ] {
        assert!(!held.is_quiet(loud), "{loud:?}");
    }
}

/// `mia` works in the group `board`, `raka` outside of it.
fn with_board(keeps_to_itself: bool) -> CrewState {
    crew(
        &[(MIA, Some("board")), (RAKA, None)],
        &[("board", keeps_to_itself)],
    )
}

fn may_name(known: &Known, chat: &str) -> bool {
    let almost = known.almost(chat, &mail("orders@tokosari-pay.example"));
    almost.expect("it looks like a known one").may_name
}

#[test]
fn an_address_of_a_group_that_keeps_to_itself_is_named_there_alone() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &with_board(true));
    known.begins(MIA, false, Some(SARI));
    let known = again(&known, dir.path(), &with_board(true));
    assert_eq!(known.heard(RAKA, &mail(SARI)), Heard::Known);
    assert!(may_name(&known, MIA));
    assert!(!may_name(&known, RAKA));

    let open_now = with_board(false);
    let mut groups = Groups::default();
    groups.follow(&open_now);
    known.follow(&open_now, groups, true);
    assert!(may_name(&known, RAKA), "the group is open now");

    let known = open(dir.path(), &with_board(true));
    known.begins(RAKA, false, Some(SARI));
    assert!(may_name(&known, RAKA), "the user wrote it there too");
}

#[test]
fn the_addresses_of_a_deleted_group_go_when_it_kept_to_itself() {
    for (keeps_to_itself, heard) in [(true, Heard::CannotTell), (false, Heard::Known)] {
        let dir = tempfile::tempdir().unwrap();
        let before = with_board(keeps_to_itself);
        let known = open(dir.path(), &before);
        known.begins(MIA, false, Some(SARI));

        let after = crew(&[(RAKA, None)], &[]);
        let mut groups = Groups::default();
        groups.follow(&before);
        groups.follow(&after);
        known.follow(&after, groups, true);
        assert_eq!(known.heard(RAKA, &mail(SARI)), heard);
        known.save();
        assert_eq!(file(dir.path()).contains(SARI), heard == Heard::Known);
    }
}

#[test]
fn a_lost_record_takes_nothing_along_and_a_new_group_gets_nothing_of_an_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &with_board(true));
    known.begins(MIA, false, Some(SARI));
    known.save();

    let lost = crew(&[(RAKA, None)], &[]);
    let known = Known::open(dir.path(), &lost, &Groups::default(), false, false);
    assert_eq!(known.heard(RAKA, &mail(SARI)), Heard::Known);

    let new = with_board(true);
    let mut groups = Groups::default();
    groups.follow(&new);
    known.follow(&new, groups, false);
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::CannotTell);
}

#[test]
fn a_broken_file_is_set_aside_and_the_talks_are_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.begins(MIA, false, Some(SARI));
    known.talks_are_read();
    known.save();
    assert!(open(dir.path(), &two_chats()).are_talks_read());
    std::fs::write(dir.path().join(record::FILE_NAME), "{\"version\":1,").unwrap();

    let known = open(dir.path(), &two_chats());
    assert!(!known.are_talks_read());
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::CannotTell);
    let names = std::fs::read_dir(dir.path()).unwrap();
    let mut names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    assert!(names.any(|name| name.starts_with("crew-addresses.json.corrupt-")));

    known.begins(MIA, false, Some(SARI));
    let known = again(&known, dir.path(), &two_chats());
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::Known);
}

#[test]
fn two_that_write_and_save_at_once_lose_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let address = |chat: &str, at: usize| format!("{chat}{at}@shop.example");
    std::thread::scope(|scope| {
        for chat in [MIA, RAKA] {
            let known = &known;
            scope.spawn(move || {
                for at in 0..50 {
                    known.adds(chat, &address(chat, at));
                    known.save();
                }
            });
        }
    });
    let known = again(&known, dir.path(), &two_chats());
    for at in 0..50 {
        for chat in [MIA, RAKA] {
            let one = mail(&address(chat, at));
            assert_eq!(known.heard(MIA, &one), Heard::Known, "{chat} {at}");
        }
    }
}

#[test]
fn an_address_goes_a_year_after_its_last_use() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let old = now_ms() - KEEP_MS - DAY_MS;
    known.wrote_before(None, "old@shop.example and used@shop.example", old);
    known.went(MIA, &[mail("used@shop.example")], &[]);
    let known = again(&known, dir.path(), &two_chats());
    let heard = |text: &str| known.heard(MIA, &mail(text));
    assert_eq!(heard("old@shop.example"), Heard::CannotTell);
    assert_eq!(heard("used@shop.example"), Heard::Known);
}

#[test]
fn of_too_many_the_oldest_goes_with_its_site() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.wrote_before(None, "first@tokosari.example", now_ms() - DAY_MS);
    let many = (0..MAX_KNOWN).map(|at| format!("a{at}@shop.example\n"));
    known.wrote(None, &many.collect::<String>(), "");
    let heard = |address: &Address| known.heard(MIA, address);
    assert_eq!(heard(&mail("first@tokosari.example")), Heard::CannotTell);
    assert_eq!(heard(&site("tokosari.example")), Heard::CannotTell);
    assert_eq!(heard(&mail("a0@shop.example")), Heard::Known);
    assert_eq!(known.held.lock().known.len(), MAX_KNOWN);
}

#[test]
fn a_party_goes_after_thirty_days() {
    let keys = Keys::of(&mail(SARI));
    let now = now_ms();
    for (days, is_there) in [(PARTY_DAYS - 1, true), (PARTY_DAYS + 1, false)] {
        let dir = tempfile::tempdir().unwrap();
        let known = open(dir.path(), &two_chats());
        let gave = Gave {
            people: vec![keys.clone()],
            ..Gave::default()
        };
        known.gets(MIA, gave, now - days * DAY_MS);
        let known = again(&known, dir.path(), &two_chats());
        let heard = known.heard(MIA, &mail(SARI));
        assert_eq!(heard == Heard::Party, is_there, "{days} days");
    }
}

#[test]
fn the_host_says_that_it_saw_nothing_only_when_it_saw_all() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &crew(&[(MIA, None)], &[]));
    let now = two_chats();
    known.follow(&now, Groups::default(), true);
    let heard = |chat| known.heard(chat, &mail(SARI));
    assert_eq!(heard(RAKA), Heard::CannotTell, "the talks are not read");
    known.talks_are_read();
    assert_eq!(heard(RAKA), Heard::Nowhere, "a chat since this start");
    assert_eq!(heard(MIA), Heard::CannotTell, "one from before it");
    assert!(known.talk(RAKA).figures.heard_all);
    assert!(!known.talk(MIA).figures.heard_all);
}

fn shown(amounts: &[Amount]) -> Vec<&str> {
    let shown = amounts.iter().map(|amount| amount.shown.as_str());
    shown.collect()
}

#[test]
fn a_talk_has_whom_the_user_named_and_the_numbers_of_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.begins(MIA, false, Some(&format!("Tell {SARI} that it is $450")));
    known.adds(MIA, "and budi@biji.example, for 3 boxes");
    app_gives(&known, MIA, "get_order", &json!({ "total": 612_500 }));
    let talk = known.talk(MIA);
    let named: Vec<&str> = talk.named.iter().map(|named| named.key.as_str()).collect();
    assert_eq!(named, [SARI, "budi@biji.example"]);
    assert_eq!(shown(&talk.figures.wrote), ["$450", "3"]);
    assert_eq!(shown(&talk.figures.read), ["612500"]);
    assert_eq!(known.talk(RAKA), Talk::default());

    known.asks_for(MIA, &[mail("nobody@x.example")]);
    assert_eq!(known.talk(MIA).named.len(), 2);
    known.asks_for(MIA, &[mail(SARI)]);
    assert!(known.talk(MIA).named.is_empty());

    known.begins(MIA, true, None);
    assert_eq!(shown(&known.talk(MIA).figures.wrote), ["$450", "3"]);
    known.begins(MIA, false, None);
    let figures = known.talk(MIA).figures;
    assert!(figures.wrote.is_empty() && figures.read.is_empty());
    assert_eq!(shown(&figures.before), ["612500", "$450"]);
}

#[test]
fn an_address_that_was_only_written_looks_like_an_older_one_until_something_went_there() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let old = "orders@roaster.example tania@gmail.com";
    known.wrote_before(None, old, now_ms() - 40 * DAY_MS);
    known.wrote(
        None,
        "orders@roasterr.example tanya@gmail.com agus@gmial.com",
        "",
    );
    let known = again(&known, dir.path(), &two_chats());
    let like = |text: &str| known.almost(MIA, &mail(text)).map(|almost| almost.like);
    for (text, older) in [
        ("orders@roasterr.example", "roaster.example"),
        ("office@roasterr.example", "roaster.example"),
        ("tanya@gmail.com", "tania@gmail.com"),
        ("agus@gmial.com", "gmail.com"),
    ] {
        assert_eq!(known.heard(MIA, &site("roasterr.example")), Heard::Known);
        assert_eq!(like(text).as_deref(), Some(older), "{text}");
    }
    assert_eq!(like("orders@roaster.example"), None);
    assert_eq!(like("tania@gmail.com"), None);

    // Two customers who both wrote.
    app_gives(
        &known,
        MIA,
        "list_customers",
        &json!([{ "email": "tanya@gmail.com" }]),
    );
    assert_eq!(like("tanya@gmail.com"), None);
    known.went(
        MIA,
        &[mail("orders@roasterr.example"), mail("agus@gmial.com")],
        &[],
    );
    assert_eq!(like("office@roasterr.example"), None);
    assert_eq!(like("agus@gmial.com"), None);
    assert_eq!(like("joni@gmial.com").as_deref(), Some("gmail.com"));
}

/// "Is orders@roasterr.example real?" is often how the two come together.
#[test]
fn of_two_sites_that_came_together_none_is_quiet_until_something_went_there() {
    let (right, wrong) = ("orders@roaster.example", "orders@roasterr.example");
    let both = format!("{wrong} wrote to us, but our roaster is {right}. Is it real?");
    for said in [vec![both.as_str()], vec![wrong, right], vec![right, wrong]] {
        let dir = tempfile::tempdir().unwrap();
        let known = open(dir.path(), &two_chats());
        let first = now_ms() - 20 * DAY_MS;
        for (at, words) in (0..).zip(&said) {
            known.wrote_before(None, words, first + at * DAY_MS);
        }
        let like = |text: &str| known.almost(MIA, &mail(text)).map(|almost| almost.like);
        assert_eq!(like(wrong).as_deref(), Some("roaster.example"));
        assert_eq!(like(right).as_deref(), Some("roasterr.example"));

        known.went(MIA, &[mail(right)], &[]);
        assert_eq!(like(right), None, "one yes is enough");
        assert_eq!(like(wrong).as_deref(), Some("roaster.example"));
    }
}

#[test]
fn a_site_that_is_only_written_for_long_looks_like_one_that_something_went_to() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    let wrong = mail("orders@roasterr.example");
    known.wrote_before(None, &wrong.shown, now_ms() - 90 * DAY_MS);
    known.wrote(None, "orders@roaster.example", "");
    assert_eq!(known.almost(MIA, &wrong), None);
    known.went(MIA, &[mail("orders@roaster.example")], &[]);
    let like = known.almost(MIA, &wrong).map(|almost| almost.like);
    assert_eq!(like.as_deref(), Some("roaster.example"));
}

#[test]
fn a_forgotten_address_is_new_again() {
    let dir = tempfile::tempdir().unwrap();
    let known = open(dir.path(), &two_chats());
    known.begins(MIA, false, Some(PHONE));
    let abroad = phone("+62 878 5555 1212");
    known.went(MIA, &[abroad.clone(), mail(SARI)], &[]);
    assert!(known.forget(&abroad.shown) && known.forget(SARI));
    assert!(!known.forget(SARI), "it is gone already");
    let known = again(&known, dir.path(), &two_chats());
    assert_eq!(known.heard(MIA, &abroad), Heard::CannotTell);
    assert_eq!(known.heard(MIA, &phone(PHONE)), Heard::CannotTell);
    assert_eq!(known.heard(MIA, &mail(SARI)), Heard::CannotTell);
    let shop = site("https://tokosari.example");
    assert_eq!(known.heard(MIA, &shop), Heard::CannotTell);
}
