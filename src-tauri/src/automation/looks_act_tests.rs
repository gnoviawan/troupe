//! When a member may start one of its own ideas, and when it falls back to
//! suggesting.

use super::initiative::{
    is_begun_alone, Answer, Idea, IdeaState, Level, SettingsChange, StartOutcome,
};
use super::looks::DroppedBack;
use super::looks_tests::{ana, draft, host_with, Host, MINUTE, T0};
use super::store::{AutomationStore, IdeaRefusal};
use super::test_support::suggesting;

const DAY: i64 = 24 * 60 * MINUTE;

fn level(level: Level) -> SettingsChange {
    SettingsChange {
        level: Some(level),
        ..suggesting()
    }
}

/// A member that may act, with three ideas of one look, oldest first.
async fn acting() -> (Host, Vec<String>) {
    let host = host_with(AutomationStore::open_in_memory().unwrap());
    let look = host.look(&ana()).await;
    set(&host, level(Level::Act));
    let drafts = ["one", "two", "three"].map(|title| draft(title, "mail"));
    assert_eq!(host.think(&ana(), &look, drafts.into()).len(), 3);
    let mut ideas: Vec<String> = host.ideas(&ana()).into_iter().map(|idea| idea.id).collect();
    ideas.reverse();
    (host, ideas)
}

fn set(host: &Host, change: SettingsChange) {
    let revision = host.store().initiative(&ana()).unwrap().revision;
    host.service
        .set_initiative(&ana(), revision, change)
        .unwrap();
}

fn idea(host: &Host, id: &str) -> Idea {
    host.store().idea(id).unwrap().unwrap()
}

/// Whether the member took the idea.
fn takes(host: &Host, id: &str) -> bool {
    host.service.claim_act(id).unwrap().is_some()
}

fn end(host: &Host, id: &str, outcome: StartOutcome) -> Idea {
    host.service.end_start(id, outcome).unwrap()
}

fn sent() -> StartOutcome {
    StartOutcome::Sent("chat-ana".to_string())
}

/// Whether the clients see `id` as started by the member.
fn shown_as_its_own(host: &Host, id: &str) -> bool {
    let ideas = host.service.member_ideas(&ana()).unwrap();
    ideas.iter().find(|idea| idea.id == id).unwrap().by_member
}

#[tokio::test]
async fn only_a_member_that_may_act_starts_a_waiting_idea_and_one_at_a_time() {
    let (host, ideas) = acting().await;
    for below in [Level::Suggest, Level::Quiet] {
        set(&host, level(below));
        assert!(!takes(&host, &ideas[0]), "{below:?}");
        assert_eq!(idea(&host, &ideas[0]).state, IdeaState::New);
    }
    set(&host, level(Level::Act));
    let taken = host.service.claim_act(&ideas[0]).unwrap().unwrap();
    assert_eq!(taken.state, IdeaState::Starting);
    assert_eq!(taken.turn_id(), format!("idea-{}-self", ideas[0]));
    assert!(is_begun_alone(&taken.turn_id()));
    assert!(shown_as_its_own(&host, &ideas[0]));
    // It is being started, by the member or by a person.
    assert!(!takes(&host, &ideas[0]) && !takes(&host, &ideas[1]));
    let person = host.service.claim_idea(&ideas[0], None);
    assert!(matches!(
        person,
        Err(IdeaRefusal::Closed(IdeaState::Starting))
    ));
    assert_eq!(end(&host, &ideas[0], sent()).state, IdeaState::Started);
    assert!(shown_as_its_own(&host, &ideas[0]));

    host.service
        .answer_idea(&ideas[1], Answer::Dismiss)
        .unwrap();
    assert!(!takes(&host, &ideas[1]) && !takes(&host, &ideas[0]));
    host.service.claim_idea(&ideas[2], None).unwrap();
    assert!(!takes(&host, &ideas[2]));
    assert!(!is_begun_alone(&idea(&host, &ideas[2]).turn_id()));
    assert!(!shown_as_its_own(&host, &ideas[2]));
    assert!(matches!(
        host.service.claim_act("gone"),
        Err(IdeaRefusal::NotFound)
    ));
}

#[tokio::test]
async fn the_days_limit_counts_what_reached_the_chat() {
    let (host, ideas) = acting().await;
    let two = SettingsChange {
        max_acts_per_day: Some(2),
        ..SettingsChange::default()
    };
    set(&host, two);
    // One that never reached the chat takes nothing from the day.
    assert!(takes(&host, &ideas[2]));
    let back = end(&host, &ideas[2], StartOutcome::NotSent);
    assert_eq!((back.state, back.body.by_member), (IdeaState::New, false));
    for id in &ideas[..2] {
        assert!(takes(&host, id));
        end(&host, id, sent());
    }
    assert!(!takes(&host, &ideas[2]));
    host.te.clock.set(T0 + DAY);
    assert!(takes(&host, &ideas[2]), "a new day");
}

