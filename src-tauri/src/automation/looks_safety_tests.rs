//! What a person must be able to trust: Quiet always holds, an idea shows all
//! that Start sends, and what was sent stays what is shown.

use rusqlite::Connection;

use super::initiative::{
    Answer, Draft, IdeaState, Level, SettingsChange, StartOutcome, IDEA_LIFETIME_MS,
};
use super::looks_tests::{ana, change, closed, draft, host_with, source, vip, Host, MINUTE, T0};
use super::model::RunStatus;
use super::store::AutomationStore;
use super::test_support::suggesting;

fn host() -> Host {
    host_with(AutomationStore::open_in_memory().unwrap())
}

#[tokio::test]
async fn rows_that_cannot_be_read_keep_nobody_from_going_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("automations.sqlite");
    let host = host_with(AutomationStore::open(&path).unwrap());
    let broken = host.looking(&ana()).await;
    let look = host.look(&ana()).await;
    host.think(&ana(), &broken, vec![draft("one", "a"), draft("two", "a")]);
    let ideas = host.ideas(&ana());
    // As a newer build may have left them.
    let db = Connection::open(&path).unwrap();
    db.execute(
        "UPDATE automation SET trigger_json = '{\"kind\":\"later\"}' WHERE id = ?1",
        [broken.id.as_str()],
    )
    .unwrap();
    db.execute(
        "UPDATE crew_idea SET idea_json = '{}' WHERE id = ?1",
        [&ideas[0].id],
    )
    .unwrap();

    let view = host.service.member_initiative(&ana(), None).unwrap();
    assert_eq!(view.looks.len(), 1);
    assert_eq!(view.looks[0].id, look.id);
    let shown = host.service.member_ideas(&ana()).unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].id, ideas[1].id);

    let quiet = SettingsChange {
        level: Some(Level::Quiet),
        ..SettingsChange::default()
    };
    host.service.set_initiative(&ana(), 1, quiet).unwrap();
    let stored = host.store().initiative(&ana()).unwrap();
    assert_eq!((stored.revision, stored.settings.level), (2, Level::Quiet));
    let stopped = host.store().look_ids(&ana()).unwrap();
    assert!(stopped.contains(&broken.id), "its run is stopped too");
    let kept: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM automation WHERE id = ?1 AND deleted_at IS NULL",
            [broken.id.as_str()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 1, "nothing is deleted");

    // Settings nobody can read let nobody look, and a person can set them.
    host.service
        .set_initiative(&ana(), 2, suggesting())
        .unwrap();
    db.execute(
        "UPDATE crew_initiative SET settings_json = '{\"level\":\"later\"}'",
        [],
    )
    .unwrap();
    let stored = host.store().initiative(&ana()).unwrap();
    assert_eq!((stored.revision, stored.settings.level), (3, Level::Quiet));
    host.service
        .set_initiative(&ana(), 3, suggesting())
        .unwrap();
    let stored = host.store().initiative(&ana()).unwrap();
    assert_eq!(stored.settings.level, Level::Suggest);
}

#[tokio::test]
async fn nothing_is_kept_of_a_look_that_changed_while_it_thought() {
    for (enabled, source) in [(Some(false), source()), (None, vip())] {
        let host = host();
        let look = host.looking(&ana()).await;
        let run = host.run_of(&look);
        host.service
            .save_look(&ana(), change(&look), enabled, source)
            .await
            .unwrap();
        let kept = host
            .store()
            .finish_look(&ana(), &look.id, &run, vec![draft("one", "a")], T0)
            .unwrap();
        assert_eq!(kept, 0);
        let run = host.store().get_run(&run).unwrap().unwrap();
        assert_eq!(run.status, RunStatus::Cancelled);
        assert!(host.ideas(&ana()).is_empty());
    }
}

#[test]
fn an_idea_with_something_a_person_cannot_see_is_dropped() {
    for hidden in [
        "Pay\u{200b} Sam",
        "Pay\u{202e} Sam",
        "Pay\u{2066} Sam",
        "Pay\u{ad} Sam",
        "Pay\u{fe0f} Sam",
        "Pay\u{e0100} Sam",
        "Pay\u{200d}Sam",
        "Pay\u{200c}Sam",
        "Pay\u{e0041}\u{e0042} Sam",
        // A flag no country has.
        "\u{1f3f4}\u{e0061}\u{e0062}\u{e007f} Sam",
    ] {
        let fields = |title: &str, text: &str, why: &str, topic: &str| Draft {
            title: title.to_string(),
            text: text.to_string(),
            why: why.to_string(),
            topic: topic.to_string(),
        };
        for idea in [
            fields(hidden, "text", "why", "topic"),
            fields("title", hidden, "why", "topic"),
            fields("title", "text", hidden, "topic"),
            fields("title", "text", "why", hidden),
        ] {
            assert!(idea.clone().checked().is_none(), "{idea:?}");
        }
    }
    for shown in [
        "Thank Sam \u{2764}\u{fe0f}",
        "Well done \u{1f44d}\u{1f3fd}",
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} photos",
        "\u{1f3c3}\u{1f3fd}\u{200d}\u{2640}\u{fe0f} club",
        "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308} parade",
        "Step 1\u{fe0f}\u{20e3}",
        "Trip to \u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
        "\u{0645}\u{06cc}\u{200c}\u{062e}\u{0648}\u{0627}\u{0647}\u{0645}",
        "\u{0915}\u{094d}\u{200d}\u{0937}",
        "\u{65e5}\u{672c}\u{8a9e}",
        "Caf\u{e9} \u{2192} \"Ana\" \u{2013} 5 \u{20ac}",
    ] {
        let idea = draft(shown, "mail").checked();
        assert_eq!(idea.map(|idea| idea.title).as_deref(), Some(shown));
    }
}

#[tokio::test]
async fn an_answer_is_not_taken_back_once_the_idea_is_too_old() {
    let host = host();
    let idea = host.idea().await;
    let dismissed_at = T0 + IDEA_LIFETIME_MS - MINUTE;
    host.te.clock.set(dismissed_at);
    host.service.answer_idea(&idea.id, Answer::Dismiss).unwrap();
    host.te.clock.set(T0 + IDEA_LIFETIME_MS);
    let restored = host.service.answer_idea(&idea.id, Answer::Restore);
    assert_eq!(closed(restored), IdeaState::Dismissed);
}

#[tokio::test]
async fn a_turn_that_ran_before_shows_the_text_it_ran_with() {
    let text = |text: &str| Some(text.to_string());
    let chat = "chat-ana".to_string();
    for (outcome, shown) in [
        (StartOutcome::Found(chat.clone()), "in Dutch"),
        (StartOutcome::Sent(chat), "in French"),
    ] {
        let host = host();
        let idea = host.idea().await;
        let service = &host.service;
        service.claim_idea(&idea.id, text("in Dutch")).unwrap();
        let waits = service.end_start(&idea.id, StartOutcome::Unknown).unwrap();
        assert_eq!(waits.state, IdeaState::New);
        // Another start that did not get through changes nothing about it.
        service.claim_idea(&idea.id, text("in German")).unwrap();
        service.end_start(&idea.id, StartOutcome::NotSent).unwrap();
        service.claim_idea(&idea.id, text("in French")).unwrap();
        let started = service.end_start(&idea.id, outcome).unwrap();
        assert_eq!(started.state, IdeaState::Started);
        assert_eq!(started.body.text, shown);
        assert_eq!(started.body.maybe_sent, None);
    }
}
