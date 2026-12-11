//! An aborted cross-computer launch never loses its prompt, and its toast says what was kept.

use serde_json::json;

use crate::composer::Host;
use crate::launch_claim_tests::ready;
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
    s.composer.agents.clear();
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
    let kept = KeptPrompt { text: true, recovery: None };
    assert_eq!(
        expired_launch_message(&kept, true),
        "The chat launch timed out and was not started. Your prompt was kept, but its attached context was not; add it again."
    );
    let copied = KeptPrompt { text: false, recovery: Some("x".into()) };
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
