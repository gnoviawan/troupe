//! Groups against the host: what the form and About this group send, and what the screen says
//! after each answer.

use client::ws::{Command, Output};
use model::crew::CrewPage;
use model::crew_groups::Change;
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{DeviceAccess, WsWatchName};

use crate::crew_routines_tests::{answer, calls};
use crate::sync::CLOSED;
use crate::tests::{connected, present, runtime_with, tap, tap_settled};
use crate::{State, crew};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const UPSERT: &str = "crew_group_upsert";
const DELETE: &str = "crew_group_delete";
const OLDER: &str = "Teammates in a group might not ask you first. Your computer has an older Troupe. Update it to change that.";

pub(crate) fn live(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    scene(&mut s);
    s.session.status = client::link::Status::Live;
    s
}

/// The host's whole view with these groups, as every group command answers.
pub(crate) fn view(s: &State, groups: &Value) -> Value {
    json!({ "members": s.crew.members, "groups": groups })
}

pub(crate) fn frame(s: &mut State, groups: &Value) {
    let delta = view(s, groups);
    s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: String::new(), delta });
}

/// Shop team as the scene has it, with some fields changed.
pub(crate) fn shop(changes: Value) -> Value {
    let mut group = json!({
        "id": "shop-team", "name": "Shop team", "members": ["nina", "raka", "mia", "bima"], "lead": "nina",
        "brief": "We roast on Tuesday.", "hopCap": 3, "approvals": "ask", "archived": false,
    });
    for (key, value) in changes.as_object().expect("fields") {
        group[key] = value.clone();
    }
    group
}

/// About Shop team, on a live link.
pub(crate) fn about() -> State {
    let mut s = live(crew::group_about_scene);
    frame(&mut s, &json!([shop(json!({}))]));
    s
}

/// The form with a name and two members.
pub(crate) fn filled() -> State {
    let mut s = live(crew::group_empty_rail_scene);
    s.new_group();
    let draft = s.crew_ui.groups.draft.as_mut().expect("the form");
    draft.name = TextEdit::new("  Shop team ");
    draft.toggle("raka");
    draft.toggle("mia");
    s
}

pub(crate) fn page(s: &State) -> Option<&str> {
    match &s.crew.crew_page {
        CrewPage::Group { id } => Some(id),
        _ => None,
    }
}

/// `text` as one reads it: where a line may not break is still a space.
pub(crate) fn as_read(text: &str) -> String {
    text.replace('\u{a0}', " ")
}

pub(crate) fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| as_read(text) == words) && !e.exiting)
}

/// Some text on screen has these words in it.
pub(crate) fn tells(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| as_read(text).contains(words)) && !e.exiting)
}

pub(crate) fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .disabled
}

pub(crate) fn update(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        change(s);
        true
    });
    rt.frame(0.1);
    rt.frame(0.2);
}

#[test]
fn boot_asks_nothing_about_groups() {
    let s = connected();
    let crew: Vec<&str> = s
        .session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Watch { watch: WsWatchName::Crew, scope } => Some(scope.as_str()),
            Command::RawCall { kind, .. } => {
                assert!(!kind.contains("group"), "{kind}");
                None
            }
            _ => None,
        })
        .collect();
    assert_eq!(crew, ["", "requests"], "the whole crew, then the approval requests");
}

