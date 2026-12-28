//! A pick in the computer menu opens New chat on that computer, and the message goes along.

use model::remote_cache::LOCAL_HOST_ID;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;
use ui::composer::view::WorkspaceAct;
use ui::composer::{Attachment, Pill, field};

use crate::State;
use crate::composer::Host;
use crate::launch_claim_tests::calls;
use crate::settings_troupe_connect_launch_tests::{aimed_at_a_ready_computer, aimed_at_an_offline_computer, connected};
use crate::settings_troupe_connect_tests::{launcher_text, toast_titles};
use crate::tests::read_reply;

const CLOUD: &str = "host-remote-3";

/// This computer with `text` typed in the launcher of `project`, before any pick.
fn typed(mut s: State, project: &str, text: &str) -> State {
    s.troupe_connect.model.composer_target_host_id = None;
    s.draft_mut(&Host::Launcher(project.into())).edit.insert(text);
    s
}

fn pick(s: &mut State, project: &str, computer: &str) {
    s.launch_workspace_act(&Host::Launcher(project.into()), WorkspaceAct::Computer(Some(computer.into())));
}

/// Runs the ticks after a pick: the computer shows, its launcher of `project` draws and reads its
/// saved draft (`saved`), then the message can land.
fn arrive(s: &mut State, project: &str, saved: Option<&str>) {
    s.tick_parked(1.0);
    s.composer_move_tick();
    s.session.composer.attach.shown.replace(vec![Host::Launcher(project.into())]);
    s.composer_drafts_tick();
    let is_draft = |payload: &Value| payload["key"].as_str().is_some_and(|key| key.contains("last-launch-draft/"));
    let (read, _) = calls(s, WsRequestType::StoreRead).into_iter().rfind(|(_, payload)| is_draft(payload)).expect("a draft read");
    s.apply(read_reply(read, saved.map_or(Value::Null, |text| json!(text))));
    s.composer_move_tick();
}

fn launch(project: &str) -> crate::launch::Launch {
    crate::launch::Launch {
        project_id: project.into(),
        config_id: "claude".into(),
        cwd: "/w/alpha".into(),
        send: ui::composer::Send::Text { text: "ship it".into() },
        pane: None,
        spawn: Value::Null,
        worktree_progress: None,
        worktree: None,
        handoff: None,
        replaces: None,
        saved: None,
    }
}

fn here(s: &State) -> &State {
    &s.fleet.parked[LOCAL_HOST_ID]
}

#[test]
fn picking_a_computer_opens_new_chat_there_with_the_message() {
    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");

    pick(&mut s, "p-a", CLOUD);
    arrive(&mut s, "p-a", None);

    assert_eq!(s.host_switcher.active_host_id, CLOUD);
    assert!(s.session.workspace.tree().agent_launcher_pane_id.is_some(), "New chat is open");
    assert_eq!(launcher_text(&s, "p-a"), "ship it");
    assert_eq!(launcher_text(here(&s), "p-a"), "");
    assert!(calls(&s, WsRequestType::SpawnAgent).is_empty(), "nothing is sent");
}

#[test]
fn a_computer_that_signs_in_for_the_first_time_gets_the_message() {
    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");
    let there = &mut s.fleet.parked.get_mut(CLOUD).unwrap().session;
    let signed_in = there.remote_host.take();
    there.projects.store.is_loaded = false;

    pick(&mut s, "p-a", CLOUD);
    s.tick_parked(1.0);
    s.composer_move_tick();
    assert_eq!(launcher_text(here(&s), "p-a"), "ship it", "it waits where it was written");

    s.session.remote_host = signed_in;
    s.session.projects.store.is_loaded = true;
    arrive(&mut s, "p-a", None);
    assert_eq!(launcher_text(&s, "p-a"), "ship it");
}

