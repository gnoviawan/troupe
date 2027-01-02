use super::*;
use crate::acp::events::SessionModel;

const SOON: i64 = 1_800_000_000;
const LATER: i64 = SOON + 86_400;

fn window(kind: &str, scope: Option<&str>, percent: f64, at: i64) -> ClaudeUsageWindow {
    ClaudeUsageWindow {
        kind: kind.into(),
        group: None,
        scope: scope.map(str::to_string),
        percent,
        resets_at: Some(
            chrono::DateTime::from_timestamp(at, 0)
                .unwrap()
                .to_rfc3339(),
        ),
        severity: None,
    }
}

fn scoped(scope: &str, percent: f64, at: i64) -> ClaudeUsageWindow {
    window("weekly_scoped", Some(scope), percent, at)
}

fn usage(windows: Vec<ClaudeUsageWindow>) -> ClaudeAccountUsage {
    ClaudeAccountUsage {
        account_id: "a".into(),
        status: ClaudeUsageStatus::Ok,
        subscription_type: None,
        windows,
        checked_at: 0,
        message: None,
    }
}

fn limit(kind: Option<&str>, at: Option<i64>) -> ClaudeRateLimit {
    ClaudeRateLimit {
        status: "rejected".into(),
        resets_at: at,
        kind: kind.map(str::to_string),
        percent: None,
        overage_in_use: false,
    }
}

fn kept(model: &ChatModel) -> Vec<String> {
    let all = usage(vec![
        window("session", None, 1.0, SOON),
        scoped("Opus", 1.0, SOON),
        scoped("Sonnet only", 1.0, SOON),
        scoped("Fable", 1.0, SOON),
        scoped("Cowork", 1.0, SOON),
    ]);
    for_model(&[all], model)[0]
        .windows
        .iter()
        .filter_map(|w| w.scope.clone())
        .collect()
}

#[test]
fn windows_of_other_models_are_left_out_when_the_model_is_known() {
    assert_eq!(kept(&ChatModel::of("opus", "Opus 5.6")), ["Opus", "Cowork"]);
    assert_eq!(
        kept(&ChatModel::of("us.anthropic.claude-sonnet-4-5-v1:0", "")),
        ["Sonnet only", "Cowork"]
    );
    assert_eq!(
        kept(&ChatModel::of("x1", "Claude Fable 5.2")),
        ["Fable", "Cowork"]
    );
    assert_eq!(kept(&ChatModel::of("haiku", "Haiku")), ["Cowork"]);
    assert_eq!(
        kept(&ChatModel::of("opusplan", "Opus Plan Mode")),
        ["Opus", "Sonnet only", "Cowork"]
    );
    assert_eq!(
        kept(&ChatModel::of("default", "Default (recommended)")).len(),
        4
    );
    assert_eq!(kept(&ChatModel::default()).len(), 4);
}

#[test]
fn the_default_entry_names_its_model_in_the_description() {
    let behind = |description: Option<&str>| {
        ChatModel::behind_default(&SessionModelState {
            current_model_id: "default".into(),
            available_models: vec![SessionModel {
                model_id: "default".into(),
                name: "Default (recommended)".into(),
                description: description.map(str::to_string),
            }],
        })
    };
    let opus = ChatModel::of("opus", "");
    assert_eq!(behind(Some("Opus 5.6")), opus);
    assert_eq!(behind(Some("Opus 4.5 · Smarter than Sonnet")), opus);
    assert_eq!(behind(Some("claude-opus-5-6")), opus);
    assert_eq!(behind(Some("Use the default model")), ChatModel::default());
    assert_eq!(behind(None), ChatModel::default());
}

#[test]
fn the_wait_lasts_until_the_latest_exhausted_window() {
    let unknown = ChatModel::default();
    let five = limit(Some("five_hour"), Some(SOON));
    let both = usage(vec![
        window("session", None, 100.0, SOON),
        window("weekly_all", None, 100.0, LATER),
    ]);
    assert_eq!(
        blocking_reset(&five, Some(&both), &unknown),
        (Some(LATER), Some("seven_day".into()))
    );
    assert_eq!(
        blocking_reset(&limit(Some("five_hour"), None), Some(&both), &unknown),
        (Some(LATER), Some("five_hour".into()))
    );
    let own = (Some(SOON), Some("five_hour".to_string()));
    for other in [
        window("weekly_all", None, 99.0, LATER),
        window("weekly_all", None, 100.0, SOON - 600),
        window("weekly_all", None, 100.0, SOON + 1),
        // The limit's own reset stands for its window.
        window("session", None, 100.0, LATER),
        scoped("Opus", 100.0, LATER),
    ] {
        let read = usage(vec![other]);
        assert_eq!(
            blocking_reset(&five, Some(&read), &unknown),
            own,
            "{read:?}"
        );
    }
    assert_eq!(blocking_reset(&five, None, &unknown), own);
    assert_eq!(
        blocking_reset(&limit(Some("overage"), Some(SOON)), Some(&both), &unknown).0,
        Some(SOON)
    );
}

#[test]
fn the_chats_own_model_window_extends_the_wait() {
    let read = usage(vec![scoped("Opus", 100.0, LATER)]);
    assert_eq!(
        blocking_reset(
            &limit(Some("five_hour"), Some(SOON)),
            Some(&read),
            &ChatModel::of("opus", "")
        ),
        (Some(LATER), Some("seven_day_opus".into()))
    );
}

#[test]
fn without_any_exhausted_window_the_most_used_one_counts() {
    let read = usage(vec![window("session", None, 80.0, SOON)]);
    let none = limit(None, None);
    assert_eq!(
        blocking_reset(&none, Some(&read), &ChatModel::default()),
        (Some(SOON), None)
    );
    assert_eq!(
        blocking_reset(&none, None, &ChatModel::default()),
        (None, None)
    );
}

#[test]
fn a_handled_limit_belongs_to_its_turn_and_account() {
    let mut turns = TurnLimits::default();
    let handled = Handled {
        account_id: "a".into(),
        resets_at: Some(SOON),
        scheduled: None,
    };
    turns.note("s", handled.clone());
    assert_eq!(turns.handled("s", "a"), None, "no turn was seen");
    turns.started("s");
    turns.note("s", handled.clone());
    assert_eq!(turns.handled("s", "a"), Some(handled.clone()));
    assert_eq!(turns.handled("s", "b"), None);
    turns.started("s");
    assert_eq!(turns.handled("s", "a"), None);
    turns.note("s", handled);
    turns.forget("s");
    assert_eq!(turns.handled("s", "a"), None);
}