#[test]
fn a_new_group_is_sent_once_and_its_page_opens() {
    let mut rt = runtime_with(live(crew::group_empty_rail_scene), DESKTOP);
    tap_settled(&mut rt, "crew-group-new");
    assert!(present(&rt, "crew-group-form-dialog"));
    let focused = rt.elements().iter().any(|e| e.key.as_deref() == Some("crew-group-name") && e.focused);
    assert!(focused, "typing starts in the name");
    tap(&mut rt, "crew-group-pick-raka");
    tap(&mut rt, "crew-group-pick-mia");
    tap(&mut rt, "crew-group-create");
    assert!(says(&rt, "Give the group a name.") && calls(&rt.state, UPSERT).is_empty(), "it has no name yet");
    assert!(tells(&rt, "Raka steps in when nobody does."), "the first one picked leads");
    update(&mut rt, |s| s.crew_ui.groups.draft.as_mut().expect("the form").name = TextEdit::new(" Shop team "));
    tap(&mut rt, "crew-group-create");
    tap(&mut rt, "crew-group-create");
    let sent = calls(&rt.state, UPSERT);
    assert_eq!(sent.len(), 1);
    let group = json!({
        "id": "shop-team", "name": "Shop team", "members": ["raka", "mia"], "lead": "raka", "brief": "",
        "hopCap": 3, "approvals": "ask", "answers": "everyone", "archived": false,
    });
    assert_eq!(sent[0].1, json!({ "group": group }));
    assert!(sent[0].2.is_some(), "a command id");
    assert!(present(&rt, "crew-group-form-dialog"), "the form stays while it saves");
    let saved = view(&rt.state, &json!([group]));
    update(&mut rt, |s| answer(s, UPSERT, Ok(saved)));
    assert_eq!(page(&rt.state), Some("shop-team"));
    assert!(rt.state.crew_ui.groups.draft.is_none());
    assert!(present(&rt, "crew-rail-group-shop-team"), "it is in the rail");
    assert!(says(&rt, "2 teammates · Raka leads"));
    assert!(says(&rt, "Loading messages…"), "the conversation is asked for");
}

#[test]
fn the_form_sends_who_answers_when_to_ask_and_without_asking() {
    let mut rt = runtime_with(filled(), DESKTOP);
    tap_settled(&mut rt, "crew-group-new-answers-pick");
    // Everyone, the lead, then only who is mentioned.
    tap_settled(&mut rt, "crew-group-new-answers-item2");
    tap_settled(&mut rt, "crew-group-new-hops-pick");
    tap_settled(&mut rt, "crew-group-new-hops-item0");
    tap(&mut rt, "crew-group-new-acts-allow");
    tap(&mut rt, "crew-group-create");
    let group = &calls(&rt.state, UPSERT)[0].1["group"];
    assert_eq!(group["lead"], Value::Null);
    assert_eq!(group["hopCap"], 1);
    assert_eq!(group["approvals"], "allowAll");
}

#[test]
fn a_refusal_shows_in_the_form() {
    let mut s = filled();
    s.crew_create_group();
    answer(&mut s, UPSERT, Err(("APPROVE_NOT_ALLOWED", "raw words")));
    let draft = s.crew_ui.groups.draft.as_ref().expect("the form stays");
    assert_eq!(draft.error.as_deref(), Some("This device can't turn that on."));
    assert_eq!((draft.name.text.as_str(), draft.picked.len()), ("  Shop team ", 2));
    assert_ne!(page(&s), Some("shop-team"));
    s.crew_create_group();
    let sent = calls(&s, UPSERT);
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0].2, sent[1].2, "an answered command is over");
}

#[test]
fn a_retry_after_a_dropped_link_is_the_same_command() {
    let mut s = filled();
    s.crew_create_group();
    answer(&mut s, UPSERT, Err((CLOSED, "")));
    assert!(s.crew_ui.groups.draft.as_ref().is_some_and(|d| d.error.is_some() && !d.saving));
    s.crew_create_group();
    let sent = calls(&s, UPSERT);
    assert_eq!(sent.len(), 2);
    assert_eq!((&sent[0].1, &sent[0].2), (&sent[1].1, &sent[1].2));
}

#[test]
fn a_create_still_counts_when_the_delete_before_it_is_answered() {
    for landed in [false, true] {
        let mut s = filled();
        frame(&mut s, &json!([shop(json!({"id": "old-team", "name": "Old team"}))]));
        s.crew_ui.groups.delete = Some("old-team".into());
        s.delete_group();
        s.crew_create_group();
        s.close_new_group();
        let left = view(&s, &json!([]));
        answer(&mut s, DELETE, Ok(left));
        if landed {
            frame(&mut s, &json!([shop(json!({}))]));
        }
        s.leave_crew();
        let warned = s.toasts.visible().iter().any(|t| t.title == "Some crew changes may not be saved");
        assert_eq!(warned, !landed, "landed: {landed}");
    }
}

