//! Every typed role reaches the host: each member's newest text waits its turn, a refused save
//! keeps its text, and a replaced link neither drops a text nor brings an older one back.

use client::ws::{AuthenticatedReply, Output};
use serde_json::json;
use troupe_protocol::ws::{AuthHost, WsError};

use crate::State;
use crate::crew_about_tests::{about, last_upsert_call, settle_last_upsert, upserts};
use crate::host::Host;

const HOST_ROLE: &str = "Help customers. Ask before sending replies.";

/// The roles sent so far, in order, as (member, text).
fn saves(s: &State) -> Vec<(String, String)> {
    upserts(s)
        .iter()
        .filter_map(|sent| {
            let text = sent.get("role")?.as_str()?;
            Some((sent["member"]["id"].as_str()?.to_owned(), text.to_owned()))
        })
        .collect()
}

fn pairs<'a>(sent: &'a [(String, String)]) -> Vec<(&'a str, &'a str)> {
    sent.iter().map(|(id, text)| (id.as_str(), text.as_str())).collect()
}

/// Opens the member's Job tab, types `text` and leaves the field.
fn write_role(s: &mut State, id: &str, text: &str) {
    s.open_crew_member(id);
    s.open_crew_about(id);
    s.crew_ui.role.edit = rune::TextEdit::new(text);
    s.crew_about_tick(Some("crew-about-role"));
    s.crew_about_tick(None);
}

fn refuse(s: &mut State, code: &str, message: &str) {
    let call = last_upsert_call(s);
    s.apply(Output::Reply {
        call,
        result: Err(WsError { code: code.into(), message: message.into(), details: None }),
    });
}

fn toasts(s: &State) -> Vec<(String, Option<String>)> {
    s.toasts.visible().iter().map(|t| (t.title.clone(), t.description.clone())).collect()
}

fn crew(roles: serde_json::Value) -> serde_json::Value {
    json!({
        "members": [
            {"id":"mia","name":"Mia","title":"Customer chat","brain":{"agentId":"assistant"},"chatId":"crew-mia"},
            {"id":"leo","name":"Leo","title":"Inbox","brain":{"agentId":"assistant"}}
        ],
        "roles": roles
    })
}

#[test]
fn each_members_newest_text_is_saved_one_after_the_other() {
    let mut s = about();
    s.set_member_field("mia", "notify", json!("quiet"));
    write_role(&mut s, "mia", "Mia, first try.");
    write_role(&mut s, "leo", "Leo sorts the inbox.");
    write_role(&mut s, "mia", "Mia, second try.");
    assert!(saves(&s).is_empty(), "the other change is still on the wire");

    settle_last_upsert(&mut s);
    assert_eq!(pairs(&saves(&s)), [("leo", "Leo sorts the inbox.")], "one save at a time");
    settle_last_upsert(&mut s);
    assert_eq!(pairs(&saves(&s)), [("leo", "Leo sorts the inbox."), ("mia", "Mia, second try.")]);
    settle_last_upsert(&mut s);
    assert_eq!(saves(&s).len(), 2, "nothing is left to send");
    assert_eq!(s.crew.roles["leo"], "Leo sorts the inbox.");
    assert_eq!(s.crew.roles["mia"], "Mia, second try.");
    assert!(toasts(&s).is_empty());
}

#[test]
fn a_newer_text_follows_its_own_save_while_another_member_is_open() {
    let mut s = about();
    write_role(&mut s, "mia", "Mia, first try.");
    write_role(&mut s, "mia", "Mia, second try.");
    write_role(&mut s, "leo", "Leo sorts the inbox.");
    assert_eq!(pairs(&saves(&s)), [("mia", "Mia, first try.")]);

    // The host tells every window about the first save before it answers this one.
    s.crew_watched(crew(json!({"mia": "Mia, first try."})));
    settle_last_upsert(&mut s);
    settle_last_upsert(&mut s);
    let sent = saves(&s);
    assert_eq!(
        pairs(&sent[1..]),
        [("leo", "Leo sorts the inbox."), ("mia", "Mia, second try.")],
        "this device's own save is not somebody else's change"
    );
}