#[test]
fn the_saved_copy_is_deleted_on_the_computer_the_message_left() {
    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");
    let launcher = Host::Launcher("p-a".into());
    s.session.status = client::link::Status::Live;
    let saved = s.session.composer.saved.by_host.entry(launcher).or_default();
    saved.key = Some(crate::composer_drafts::launch_draft_key("p-a"));
    saved.stored = Some("ship it".into());

    pick(&mut s, "p-a", CLOUD);
    arrive(&mut s, "p-a", None);
    assert!(calls(here(&s), WsRequestType::StoreDelete).is_empty());
    s.tick_parked(2.0);

    let deleted = calls(here(&s), WsRequestType::StoreDelete);
    assert_eq!(deleted.len(), 1);
    assert!(deleted[0].1["key"].as_str().unwrap().contains("last-launch-draft/p-a"));
}

#[test]
fn a_message_being_sent_does_not_go_along() {
    // The Send came first: its launcher keeps the text until the chat opens.
    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");
    s.session.composer.launching = Some(launch("p-a"));
    pick(&mut s, "p-a", CLOUD);
    arrive(&mut s, "p-a", None);
    assert_eq!(launcher_text(&s, "p-a"), "");
    assert_eq!(launcher_text(here(&s), "p-a"), "ship it");

    // The pick came first and its computer is not on screen yet.
    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");
    pick(&mut s, "p-a", CLOUD);
    s.note_explicit_send(&Host::Launcher("p-a".into()));
    s.tick_parked(1.0);
    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert_eq!(s.troupe_connect.draft_move, None);
}

#[test]
fn opening_another_project_there_keeps_the_message_where_it_was_written() {
    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");
    pick(&mut s, "p-a", CLOUD);
    s.tick_parked(1.0);
    s.composer_move_tick();

    s.select_project("p-b");
    s.composer_move_tick();

    assert_eq!(s.troupe_connect.draft_move, None);
    assert_eq!(launcher_text(here(&s), "p-a"), "ship it");
}

#[test]
fn a_browser_keeps_the_drafts_of_each_computer_apart() {
    let quick = Host::Launcher(crate::new_chat::QUICK.into());
    let mut s = connected(LOCAL_HOST_ID);
    s.host_switcher.is_desktop = false;
    let cloud = aimed_at_a_ready_computer().fleet.parked.remove(CLOUD).unwrap().session.remote_host.take();
    s.draft_mut(&quick).edit.insert("ship it");
    let saved = s.session.composer.saved.by_host.entry(quick.clone()).or_default();
    (saved.stored, saved.in_flight) = (Some("ship it".into()), true);
    let project = s.active_project().map(|p| p.name.clone());
    s.troupe_connect.draft_move = Some(super::DraftMove {
        to: CLOUD.into(),
        computer: LOCAL_HOST_ID.into(),
        from: "Laptop".into(),
        host: quick.clone(),
        project,
        arrived: false,
        launcher: None,
    });

    s.composer_drafts_go_to(CLOUD);
    s.session.remote_host = cloud;
    assert_eq!(launcher_text(&s, crate::new_chat::QUICK), "", "the other computer has its own quick chat draft");
    assert!(!s.session.composer.saved.by_host.contains_key(&quick), "which is still to be read");
    s.composer_move_tick();
    arrive(&mut s, "p-a", None);
    assert_eq!(launcher_text(&s, "p-a"), "ship it");

    s.composer_drafts_go_to(LOCAL_HOST_ID);
    assert_eq!(launcher_text(&s, crate::new_chat::QUICK), "", "it moved");
    let saved = &s.session.composer.saved.by_host[&quick];
    assert_eq!((saved.in_flight, saved.stored.clone()), (false, None), "so its saved copy goes too");
}

#[test]
fn a_message_goes_after_the_one_that_waits_on_the_other_computer() {
    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");

    pick(&mut s, "p-a", CLOUD);
    arrive(&mut s, "p-a", Some("not sent yet"));

    assert_eq!(launcher_text(&s, "p-a"), "not sent yet\n\nship it");
}