#[test]
fn a_group_that_landed_without_an_answer_opens_from_the_next_frame() {
    let mut s = filled();
    s.crew_create_group();
    answer(&mut s, UPSERT, Err((CLOSED, "")));
    frame(&mut s, &json!([shop(json!({"members": ["raka", "mia"], "lead": "raka"}))]));
    assert!(s.crew_ui.groups.draft.is_none());
    assert_eq!(page(&s), Some("shop-team"));
    assert_eq!(calls(&s, UPSERT).len(), 1);
}

#[test]
fn a_taken_name_gets_a_numbered_id() {
    let mut s = filled();
    frame(&mut s, &json!([shop(json!({}))]));
    s.crew_create_group();
    assert_eq!(calls(&s, UPSERT)[0].1["group"]["id"], "shop-team-2");
}

#[test]
fn removing_the_lead_leaves_nobody_leading() {
    let mut rt = runtime_with(about(), DESKTOP);
    assert!(present(&rt, "crew-group-leads-nina"));
    tap_settled(&mut rt, "crew-group-more-nina");
    // Make lead, Open chat, a line, Remove from group.
    tap_settled(&mut rt, "crew-group-member-menu-item3");
    let group = &calls(&rt.state, UPSERT)[0].1["group"];
    assert_eq!(group["members"], json!(["raka", "mia", "bima"]));
    assert_eq!(group["lead"], Value::Null);
    assert!(!present(&rt, "crew-group-member-nina"), "the list shows it at once");
    assert!(says(&rt, "Anyone can ask anyone in here."));
}

#[test]
fn a_member_is_added_and_made_lead() {
    let mut rt = runtime_with(about(), DESKTOP);
    tap_settled(&mut rt, "crew-group-add-someone");
    tap_settled(&mut rt, "crew-group-add-item0");
    let joined = json!(["nina", "raka", "mia", "bima", "leo"]);
    assert_eq!(calls(&rt.state, UPSERT)[0].1["group"]["members"], joined);
    let saved = view(&rt.state, &json!([shop(json!({ "members": joined }))]));
    update(&mut rt, |s| answer(s, UPSERT, Ok(saved)));
    tap_settled(&mut rt, "crew-group-more-leo");
    tap_settled(&mut rt, "crew-group-member-menu-item0");
    assert_eq!(calls(&rt.state, UPSERT)[1].1["group"]["lead"], "leo");
    assert!(says(&rt, "Only Leo"));
}

#[test]
fn the_last_member_stays() {
    let mut s = about();
    frame(&mut s, &json!([shop(json!({"members": ["nina"]}))]));
    s.change_group("shop-team", Change::Remove("nina".into()));
    assert!(calls(&s, UPSERT).is_empty());
}

#[test]
fn quick_presses_end_on_the_last_value() {
    let mut rt = runtime_with(about(), DESKTOP);
    for item in ["crew-group-hops-item3", "crew-group-hops-item4", "crew-group-hops-item5"] {
        tap_settled(&mut rt, "crew-group-hops-pick");
        tap_settled(&mut rt, item);
    }
    let sent = calls(&rt.state, UPSERT);
    assert_eq!(sent.len(), 1, "one save at a time");
    assert_eq!(sent[0].1["group"]["hopCap"], 4);
    assert!(says(&rt, "6 times"), "the presses show at once");
    let saved = view(&rt.state, &json!([shop(json!({"hopCap": 4}))]));
    update(&mut rt, |s| answer(s, UPSERT, Ok(saved)));
    let sent = calls(&rt.state, UPSERT);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].1["group"]["hopCap"], 6);
}

#[test]
fn a_refused_change_goes_back_and_says_why() {
    let mut s = about();
    s.change_group("shop-team", Change::JustDoIt(true));
    assert!(s.open_group().is_some_and(|g| g.just_do_it()));
    answer(&mut s, UPSERT, Err(("APPROVE_NOT_ALLOWED", "raw words")));
    assert!(s.open_group().is_some_and(|g| !g.just_do_it()));
    let toasts = s.toasts.visible();
    let toast = toasts.last().expect("a notice");
    assert_eq!(toast.title, "Could not change Shop team");
    assert_eq!(toast.description.as_deref(), Some("This device can't turn that on."));
}