#[test]
fn a_refused_save_keeps_its_text_says_whose_and_lets_the_next_one_go() {
    let mut s = about();
    write_role(&mut s, "mia", "Mia, too long.");
    write_role(&mut s, "leo", "Leo sorts the inbox.");
    refuse(&mut s, "io", "The file could not be written.");

    assert_eq!(
        toasts(&s),
        [("Mia's job was not saved".to_owned(), Some("The file could not be written.".to_owned()))],
        "Leo is on screen, so the message names Mia"
    );
    assert_eq!(pairs(&saves(&s)), [("mia", "Mia, too long."), ("leo", "Leo sorts the inbox.")]);
    settle_last_upsert(&mut s);
    s.open_crew_member("mia");
    s.open_crew_about("mia");
    assert_eq!(s.crew_ui.role.edit.text, "Mia, too long.");
    assert_eq!(s.crew_ui.role.opened, HOST_ROLE, "it is still a change to save");
}

#[test]
fn a_replaced_link_keeps_the_newer_text_and_every_other_member() {
    let mut s = about();
    s.crew.host = Some(s.host_switcher.active_host_id.clone());
    write_role(&mut s, "mia", "Mia, first try.");
    write_role(&mut s, "mia", "Mia, second try.");
    write_role(&mut s, "leo", "Leo sorts the inbox.");
    assert_eq!(pairs(&saves(&s)), [("mia", "Mia, first try.")]);

    s.begin();
    // The first save had landed; only its answer was lost.
    s.crew_watched(crew(json!({"mia": "Mia, first try."})));
    settle_last_upsert(&mut s);
    settle_last_upsert(&mut s);
    let sent = saves(&s);
    assert_eq!(pairs(&sent[1..]), [("leo", "Leo sorts the inbox."), ("mia", "Mia, second try.")]);
    assert_eq!(s.crew.roles["mia"], "Mia, second try.");
}

#[test]
fn going_back_to_the_text_on_the_wire_drops_the_one_that_waited() {
    let mut s = about();
    write_role(&mut s, "mia", "Mia, first try.");
    write_role(&mut s, "mia", "Mia, second try.");
    write_role(&mut s, "mia", "Mia, first try.");
    settle_last_upsert(&mut s);
    assert_eq!(pairs(&saves(&s)), [("mia", "Mia, first try.")]);
    assert_eq!(s.crew.roles["mia"], "Mia, first try.");
}

#[test]
fn a_waiting_text_that_meets_someone_elses_change_says_so() {
    let mut s = about();
    s.set_member_field("mia", "notify", json!("quiet"));
    write_role(&mut s, "mia", "Mine.");
    write_role(&mut s, "leo", "Leo sorts the inbox.");
    s.crew_watched(crew(json!({"mia": "Theirs."})));
    settle_last_upsert(&mut s);
    settle_last_upsert(&mut s);
    assert_eq!(pairs(&saves(&s)), [("leo", "Leo sorts the inbox.")], "their text is not overwritten");
    assert_eq!(
        toasts(&s),
        [(
            "Mia's job was changed somewhere else".to_owned(),
            Some("Your text is not saved yet. Open their job to choose which one to keep.".to_owned())
        )]
    );
    s.open_crew_member("mia");
    s.open_crew_about("mia");
    assert_eq!(s.crew_ui.role.edit.text, "Mine.");
    assert!(s.about_role_conflict(), "the Job tab offers both");
}

/// Mia's Job tab on a computer that opened without an id and said "host-a" when it signed the
/// link in.
fn on_host_a() -> State {
    let mut s = about();
    s.crew.host = Some(s.host_switcher.active_host_id.clone());
    s.apply(Output::Authenticated(AuthenticatedReply {
        host: Some(AuthHost {
            id: "host-a".into(),
            display_name: "Studio".into(),
            public_spki: "spki-a".into(),
            generation: 1,
        }),
        ..Default::default()
    }));
    s
}

/// What a switch through Troupe Connect does to the crew: the link moves, `active_host_id` stays.
/// The commands sent before it are no longer listed.
fn switch(s: &mut State, host: Host) {
    s.session.host.get_or_insert_with(Host::quiet);
    s.reset_for_host_switch();
    s.connect(host);
}

fn open_computer(s: &mut State, host_id: &str) {
    switch(s, Host::quiet_for(host_id, &format!("https://relay.example/{host_id}")));
    s.crew_watched(crew(json!({"mia": HOST_ROLE})));
}