#[test]
fn the_same_project_opens_on_the_other_computer() {
    let mut s = typed(aimed_at_a_ready_computer(), "p-b", "ship it");

    pick(&mut s, "p-b", CLOUD);
    arrive(&mut s, "p-b", None);

    assert_eq!(s.active_project().map(|p| p.id.as_str()), Some("p-b"));
    assert_eq!(launcher_text(&s, "p-b"), "ship it");
}

#[test]
fn an_image_goes_along_and_a_file_of_this_computer_keeps_the_message_here() {
    let image = Attachment::Image { id: "i".into(), name: "a.png".into(), mime_type: "image/png".into(), base64: "AA==".into() };
    let file = Pill::File { display: "notes.md".into(), abs_path: "/w/alpha/notes.md".into() };
    let launcher = Host::Launcher("p-a".into());

    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");
    s.draft_mut(&launcher).attachments.push(image.clone());
    pick(&mut s, "p-a", CLOUD);
    arrive(&mut s, "p-a", None);
    assert_eq!(s.draft(&launcher).unwrap().attachments, vec![image]);

    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it ");
    field::insert_pill_at_caret(&mut s.draft_mut(&launcher).edit, &file);
    pick(&mut s, "p-a", CLOUD);
    arrive(&mut s, "p-a", None);
    assert_eq!(s.host_switcher.active_host_id, CLOUD, "the computer still opens");
    assert_eq!(launcher_text(&s, "p-a"), "");
    assert!(launcher_text(here(&s), "p-a").starts_with("ship it"));
    assert_eq!(toast_titles(&s), vec!["Your message stayed on This computer"]);
}

#[test]
fn a_computer_that_does_not_answer_leaves_the_message_where_it_was_written() {
    let mut s = typed(aimed_at_an_offline_computer(), "p-a", "ship it");

    pick(&mut s, "p-a", CLOUD);
    s.tick_parked(1.0);
    s.composer_move_tick();
    assert_eq!(launcher_text(here(&s), "p-a"), "ship it");

    // It comes up after the user went back: the message is not pulled away later.
    s.switch_host(LOCAL_HOST_ID);
    s.composer_move_tick();
    s.fleet.parked.get_mut(CLOUD).unwrap().session.status = client::link::Status::Live;
    s.switch_host(CLOUD);
    s.composer_move_tick();
    assert_eq!(s.troupe_connect.draft_move, None);
    assert_eq!(launcher_text(here(&s), "p-a"), "ship it");
}

#[test]
fn cancelling_the_approval_goes_back_to_the_message() {
    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");
    pick(&mut s, "p-a", CLOUD);
    s.tick_parked(1.0);
    s.apply(client::ws::Output::DeviceWaiting { approval_code: None });

    s.cancel_pending_device();
    s.composer_move_tick();

    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert_eq!(launcher_text(&s, "p-a"), "ship it");
    assert_eq!(s.troupe_connect.draft_move, None);
}

#[test]
fn opening_a_third_computer_instead_keeps_the_message_where_it_was_written() {
    let mut s = typed(aimed_at_an_offline_computer(), "p-a", "ship it");
    s.fleet.parked.insert("host-remote-4".into(), Box::new(connected("host-remote-4")));
    pick(&mut s, "p-a", CLOUD);

    s.troupe_connect.show_next = None;
    s.switch_host("host-remote-4");
    s.composer_move_tick();

    assert_eq!(s.troupe_connect.draft_move, None);
    assert_eq!(launcher_text(here(&s), "p-a"), "ship it");
}

#[test]
fn picking_the_computer_shown_changes_nothing() {
    let mut s = typed(aimed_at_a_ready_computer(), "p-a", "ship it");

    // It also calls off a pick that waits for its computer.
    pick(&mut s, "p-a", CLOUD);
    s.launch_workspace_act(&Host::Launcher("p-a".into()), WorkspaceAct::Computer(None));
    s.tick_parked(1.0);

    assert_eq!(s.troupe_connect.draft_move, None);
    assert_eq!(s.host_switcher.active_host_id, LOCAL_HOST_ID);
    assert_eq!(launcher_text(&s, "p-a"), "ship it");
}