#[test]
fn a_refused_change_of_one_group_leaves_the_change_of_another() {
    let mut s = about();
    let events = json!({"id": "events", "name": "Events", "members": ["raka", "mia"], "brief": "", "hopCap": 3});
    frame(&mut s, &json!([shop(json!({})), events]));
    s.change_group("shop-team", Change::JustDoIt(true));
    s.change_group("events", Change::Archived(true));
    s.change_group("shop-team", Change::Archived(true));
    assert_eq!(calls(&s, UPSERT).len(), 1, "one save at a time");
    answer(&mut s, UPSERT, Err(("APPROVE_NOT_ALLOWED", "raw words")));
    assert_eq!(s.toasts.visible().last().expect("a notice").title, "Could not change Shop team");
    let sent = calls(&s, UPSERT);
    assert_eq!(sent.len(), 2, "what was picked over the refused change does not go");
    assert_eq!(sent[1].1["group"]["id"], "events");
    assert_eq!(sent[1].1["group"]["archived"], true);
    answer(&mut s, UPSERT, Err(("STORE_FAILED", "Disk full")));
    assert_eq!(s.toasts.visible().last().expect("a notice").title, "Could not change Events");
}

#[test]
fn typing_survives_a_frame_and_is_sent_on_save() {
    let mut s = about();
    let id = "shop-team";
    let brief = |s: &State| s.crew_ui.groups.brief(id).expect("the brief").edit.text.clone();
    frame(&mut s, &json!([shop(json!({"brief": "We roast on Friday."}))]));
    assert_eq!(brief(&s), "We roast on Friday.", "nothing typed, so it follows");
    *s.group_brief_edit("shop-team") = TextEdit::new("We never roast.");
    frame(&mut s, &json!([shop(json!({"brief": "We roast on Sunday."}))]));
    assert_eq!(brief(&s), "We never roast.");
    assert!(calls(&s, UPSERT).is_empty(), "typing saves nothing");
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-group-brief-changed"));
    tap(&mut rt, "crew-group-brief-save");
    assert_eq!(calls(&rt.state, UPSERT)[0].1["group"]["brief"], "We never roast.");
    let saved = view(&rt.state, &json!([shop(json!({"brief": "We never roast."}))]));
    update(&mut rt, |s| answer(s, UPSERT, Ok(saved)));
    assert!(!present(&rt, "crew-group-brief-save"), "nothing left to save");
}

#[test]
fn unsaved_words_are_there_after_looking_elsewhere() {
    let mut s = about();
    *s.group_brief_edit("shop-team") = TextEdit::new("Half a sent");
    s.open_crew_page(CrewPage::Today);
    s.open_crew_page(CrewPage::Group { id: "shop-team".into() });
    assert!(s.crew_ui.groups.about.is_none(), "the rail opens the conversation");
    s.open_group_about("shop-team");
    assert_eq!(s.crew_ui.groups.brief("shop-team").expect("the brief").edit.text, "Half a sent");
}

#[test]
fn a_group_is_renamed_from_its_page() {
    let mut rt = runtime_with(about(), DESKTOP);
    tap(&mut rt, "crew-group-rename");
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    rt.frame(0.048);
    let typed = rt.state.crew_ui.groups.name.as_ref().map(|name| name.edit.text.clone());
    assert_ne!(typed.as_deref(), Some("Shop team"), "the name takes the keyboard when it opens");
    let write = |s: &mut State, words: &str| s.crew_ui.groups.name.as_mut().expect("the field").edit = TextEdit::new(words);
    update(&mut rt, |s| write(s, "   "));
    assert!(disabled(&rt, "crew-group-rename-save"), "a group has a name");
    update(&mut rt, |s| write(s, " Front shop "));
    tap(&mut rt, "crew-group-rename-save");
    let group = &calls(&rt.state, UPSERT)[0].1["group"];
    assert_eq!((group["id"].as_str(), group["name"].as_str()), (Some("shop-team"), Some("Front shop")));
    let saved = view(&rt.state, &json!([shop(json!({"name": "Front shop"}))]));
    update(&mut rt, |s| answer(s, UPSERT, Ok(saved)));
    assert!(says(&rt, "About Front shop"));
}