#[test]
fn the_text_of_a_removed_member_goes_with_them() {
    let mut s = about();
    s.set_member_field("mia", "notify", json!("quiet"));
    write_role(&mut s, "mia", "Mia, not sent yet.");
    write_role(&mut s, "leo", "Leo sorts the inbox.");
    // Another window lets Mia go while both texts wait.
    let mut left = crew(json!({}));
    left["members"].as_array_mut().expect("members").remove(0);
    s.crew_watched(left);
    settle_last_upsert(&mut s);
    assert_eq!(pairs(&saves(&s)), [("leo", "Leo sorts the inbox.")]);
    assert!(toasts(&s).is_empty(), "there is no job to open and choose in");
    let role = &s.crew_ui.role;
    assert!(!role.queued.contains_key("mia") && !role.drafts.contains_key("mia") && !role.unanswered.contains_key("mia"));
}

#[test]
fn a_computer_that_tells_its_id_keeps_the_texts_typed_before() {
    let mut s = on_host_a();
    write_role(&mut s, "mia", "Mia, first try.");
    s.connect(Host::quiet());
    s.crew_watched(crew(json!({"mia": HOST_ROLE})));
    let sent = saves(&s);
    assert_eq!(pairs(&sent[1..]), [("mia", "Mia, first try.")], "sent again on the new link");
    assert!(toasts(&s).is_empty());
}

#[test]
fn a_waiting_text_is_not_written_to_the_same_member_of_another_computer() {
    let mut s = on_host_a();
    write_role(&mut s, "mia", "Mia of host-a.");
    write_role(&mut s, "leo", "Leo of host-a.");
    let active = s.host_switcher.active_host_id.clone();

    open_computer(&mut s, "host-b");
    assert_eq!(s.host_switcher.active_host_id, active, "the switch does not say so");
    assert!(saves(&s).is_empty(), "host-b's Mia and Leo keep their jobs");
    s.open_crew_member("mia");
    s.open_crew_about("mia");
    assert_eq!(s.crew_ui.role.edit.text, HOST_ROLE);
    assert_eq!(
        toasts(&s),
        [(
            "Some crew changes may not be saved".to_owned(),
            Some("You opened another computer first. Check them when you come back to this one.".to_owned())
        )]
    );
}

#[test]
fn pairing_again_with_the_same_computer_keeps_the_waiting_text() {
    let mut s = on_host_a();
    write_role(&mut s, "mia", "Mia, first try.");
    open_computer(&mut s, "host-a");
    assert_eq!(pairs(&saves(&s)), [("mia", "Mia, first try.")]);
    assert!(toasts(&s).is_empty());
}

#[test]
fn pairing_again_twice_keeps_the_waiting_text() {
    let mut s = on_host_a();
    write_role(&mut s, "mia", "Mia, first try.");
    // The first try never signs in, so only its link says who it is for.
    switch(&mut s, Host::quiet_for("host-a", "https://studio.example"));
    open_computer(&mut s, "host-a");
    assert_eq!(pairs(&saves(&s)), [("mia", "Mia, first try.")]);
    assert!(toasts(&s).is_empty());
}

#[test]
fn opening_this_desktops_own_server_again_keeps_the_waiting_text() {
    let mut s = about();
    s.crew.host = Some(s.host_switcher.active_host_id.clone());
    write_role(&mut s, "mia", "Mia, first try.");
    // Neither link carries an id. Both go to the same address.
    switch(&mut s, Host::quiet());
    s.crew_watched(crew(json!({"mia": HOST_ROLE})));
    assert_eq!(pairs(&saves(&s)), [("mia", "Mia, first try.")]);
    assert!(toasts(&s).is_empty());
}

#[test]
fn anything_half_typed_says_so_when_another_computer_opens() {
    let typed: [(&str, fn(&mut State)); 4] = [
        ("a memory note", |s| s.crew_ui.memory.add = rune::TextEdit::new("Pak Budi pays late")),
        ("a routine's sentence", |s| s.crew_ui.routines.ask = rune::TextEdit::new("Every Monday")),
        ("a hire", |s| s.edit_crew_member(None)),
        ("an approval edit", |s| {
            s.crew_ui.approval.editing.insert("perm-mia".into());
        }),
    ];
    for (what, type_it) in typed {
        let mut s = on_host_a();
        type_it(&mut s);
        open_computer(&mut s, "host-b");
        let titles: Vec<String> = toasts(&s).into_iter().map(|(title, _)| title).collect();
        assert_eq!(titles, ["Some crew changes may not be saved"], "{what}");
    }
}

