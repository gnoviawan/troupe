//! An aborted cross-computer launch never loses its prompt, and its toast says what was kept.

use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::composer::Host;
use crate::launch_claim_tests::{calls, ready};
use crate::new_chat::QUICK;
use crate::settings_troupe_connect_restore::{COPY_HINT, KeptPrompt, expired_launch_message};
use crate::settings_troupe_connect_tests::{arrived_with, intent_here, launcher_text, toast_titles};

#[test]
fn a_prompt_with_every_launcher_taken_stays_in_its_toast_with_copy_prompt() {
    let mut s = ready();
    s.now = 200.0;
    s.draft_mut(&Host::Launcher("p-a".into())).edit.insert("my own draft");
    s.draft_mut(&Host::Launcher(QUICK.into())).edit.insert("a quick note");
    arrived_with(&mut s, intent_here("ship the release notes", None, 120.0));
    s.troupe_connect_cross_host_tick(200.0);

    assert_eq!(launcher_text(&s, "p-a"), "my own draft");
    assert_eq!(launcher_text(&s, QUICK), "a quick note");
    assert_eq!(
        toast_titles(&s),
        vec![format!("The chat launch timed out and was not started. {COPY_HINT}")]
    );
    let toast = s.toasts.visible().first().cloned().expect("toast");
    assert_eq!(toast.description.as_deref(), Some("ship the release notes"), "the toast shows the prompt");
    assert_eq!(toast.action.as_deref(), Some("Copy prompt"));
    assert!(s.troupe_connect.pending_copy.is_none(), "nothing is copied before the press");

    s.run_copy_prompt_toast(toast.id);
    assert_eq!(
        s.troupe_connect.pending_copy.as_deref(),
        Some("ship the release notes"),
        "Copy prompt hands the prompt to the next tick's clipboard write"
    );
    assert!(!s.toasts.contains(toast.id));
}

#[test]
fn a_launch_aborted_for_no_agent_keeps_the_prompt_when_launchers_are_taken() {
    let mut s = ready();
    s.session.composer.agents.clear();
    s.draft_mut(&Host::Launcher("p-a".into())).edit.insert("my own draft");
    s.draft_mut(&Host::Launcher(QUICK.into())).edit.insert("a quick note");
    arrived_with(&mut s, intent_here("fix the build", None, 1.0e9));
    s.troupe_connect_cross_host_tick(10.0);
    assert_eq!(s.troupe_connect.recovery_toasts.values().cloned().collect::<Vec<_>>(), vec!["fix the build".to_owned()]);
    assert_eq!(
        toast_titles(&s),
        vec![format!("Configure an agent on this computer to start the chat. {COPY_HINT}")]
    );
}

#[test]
fn the_expired_launch_message_names_lost_context() {
    let kept = KeptPrompt { text: true, context: false, recovery: None };
    assert_eq!(
        expired_launch_message(&kept, true),
        "The chat launch timed out and was not started. Your prompt was kept, but its attached context was not; add it again."
    );
    let copied = KeptPrompt { text: false, context: false, recovery: Some("x".into()) };
    assert_eq!(
        expired_launch_message(&copied, true),
        format!("The chat launch timed out and was not started. {COPY_HINT} Its attached context could not be kept; add it again.")
    );
    assert_eq!(
        expired_launch_message(&KeptPrompt::default(), true),
        "The chat launch timed out and was not started. Its attached context could not be kept; add it again."
    );
    assert_eq!(
        expired_launch_message(&KeptPrompt::default(), false),
        "The chat launch timed out and was not started."
    );
}

#[test]
fn an_expired_launch_with_an_image_says_the_image_was_not_kept() {
    let mut s = ready();
    s.now = 200.0;
    let mut intent = intent_here("", None, 120.0);
    intent.send = ui::composer::Send::Blocks {
        wire: vec![
            json!({ "type": "text", "text": "describe this" }),
            json!({ "type": "image", "data": "AAAA", "mimeType": "image/png" }),
        ],
        display: None,
    };
    arrived_with(&mut s, intent);
    s.troupe_connect_cross_host_tick(200.0);
    assert_eq!(launcher_text(&s, "p-a"), "describe this");
    assert_eq!(
        toast_titles(&s),
        vec!["The chat launch timed out and was not started. Your prompt was kept, but its attached context was not; add it again.".to_owned()]
    );
}

fn image() -> ui::composer::Attachment {
    ui::composer::Attachment::Image {
        id: "img-1".into(),
        name: "shot.png".into(),
        mime_type: "image/png".into(),
        base64: "AAAA".into(),
    }
}

fn intent_with_image(text: &str, expires_at: f64) -> crate::settings_troupe_connect::CrossHostLaunchIntent {
    let mut intent = intent_here(text, None, expires_at);
    intent.send = ui::composer::Send::Blocks {
        wire: vec![json!({ "type": "image", "data": "AAAA", "mimeType": "image/png" })],
        display: None,
    };
    if !text.is_empty() {
        if let ui::composer::Send::Blocks { wire, .. } = &mut intent.send {
            wire.insert(0, json!({ "type": "text", "text": text }));
        }
    }
    intent.source = Some(crate::settings_troupe_connect::SourceDraft {
        computer: model::remote_cache::LOCAL_HOST_ID.into(),
        host: Host::Launcher("p-a".into()),
        edit: rune::TextEdit::new(text),
        attachments: vec![image()],
    });
    intent
}