#[test]
fn deleting_a_group_asks_first_and_goes_to_today() {
    let mut rt = runtime_with(about(), DESKTOP);
    tap_settled(&mut rt, "crew-group-delete");
    assert!(says(
        &rt,
        "Work under way here stops. The conversation and what each teammate did for it are deleted. Their own chats stay."
    ));
    assert!(calls(&rt.state, DELETE).is_empty());
    tap(&mut rt, "confirm");
    let sent = calls(&rt.state, DELETE);
    assert_eq!(sent[0].1, json!({"groupId": "shop-team"}));
    assert!(sent[0].2.is_some());
    let saved = view(&rt.state, &json!([]));
    update(&mut rt, |s| answer(s, DELETE, Ok(saved)));
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
}

#[test]
fn a_change_never_follows_a_delete() {
    let mut rt = runtime_with(about(), DESKTOP);
    update(&mut rt, |s| {
        s.change_group("shop-team", Change::Hops(4));
        s.change_group("shop-team", Change::Hops(5));
    });
    tap_settled(&mut rt, "crew-group-delete");
    tap_settled(&mut rt, "confirm");
    for key in ["crew-group-hops-pick", "crew-group-brief", "crew-group-rename", "crew-group-archive", "crew-group-delete"] {
        assert!(disabled(&rt, key), "{key}");
    }
    // The first save answers after the delete went out. The second press is dropped, not sent.
    let saved = view(&rt.state, &json!([shop(json!({"hopCap": 4}))]));
    update(&mut rt, |s| {
        answer(s, UPSERT, Ok(saved));
        s.change_group("shop-team", Change::Hops(9));
    });
    assert_eq!(calls(&rt.state, UPSERT).len(), 1);
    assert_eq!(calls(&rt.state, DELETE).len(), 1);
    // A refused delete gives the group back as the host has it.
    update(&mut rt, |s| answer(s, DELETE, Err(("STORE_FAILED", "Disk full"))));
    assert!(!disabled(&rt, "crew-group-hops-pick") && !disabled(&rt, "crew-group-delete"));
    assert_eq!(rt.state.open_group().map(|g| g.hop_cap), Some(4));
    update(&mut rt, |s| s.change_group("shop-team", Change::Hops(9)));
    assert_eq!(calls(&rt.state, UPSERT)[1].1["group"]["hopCap"], 9);
}

#[test]
fn a_group_deleted_on_another_device_closes() {
    let mut s = about();
    frame(&mut s, &json!([]));
    assert_eq!(s.crew.crew_page, CrewPage::Today);
    assert!(s.crew_ui.groups.about.is_none());
}

#[test]
fn an_archived_group_leaves_the_rail_and_comes_back() {
    let mut rt = runtime_with(about(), DESKTOP);
    tap(&mut rt, "crew-group-archive");
    assert_eq!(calls(&rt.state, UPSERT)[0].1["group"]["archived"], true);
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
    let archived = view(&rt.state, &json!([shop(json!({"archived": true}))]));
    update(&mut rt, |s| answer(s, UPSERT, Ok(archived)));
    assert!(!present(&rt, "crew-rail-group-shop-team"));
    assert!(says(&rt, "Archived 1") && says(&rt, "No groups yet"));
    tap_settled(&mut rt, "crew-groups-archived");
    tap_settled(&mut rt, "crew-group-restore-shop-team");
    assert_eq!(calls(&rt.state, UPSERT)[1].1["group"]["archived"], false);
    assert!(present(&rt, "crew-rail-group-shop-team") && !present(&rt, "crew-groups-archived"));
}

#[test]
fn an_older_host_is_not_offered_what_it_does_not_know() {
    let mut s = about();
    let mut old = shop(json!({}));
    let fields = old.as_object_mut().expect("a group");
    fields.remove("approvals");
    fields.remove("archived");
    frame(&mut s, &json!([old]));
    let mut rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-group-hops-pick"));
    assert!(!present(&rt, "crew-group-acts") && !present(&rt, "crew-group-archive"));
    update(&mut rt, State::new_group);
    assert!(!present(&rt, "crew-group-new-acts"));
}