#[test]
fn a_command_without_an_answer_says_so_when_another_computer_opens() {
    let sent: [(&str, fn(&mut State)); 8] = [
        ("a member's setting", |s| s.set_member_field("mia", "notify", json!("quiet"))),
        ("a pause", |s| s.set_crew_paused(true)),
        ("a memory note taken away", |s| s.remove_about_memory("mia", "note-1")),
        ("a routine's delete", |s| {
            s.crew_ui.routines.delete = Some("monday".into());
            s.delete_routine();
        }),
        ("a group's delete", |s| {
            s.crew_ui.groups.delete = Some("shop-team".into());
            s.delete_group();
        }),
        ("a turn's stop", |s| s.turn_act("shop-team", "turn-1", crate::crew::rooms::Act::Stop)),
        ("a rule's delete", |s| s.crew_rule_delete("rule-1")),
        ("a job put back after its save lost the answer", |s| {
            write_role(s, "mia", "Mia, second try.");
            refuse(s, crate::sync::CLOSED, "");
            s.crew_ui.role.edit = rune::TextEdit::new(HOST_ROLE);
        }),
    ];
    for (what, send) in sent {
        let mut s = on_host_a();
        send(&mut s);
        open_computer(&mut s, "host-b");
        let said = toasts(&s).iter().filter(|(title, _)| title == "Some crew changes may not be saved").count();
        assert_eq!(said, 1, "{what}");
    }
}

#[test]
fn a_refused_old_text_is_not_lost_to_the_save_that_landed_unanswered() {
    for looks_away in [false, true] {
        let mut s = about();
        write_role(&mut s, "mia", "Mia, second try.");
        refuse(&mut s, crate::sync::CLOSED, "");
        s.crew_ui.role.edit = rune::TextEdit::new(HOST_ROLE);
        s.crew_about_tick(Some("crew-about-role"));
        s.crew_about_tick(None);
        assert_eq!(pairs(&saves(&s)), [("mia", "Mia, second try."), ("mia", HOST_ROLE)]);
        // The save whose answer was lost had landed.
        s.crew_watched(crew(json!({"mia": "Mia, second try."})));
        s.crew_about_tick(None);
        if looks_away {
            s.open_crew_member("leo");
            s.open_crew_about("leo");
        }
        refuse(&mut s, "io", "The file could not be written.");

        s.open_crew_member("mia");
        s.open_crew_about("mia");
        s.crew_about_tick(None);
        assert_eq!(s.crew_ui.role.edit.text, HOST_ROLE, "looks away: {looks_away}");
        assert_eq!(s.crew_ui.role.opened, "Mia, second try.", "it is a change to save");
    }
}

#[test]
fn todays_words_stay_in_their_field_and_a_clean_switch_says_nothing() {
    let mut s = on_host_a();
    s.crew_ui.intro.ask = rune::TextEdit::new("Plan my week");
    open_computer(&mut s, "host-b");
    assert_eq!(s.crew_ui.intro.ask.text, "Plan my week");
    assert!(toasts(&s).is_empty());
}

#[test]
fn an_old_text_put_back_does_not_overwrite_someone_elses_change() {
    let mut s = about();
    write_role(&mut s, "mia", "Mia, second try.");
    refuse(&mut s, crate::sync::CLOSED, "");
    s.crew_watched(crew(json!({"mia": "Theirs."})));
    write_role(&mut s, "mia", HOST_ROLE);
    assert_eq!(pairs(&saves(&s)), [("mia", "Mia, second try.")], "nothing goes over their text");
    assert!(s.about_role_conflict(), "the Job tab offers both");
    s.overwrite_about_role();
    assert_eq!(saves(&s).last().expect("a save").1, HOST_ROLE);
}

#[test]
fn a_memory_note_on_its_way_can_be_added_again_after_pairing_again() {
    let mut s = on_host_a();
    s.open_crew_member("mia");
    s.open_crew_about("mia");
    s.crew_ui.memory.add = rune::TextEdit::new("Pak Budi pays late");
    s.add_about_memory("mia");
    let id = s.crew_ui.memory.add_command.clone().expect("the note went out").1;
    assert!(s.crew_ui.memory.pending.is_some());

    open_computer(&mut s, "host-a");
    assert_eq!(s.crew_ui.memory.pending, None, "nothing waits for the old link");
    assert_eq!(s.crew_ui.memory.add.text, "Pak Budi pays late");
    s.add_about_memory("mia");
    assert_eq!(s.crew_ui.memory.add_command.clone().expect("it goes again").1, id, "the host adds it once");
}