#[tokio::test]
async fn an_idea_too_old_to_start_is_not_taken() {
    let (host, ideas) = acting().await;
    host.te.clock.set(idea(&host, &ideas[0]).expires_at);
    assert!(!takes(&host, &ideas[0]));
}

#[tokio::test]
async fn a_start_a_person_repeats_is_the_persons() {
    let (host, ideas) = acting().await;
    let turn_of = |id: &str| idea(&host, id).turn_id();
    for (id, outcome, turn) in [
        (
            &ideas[0],
            StartOutcome::NotSent,
            format!("idea-{}", ideas[0]),
        ),
        // The next start has another turn id.
        (
            &ideas[1],
            StartOutcome::Stopped,
            format!("idea-{}-1", ideas[1]),
        ),
    ] {
        assert!(takes(&host, id));
        end(&host, id, outcome.clone());
        assert_eq!(turn_of(id), turn, "{outcome:?}");
        assert!(!shown_as_its_own(&host, id), "{outcome:?}");
    }

    // Nobody knows whether the turn runs, so its id stays, and the member does
    // not try again.
    let unsure = &ideas[2];
    assert!(takes(&host, unsure));
    end(&host, unsure, StartOutcome::Unknown);
    assert_eq!(idea(&host, unsure).state, IdeaState::New);
    assert!(!shown_as_its_own(&host, unsure));
    assert!(!takes(&host, unsure));
    let claimed = host.service.claim_idea(unsure, None).unwrap();
    assert_eq!(claimed.turn_id(), format!("idea-{unsure}-self"));
    // It did not run after all.
    let theirs = host.service.take_over_start(unsure).unwrap();
    assert_eq!(theirs.turn_id(), format!("idea-{unsure}"));
    assert_eq!(theirs.state, IdeaState::Starting);
    end(&host, unsure, sent());
    assert!(!shown_as_its_own(&host, unsure));
    let again = host.service.take_over_start(unsure);
    assert!(matches!(
        again,
        Err(IdeaRefusal::Closed(IdeaState::Started))
    ));
}

#[tokio::test]
async fn two_refusals_in_a_row_end_acting_until_a_person_sets_the_level() {
    let (host, _) = acting().await;
    let ended = |refused| host.service.act_ended(&ana(), refused).unwrap();
    let view = || host.service.member_initiative(&ana(), None).unwrap();
    ended(true);
    ended(false);
    ended(true);
    assert_eq!((view().level, view().dropped_back), (Level::Act, None));
    host.te.clock.set(T0 + MINUTE);
    let before = view().revision;
    ended(true);
    let dropped = Some(DroppedBack { at: T0 + MINUTE });
    assert_eq!(
        (view().level, view().dropped_back),
        (Level::Suggest, dropped)
    );
    // A form that was open since is stale.
    assert_eq!(view().revision, before + 1);

    // It only suggests now, so these say nothing.
    ended(true);
    ended(true);
    assert_eq!(view().revision, before + 1);
    let fewer = SettingsChange {
        max_looks_per_day: Some(3),
        ..SettingsChange::default()
    };
    set(&host, fewer);
    assert_eq!(view().dropped_back, dropped);
    set(&host, level(Level::Act));
    assert_eq!((view().level, view().dropped_back), (Level::Act, None));
    ended(true);
    assert_eq!(view().level, Level::Act, "it counts from the start again");
    // Saving the same level is not a new choice.
    set(&host, level(Level::Act));
    ended(true);
    assert_eq!(view().level, Level::Suggest);
}

/// The settings and the idea an older host left.
#[test]
fn schema_9_keeps_what_schema_8_held_and_counts_nothing_yet() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("automations.sqlite");
    let whose = ana();
    let member = whose.member.as_str();
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        for sql in &super::store::MIGRATIONS[..8] {
            db.execute_batch(sql).unwrap();
        }
        db.pragma_update(None, "user_version", 8).unwrap();
        let mut stored = super::initiative::Settings::default();
        level(Level::Suggest).apply(&mut stored);
        db.execute(
            "INSERT INTO crew_initiative (member_id, hire, revision, settings_json)
             VALUES (?1, ?2, 4, ?3)",
            rusqlite::params![member, whose.at, serde_json::to_string(&stored).unwrap()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO crew_idea (id, member_id, hire, look_id, run_id, topic, title_hash,
                 state, created_at, expires_at, idea_json)
             VALUES ('old', ?1, ?2, 'look', 'run', 'mail', 'hash', 'new', 1, 9, ?3)",
            rusqlite::params![
                member,
                whose.at,
                r#"{"title":"Answer Sam","text":"Draft it","why":"","source":"Mail"}"#
            ],
        )
        .unwrap();
    }
    let store = AutomationStore::open(&path).unwrap();
    let kept = store.initiative(&whose).unwrap();
    assert_eq!((kept.revision, kept.settings.level), (4, Level::Suggest));
    assert_eq!((kept.act_refusals, kept.dropped_back_at), (0, None));
    let old = store.idea("old").unwrap().unwrap();
    assert_eq!((old.state, old.body.by_member), (IdeaState::New, false));
    assert_eq!(old.body.title, "Answer Sam");
}