#[test]
fn a_line_for_each_thing_ask_me_first_does_not_do_names_who_it_is_about() {
    let mut s = live(crew::group_about_scene);
    s.crew.asks = model::crew_asks::AsksView::read(Some(&json!({"groups": {"shop-team": {
        "nina": {"level": "first"}, "raka": {"level": "never"}, "mia": {"level": "first", "readOnly": true},
        "bima": {"level": "some"},
    }}})));
    let mut rt = runtime_with(s, DESKTOP);
    let lines = [
        "Raka can't work here: Raka's AI can't ask you first.",
        "Mia only answers here: Mia's AI changes nothing while it has to ask.",
        "Bima works with an AI that may act without asking.",
    ];
    for words in lines {
        assert!(says(&rt, words), "{words}");
    }
    assert!(!present(&rt, "crew-group-asks-older") && !tells(&rt, "Nina can't"));
    assert!(!present(&rt, "crew-group-asks-because"), "the long truth waits behind Why?");
    tap(&mut rt, "crew-group-asks-why");
    assert!(present(&rt, "crew-group-asks-because"));
    tap(&mut rt, "crew-group-acts-allow");
    assert!(lines.iter().all(|words| !says(&rt, words)), "nobody is asked to ask");
    assert!(!present(&rt, "crew-group-asks-why") && !present(&rt, "crew-group-asks-because"));
}

#[test]
fn several_teammates_share_a_line_and_more_than_three_are_counted() {
    let asks = |level: &str, members: &[&str]| {
        let members: serde_json::Map<String, Value> =
            members.iter().map(|id| ((*id).to_owned(), json!({"level": level}))).collect();
        model::crew_asks::AsksView::read(Some(&json!({"groups": {"shop-team": members}})))
    };
    let mut s = live(crew::group_about_scene);
    s.crew.asks = asks("first", &["nina", "bima"]);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Raka and Mia work with an AI that may act without asking."));
    let mut s = live(crew::group_about_scene);
    s.crew.asks = asks("never", &["nina", "raka", "mia", "bima"]);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "4 teammates can't work here: their AI can't ask you first."));
}

#[test]
fn pick_another_ai_opens_the_brain_tab() {
    let brain = |rt: &Runtime<State>, id: &str| {
        let s = &rt.state;
        let open = s.crew_ui.about && s.crew_ui.about_tab == crate::crew::about_state::AboutTab::Brain;
        open && s.crew.crew_page == CrewPage::Member { id: id.into() }
    };
    let mut rt = runtime_with(live(crew::group_about_asks_scene), DESKTOP);
    tap_settled(&mut rt, "crew-group-cannot-ask-pick");
    assert!(brain(&rt, "raka"));

    // More than one: a list of names first.
    let mut s = live(crew::group_about_scene);
    let asks = json!({"groups": {"shop-team": {"nina": {"level": "first"}, "raka": {"level": "first"}}}});
    s.crew.asks = model::crew_asks::AsksView::read(Some(&asks));
    let mut rt = runtime_with(s, DESKTOP);
    tap_settled(&mut rt, "crew-group-unsure-pick");
    assert!(page(&rt.state).is_some(), "it asks for whom");
    tap_settled(&mut rt, "crew-group-unsure-ai-item1");
    assert!(brain(&rt, "bima"));
}

