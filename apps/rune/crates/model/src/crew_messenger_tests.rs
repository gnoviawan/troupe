use serde_json::json;

use super::*;

const KEY: &str = "123456789:not-a-real-key-not-a-real-key-xxx";

fn now(state: &str) -> CrewMessenger {
    let frame = json!({"messenger": {
        "rev": 7, "state": state, "kind": "telegram", "tells": true,
        "contact": {"name": "Kopi Arunika crew", "username": "kopi_arunika_crew_bot"},
        "person": {"name": "Dina", "username": "dina_kopi"},
    }});
    watched(&frame).expect("a messenger")
}

#[test]
fn the_key_is_found_alone_and_in_the_whole_message() {
    assert_eq!(find_key(KEY), Some(KEY));
    let message = format!("Done! Congratulations on your new bot.\nUse this token to access the HTTP API:\n{KEY}\nKeep your token secure.");
    assert_eq!(find_key(&message), Some(KEY));
    for not in ["", "hello", "123456789", "123456789:short", "12:30 tomorrow", "https://t.me/BotFather", &KEY[..30], &KEY[10..]] {
        assert_eq!(find_key(not), None, "{not}");
    }
}

#[test]
fn a_frame_of_an_older_host_tells_of_no_connection() {
    assert!(watched(&json!({"members": [], "groups": []})).is_none());
    assert_eq!(now("on").state, Is::On);
    assert_eq!(now("a_newer_word").state, Is::Unknown);
}

#[test]
fn a_code_ends_with_the_hosts_clock_unless_this_one_is_off() {
    assert_eq!(code_ends(1_000_000, 700_000), 1_000_000);
    // Ten minutes from now, whichever way the clocks differ.
    assert_eq!(code_ends(1_000_000, 2_000_000), 2_600_000);
    assert_eq!(code_ends(9_000_000, 2_000_000), 2_600_000);
}

#[test]
fn each_state_that_does_not_work_says_what_to_do() {
    assert_eq!(broken(&now("on"), None), None);
    assert_eq!(broken(&now("no_line"), Some("14:10")).as_deref(), Some("No connection to Telegram since 14:10. It goes on by itself."));
    assert_eq!(broken(&now("elsewhere"), None).as_deref(), Some("Another computer uses this contact."));
    let nobody = CrewMessenger { person: None, ..now("elsewhere") };
    assert!(broken(&nobody, None).is_some_and(|words| words.ends_with("make a new one for this computer.")));
    assert!(needs_key(&nobody) && !needs_key(&now("elsewhere")) && !needs_key(&now("blocked")));
    for state in ["refused", "blocked", "no_key", "turned_off", "a_newer_word"] {
        assert!(broken(&now(state), None).is_some(), "{state}");
    }
}

#[test]
fn today_tells_only_what_does_not_repair_itself() {
    let told = |state: &str| on_today(now(state).state).map(|(reason, _)| reason);
    assert_eq!(["refused", "elsewhere", "blocked", "no_key"].map(told), ["refused", "elsewhere", "blocked", "no_key"].map(Some));
    assert_eq!(["none", "hello", "on", "no_line", "turned_off", "a_newer_word"].map(told), [None; 6]);
}

#[test]
fn the_page_is_found_by_the_beginning_of_the_word() {
    assert!(found("telegram") && found(" Tele"));
    assert!(!found("te") && !found("telegram bot") && !found("gram") && !found(""));
}

#[test]
fn the_person_and_the_contact_are_named_as_the_messenger_shows_them() {
    let messenger = now("on");
    assert_eq!(messenger.person.as_ref().map(who).as_deref(), Some("Dina (@dina_kopi)"));
    assert_eq!(contact(&messenger), "@kopi_arunika_crew_bot");
    assert_eq!(who(&CrewMessengerName { name: "Joko".into(), username: None }), "Joko");
}