#[test]
fn an_image_only_launch_that_fails_to_start_puts_the_image_back() {
    let mut s = ready();
    arrived_with(&mut s, intent_with_image("", 1.0e9));
    s.troupe_connect_cross_host_tick(10.0);
    assert!(s.session.composer.launching.is_some(), "the launch started");
    s.launch_ended();
    let draft = s.draft(&Host::Launcher("p-a".into())).expect("launcher draft");
    assert_eq!(draft.attachments, vec![image()]);
}

/// The desktop links a launcher's images by path for an agent that takes none.
#[test]
fn a_launch_from_another_computer_never_sends_the_draft_here() {
    let mut s = ready();
    s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.into();
    s.host_switcher.is_local_supervised = true;
    let launcher = Host::Launcher("p-a".into());
    s.draft_mut(&launcher).edit.insert("my own draft");
    s.draft_mut(&launcher).attachments = vec![image()];
    let mut intent = intent_with_image("describe this", 1.0e9);
    intent.source.as_mut().unwrap().computer = "host-b".into();
    arrived_with(&mut s, intent);

    s.troupe_connect_cross_host_tick(10.0);
    s.launch_spawned(Ok(Some(json!({ "agentId": "agent-1" }))));

    assert!(calls(&s, WsRequestType::CreateSession).is_empty(), "the agent takes no image, so no chat starts");
    let draft = s.draft(&launcher).expect("launcher draft");
    assert_eq!((draft.edit.text.as_str(), &draft.attachments), ("my own draft", &vec![image()]));
    assert_eq!(launcher_text(&s, QUICK), "describe this");
}

const LOST: &str = "Its attached context could not be kept; add it again.";

#[test]
fn a_switch_that_fails_says_which_part_of_the_prompt_found_no_composer() {
    for (text, toast) in [("", LOST.to_owned()), ("describe this", format!("{COPY_HINT} {LOST}"))] {
        let mut s = ready();
        for launcher in ["p-a", QUICK] {
            s.draft_mut(&Host::Launcher(launcher.into())).edit.insert("my own draft");
        }
        s.troupe_connect.cross_host_intent = Some(intent_with_image(text, 1.0e9));

        s.troupe_connect_abort_switch("the switch failed");

        assert_eq!(toast_titles(&s), [toast]);
    }
}

#[test]
fn an_expired_launch_keeps_its_text_and_its_image() {
    let mut s = ready();
    s.now = 200.0;
    arrived_with(&mut s, intent_with_image("describe this", 120.0));
    s.troupe_connect_cross_host_tick(200.0);
    let draft = s.draft(&Host::Launcher("p-a".into())).expect("launcher draft");
    assert_eq!(draft.edit.text, "describe this");
    assert_eq!(draft.attachments, vec![image()]);
    assert_eq!(
        toast_titles(&s),
        vec!["The chat launch timed out and was not started. Your prompt was kept.".to_owned()]
    );
}

#[test]
fn a_handed_over_launch_cancelled_by_another_switch_keeps_its_send() {
    let mut s = ready();
    arrived_with(&mut s, intent_with_image("ship the release notes", 1.0e9));
    s.troupe_connect_cross_host_tick(10.0);
    assert!(s.session.composer.launching.is_some());
    s.cancel_launch("host-switch");
    let draft = s.draft(&Host::Launcher(QUICK.into())).expect("quick launcher draft");
    assert_eq!(draft.edit.text, "ship the release notes");
    assert_eq!(draft.attachments, vec![image()]);
}

#[test]
fn a_cancelled_launch_says_which_part_of_its_prompt_found_no_composer() {
    for (text, toast) in [("", LOST.to_owned()), ("describe this", format!("{COPY_HINT} {LOST}"))] {
        let mut s = ready();
        s.draft_mut(&Host::Launcher(QUICK.into())).edit.insert("a quick note");
        arrived_with(&mut s, intent_with_image(text, 1.0e9));
        s.troupe_connect_cross_host_tick(10.0);
        assert!(s.session.composer.launching.is_some());

        s.cancel_launch("host-switch");

        assert_eq!(launcher_text(&s, QUICK), "a quick note");
        assert_eq!(toast_titles(&s), [toast]);
    }
}

#[test]
fn a_second_cross_computer_send_never_replaces_the_pending_one() {
    let mut s = ready();
    crate::settings_troupe_connect_tests::with_remote_fleet_target(&mut s);
    let pending = intent_here("first prompt", None, 1.0e9);
    s.troupe_connect.cross_host_intent = Some(pending.clone());
    let host = Host::Launcher("p-a".into());
    s.draft_mut(&host).edit.insert("second prompt");
    s.composer_send(&host);
    assert_eq!(s.troupe_connect.cross_host_intent, Some(pending), "the first Send stays on its way");
    assert_eq!(launcher_text(&s, "p-a"), "second prompt", "the new draft is untouched");
    assert_eq!(toast_titles(&s), vec![crate::settings_troupe_connect::HANDOFF_PENDING.to_owned()]);
}