#[test]
fn the_new_group_form_says_for_whom_ask_me_first_does_not_hold() {
    let form = |asks: Value, brains: [Value; 2]| {
        let mut s = filled();
        let [raka, mia] = brains;
        for (id, brain) in [("raka", raka), ("mia", mia), ("bima", json!({"agentId": "opencode"}))] {
            s.crew.members.iter_mut().find(|m| m.id == id).expect("a member").rest.insert("brain".into(), brain);
        }
        s.crew.asks = model::crew_asks::AsksView::read(Some(&asks));
        runtime_with(s, DESKTOP)
    };
    let agents = json!({
        "opencode": {"level": "never"}, "kilo": {"level": "first", "mode": "ask", "readOnly": true},
        "cursor": {"level": "some", "mode": "ask"}, "codex-acp": {"level": "first", "mode": "read-only"},
    });
    let host = json!({"agents": agents, "groups": {}});
    let blocked = || [json!({"agentId": "opencode"}), json!({"agentId": "kilo"})];
    let mut rt = form(host.clone(), blocked());
    assert!(tells(&rt, "Raka can't work here:") && tells(&rt, "Mia only answers here:"));
    assert!(present(&rt, "crew-group-new-pick-ai") && !present(&rt, "crew-group-cannot-ask-pick"), "nothing here leaves the form");
    assert!(!tells(&rt, "Bima can't"), "nobody picked him");
    assert!(!present(&rt, "crew-group-asks-older"));
    tap(&mut rt, "crew-group-new-acts-allow");
    assert!(!tells(&rt, "Raka can't") && !tells(&rt, "Mia only answers"));
    let rt = form(host.clone(), [json!({"agentId": "cursor"}), json!({"agentId": "codex-acp", "mode": "plan"})]);
    assert!(says(&rt, "Raka and Mia work with an AI that may act without asking."));
    let rt = form(host, [json!({"agentId": "codex-acp"}), json!({"agentId": "codex-acp", "mode": "agent"})]);
    assert!(!present(&rt, "crew-group-unsure"), "both ask in a group");
    let mut older = form(json!(null), blocked());
    assert!(tells(&older, OLDER) && present(&older, "crew-how-to-update"));
    tap(&mut older, "crew-group-new-acts-allow");
    assert!(!present(&older, "crew-group-asks-older"));
}

#[test]
fn a_host_that_makes_no_group_ask_does_not_read_as_if_it_did() {
    let mut s = about();
    for asks in [json!(null), json!({"members": {}, "agents": {}})] {
        let mut delta = view(&s, &json!([shop(json!({}))]));
        delta["asks"] = asks;
        s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: String::new(), delta });
        assert!(s.crew.asks.as_ref().is_none_or(|asks| !asks.holds_groups()));
    }
    let rt = runtime_with(s, DESKTOP);
    assert!(present(&rt, "crew-group-asks-older") && present(&rt, "crew-how-to-update") && tells(&rt, OLDER));
    assert!(!present(&rt, "crew-group-asks-why"), "the one line says it all");
}

#[test]
fn a_view_only_device_reads_everything_and_changes_nothing() {
    let mut s = about();
    s.device_trust.list.current_device_access = Some(DeviceAccess::ViewOnly);
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Nina") && says(&rt, "This device can't change groups."));
    for key in [
        "crew-group-new",
        "crew-group-rename",
        "crew-group-add-someone",
        "crew-group-answers-pick",
        "crew-group-hops-pick",
        "crew-group-acts-allow",
        "crew-group-brief",
        "crew-group-archive",
        "crew-group-delete",
    ] {
        assert!(disabled(&rt, key), "{key}");
    }
}

#[test]
fn a_group_needs_two_teammates_to_start() {
    let mut s = live(crew::group_empty_rail_scene);
    s.crew.members.truncate(1);
    assert_eq!(s.new_group_blocked().as_deref(), Some("A group needs at least 2 teammates."));
    s.new_group();
    assert!(s.crew_ui.groups.draft.is_none());
    s.crew.read_only = true;
    s.crew.read_only_reason = Some("From a newer Troupe.".into());
    assert_eq!(s.new_group_blocked().as_deref(), Some(model::crew::OUTDATED));
}

#[test]
fn a_change_another_device_was_quicker_than_goes_out_over_the_newer_group() {
    let mut s = about();
    frame(&mut s, &json!([shop(json!({"revision": 4}))]));
    s.change_group("shop-team", Change::JustDoIt(true));
    assert_eq!(calls(&s, UPSERT)[0].1["baseRevision"], 4);
    let toasts = s.toasts.visible().len();
    answer(&mut s, UPSERT, Err(("REVISION_CONFLICT", "the group changed")));
    assert_eq!(calls(&s, UPSERT).len(), 1, "it waits for the group as it is now");
    assert!(s.open_group().is_some_and(|g| g.just_do_it()), "the change stays on screen");
    frame(&mut s, &json!([shop(json!({"revision": 5, "name": "Front shop"}))]));
    let sent = calls(&s, UPSERT);
    assert_eq!(sent.len(), 2);
    assert_eq!((&sent[1].1["baseRevision"], &sent[1].1["group"]["name"]), (&json!(5), &json!("Front shop")));
    assert_eq!(s.toasts.visible().len(), toasts, "nothing went wrong");
}

#[test]
fn a_host_without_revisions_is_sent_none() {
    let mut s = about();
    s.change_group("shop-team", Change::JustDoIt(true));
    assert!(calls(&s, UPSERT)[0].1.get("baseRevision").is_none());
}

#[test]
fn a_brief_someone_else_changed_first_is_not_written_over_unseen() {
    let mut s = about();
    frame(&mut s, &json!([shop(json!({"revision": 4}))]));
    *s.group_brief_edit("shop-team") = TextEdit::new("We never roast.");
    let mut rt = runtime_with(s, DESKTOP);
    tap(&mut rt, "crew-group-brief-save");
    update(&mut rt, |s| {
        answer(s, UPSERT, Err(("REVISION_CONFLICT", "the group changed")));
        frame(s, &json!([shop(json!({"revision": 5, "brief": "We roast on Sunday."}))]));
    });
    assert_eq!(calls(&rt.state, UPSERT).len(), 1, "the words of the other device were not seen yet");
    assert!(present(&rt, "crew-group-brief-changed"));
    tap(&mut rt, "crew-group-brief-save");
    let sent = calls(&rt.state, UPSERT);
    assert_eq!((&sent[1].1["baseRevision"], &sent[1].1["group"]["brief"]), (&json!(5), &json!("We never roast.")));
}

#[test]
fn a_brief_that_follows_the_host_keeps_the_keyboard() {
    let mut rt = runtime_with(about(), DESKTOP);
    tap(&mut rt, "crew-group-brief");
    update(&mut rt, |s| frame(s, &json!([shop(json!({"brief": "We roast on Friday."}))])));
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    rt.frame(0.048);
    let brief = &rt.state.crew_ui.groups.brief("shop-team").expect("the brief").edit.text;
    assert!(brief.contains('x') && brief.replacen('x', "", 1) == "We roast on Friday.", "{brief}");
}

#[test]
fn letting_the_lead_go_names_the_groups_they_leave() {
    let mut s = about();
    frame(&mut s, &json!([shop(json!({})), shop(json!({"id": "month-end", "name": "Month-end", "lead": "bima"}))]));
    s.crew_ui.let_go = Some("nina".into());
    s.crew.open_page(CrewPage::Member { id: "nina".into() });
    s.open_crew_about("nina");
    let rt = runtime_with(s, DESKTOP);
    assert!(says(&rt, "Nina leaves Shop team. Nobody leads Shop team after that."));
    assert!(says(&rt, "Nina leaves Month-end."));
}

#[test]
fn a_phone_group_has_one_header_with_its_name() {
    let mut s = about();
    s.close_group_about();
    let mut rt = runtime_with(s, PHONE);
    assert!(present(&rt, "crew-group-head") && !present(&rt, "crew-phone-header"));
    assert!(!present(&rt, "crew-phone-tabs"), "a conversation takes the screen");
    assert!(!says(&rt, "4 teammates · Nina leads"), "a phone's header has the name alone");
    tap(&mut rt, "crew-group-about");
    assert!(present(&rt, "crew-group-about-bar") && !present(&rt, "crew-phone-tabs"));
    tap(&mut rt, "crew-group-about-back");
    tap(&mut rt, "crew-group-back");
    assert!(rt.state.in_crew());
    assert_eq!(rt.state.crew.crew_page, CrewPage::Today);
}

#[test]
fn a_phone_makes_a_group_in_a_sheet() {
    let mut s = filled();
    s.close_new_group();
    let mut rt = runtime_with(s, PHONE);
    tap_settled(&mut rt, "crew-phone-tab-Crew");
    tap_settled(&mut rt, "crew-group-new");
    assert!(present(&rt, "crew-group-form-sheet") && present(&rt, "crew-people"));
    tap(&mut rt, "crew-group-pick-raka");
    assert_eq!(rt.state.crew_ui.groups.draft.as_ref().expect("the form").picked, ["raka"]);
}
