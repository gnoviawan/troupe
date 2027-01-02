use client::ws::Output;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer_accounts_tests::calls;
use crate::tests::{present, runtime_at, tap};

/// The Accounts page with this answer to its token read; `None` leaves it open.
fn page(answer: Option<Result<Value, ()>>, size: (f32, f32)) -> Runtime<State> {
    let mut rt = runtime_at(size);
    let draw = |rt: &mut Runtime<State>| {
        rt.frame(0.016);
        rt.frame(0.4);
    };
    rt.update_if(|s, _| {
        s.open_settings(Some(crate::settings_accounts::PAGE));
        true
    });
    draw(&mut rt);
    let (call, asked) = calls(&rt.state, WsRequestType::ListTokenUsage).pop().expect("the page asks");
    assert_eq!(asked["days"], 84);
    assert_eq!(asked["utcOffsetMinutes"], chrono::Local::now().offset().local_minus_utc() / 60);
    if let Some(answer) = answer {
        let error = || troupe_protocol::ws::WsError { code: "INTERNAL".into(), message: "x".into(), details: None };
        rt.update_if(|s, _| {
            s.apply(Output::Reply { call, result: answer.clone().map(Some).map_err(|()| error()) });
            true
        });
        draw(&mut rt);
    }
    rt
}

fn day(ago: i64) -> String {
    (chrono::Local::now().date_naive() - chrono::TimeDelta::days(ago)).to_string()
}

fn history(models: usize) -> Value {
    let mut rows: Vec<Value> = (0..models)
        .map(|i| json!({ "day": day(0), "agent": "claude", "model": format!("model-{i}"), "input": 1_000, "cacheRead": 0, "cacheWrite": 0, "output": 0 }))
        .collect();
    rows.push(json!({ "day": day(3), "agent": "codex", "model": "gpt", "input": 500_000, "cacheRead": 1_000_000, "cacheWrite": 0, "output": 500_000 }));
    rows.push(json!({ "day": day(20), "agent": "codex", "model": "gpt", "input": 0, "cacheRead": 0, "cacheWrite": 0, "output": 1_000_000 }));
    json!({ "since": day(89), "until": day(0), "rows": rows, "unreadFiles": 2, "checkedAt": 1 })
}

fn words(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

/// The page's first draw at `range`.
fn pick_range(rt: &mut Runtime<State>, range: usize) {
    rt.update_if(|s, _| {
        s.accounts_ui.token_use.range = range;
        s.accounts_ui.token_use.picked = None;
        true
    });
    rt.frame(rt.state.now + 1.0);
}

#[test]
fn the_figure_and_the_models_answer_for_the_same_days() {
    let mut rt = page(Some(Ok(history(6))), (1280.0, 2400.0));
    assert_eq!(words(&rt, "token-total").as_deref(), Some("3M"), "a month first");
    assert_eq!(words(&rt, "token-when").as_deref(), Some("tokens in the last 30 days"));
    assert_eq!(words(&rt, "token-note").as_deref(), Some("Some chat files could not be read, so the count is low."));
    let model = |rt: &Runtime<State>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label).unwrap_or_else(|| panic!("no {key}"));
    assert_eq!(model(&rt, "token-model-codex-gpt"), "gpt, Codex: 3M tokens");

    tap(&mut rt, "token-bar-0");
    assert_eq!(words(&rt, "token-total").as_deref(), Some("6K"));
    assert_eq!(words(&rt, "token-when").as_deref(), Some("tokens today"));
    assert_eq!(model(&rt, "token-model-codex-gpt"), "gpt, Codex: 0 tokens", "its row stays, with the picked day's number");
    assert_eq!(model(&rt, "token-model-claude-model-0"), "model-0, Claude Code: 1K tokens");
    tap(&mut rt, "token-bar-0");
    assert_eq!(words(&rt, "token-total").as_deref(), Some("3M"), "a second press shows the period again");

    // The same by steps, for a keyboard and a finger.
    tap(&mut rt, "token-earlier");
    assert_eq!(words(&rt, "token-when").as_deref(), Some("tokens today"));
    for _ in 0..3 {
        tap(&mut rt, "token-earlier");
    }
    assert_eq!(words(&rt, "token-total").as_deref(), Some("2M"), "three days back");
    for _ in 0..4 {
        tap(&mut rt, "token-later");
    }
    assert_eq!(words(&rt, "token-when").as_deref(), Some("tokens in the last 30 days"));

    assert!(!present(&rt, "token-model-claude-model-5"));
    tap(&mut rt, "token-models");
    assert!(present(&rt, "token-model-claude-model-5"));

    pick_range(&mut rt, 0);
    assert_eq!(words(&rt, "token-total").as_deref(), Some("2M"));
    assert_eq!(words(&rt, "token-parts").as_deref(), Some("506K input · 500K output · 1M cached"));
    pick_range(&mut rt, 2);
    assert!(present(&rt, "token-bar-11") && !present(&rt, "token-bar-12"), "a bar a week");
    assert_eq!(calls(&rt.state, WsRequestType::ListTokenUsage).len(), 1, "a range is a slice of the one read");
}

#[test]
fn reading_empty_and_failed_each_say_what_they_are() {
    assert!(present(&page(None, (1280.0, 2400.0)), "token-loading"));
    let empty = page(Some(Ok(json!({ "since": day(83), "until": day(0), "rows": [], "unreadFiles": 1, "checkedAt": 1 }))), (1280.0, 2400.0));
    assert!(present(&empty, "token-note"), "an empty count says it is incomplete too");
    assert!(present(&empty, "token-empty") && !present(&empty, "token-chart"));

    let mut failed = page(Some(Err(())), (1280.0, 2400.0));
    assert!(present(&failed, "token-failed"));
    tap(&mut failed, "token-retry");
    assert_eq!(calls(&failed.state, WsRequestType::ListTokenUsage).len(), 2);
}

#[test]
fn a_phone_has_every_range_and_finger_sized_parts() {
    let mut rt = page(Some(Ok(history(2))), (390.0, 844.0));
    rt.set_touch_controls(true);
    pick_range(&mut rt, 2);
    let rect = |rt: &Runtime<State>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("no {key}"));
    let ranges = rect(&rt, "token-range");
    assert!(ranges[0] >= 0.0 && ranges[0] + ranges[2] <= 390.0 && ranges[3] >= 44.0, "{ranges:?}");
    assert!(rect(&rt, "token-model-codex-gpt")[3] >= 44.0);
    for step in ["token-earlier", "token-later"] {
        let r = rect(&rt, step);
        assert!(r[2] >= 44.0 && r[3] >= 44.0 && r[0] + r[2] <= 390.0, "{step}: {r:?}");
    }
    let (bar, card) = (rect(&rt, "token-bar-0"), rect(&rt, "token-card"));
    assert!(bar[2] >= 20.0 && bar[3] >= 44.0, "a week is wide enough to press: {bar:?}");
    assert!(bar[0] + bar[2] <= card[0] + card[2], "{bar:?} in {card:?}");
    let help = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|w| w.starts_with("Counted from"))).expect("the description").rect;
    assert!(help[0] + help[2] <= 390.0, "it wraps inside the page: {help:?}");
}

/// Not a check: renders the usage surfaces to `usage-*.png` in the temp dir, for the PR.
/// `cargo test -p troupe-app usage_surfaces_png -- --ignored`
#[test]
#[ignore]
fn usage_surfaces_png() {
    fn save(rt: &mut Runtime<State>, key: &str, name: &str) {
        rt.frame(rt.state.now + 2.0);
        rt.frame(rt.state.now + 4.0);
        let px = rt.capture_subtree_pixels(key).unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("usage-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    let busy = || {
        let rows: Vec<Value> = (0..90i64)
            .flat_map(|ago| {
                let n = if ago % 7 > 4 { 0 } else { 40_000 + (ago * 7_919 % 53) * 9_000 };
                let row = |agent: &str, model: &str, n: i64| json!({ "day": day(ago), "agent": agent, "model": model, "input": n / 8, "cacheRead": n * 6, "cacheWrite": n / 2, "output": n / 5 });
                [row("claude", "claude-opus-5-6", n), row("codex", "gpt-5.5-codex", n / 3), row("claude", "claude-haiku-5-5", n / 40)]
            })
            .filter(|r| r["cacheRead"] != 0)
            .collect();
        json!({ "since": day(89), "until": day(0), "rows": rows, "unreadFiles": 0, "checkedAt": 1 })
    };
    let iso = |hours: i64| (chrono::Utc::now() + chrono::TimeDelta::hours(hours)).to_rfc3339();
    let accounts = |rt: &mut Runtime<State>| {
        use model::settings::accounts::Provider;
        let claude = json!({ "accountId": "personal", "status": "ok", "subscriptionType": "max", "checkedAt": crate::ids::now_ms(), "windows": [
            { "kind": "session", "percent": 62.0, "resetsAt": iso(3) }, { "kind": "weekly_all", "percent": 31.0, "resetsAt": iso(80) }] });
        let codex = json!({ "accountId": "a", "status": "ok", "planType": "plus", "checkedAt": crate::ids::now_ms(), "windows": [
            { "kind": "session", "percent": 84.0, "resetsAt": iso(2), "windowDurationMins": 300 }, { "kind": "weekly", "percent": 22.0, "resetsAt": iso(60), "windowDurationMins": 10_080 }] });
        let failed = json!({ "accountId": "b", "status": "error", "checkedAt": crate::ids::now_ms(), "message": "Codex usage timed out", "windows": [] });
        let list = |rows: Value| json!({ "accounts": rows, "defaultAccountId": "personal", "projectAccounts": {}, "chatAccounts": {}, "autoSwitch": false });
        rt.update_if(|s, _| {
            for (p, rows, usage) in [
                (Provider::Claude, json!([{ "id": "personal", "name": "Personal", "builtin": true, "signedIn": true }]), vec![("personal", claude.clone())]),
                (Provider::Codex, json!([{ "id": "a", "name": "Personal", "builtin": true, "signedIn": true }, { "id": "b", "name": "Work", "builtin": false, "signedIn": true }]), vec![("a", codex.clone()), ("b", failed.clone())]),
            ] {
                let g = s.account_group_mut(p);
                (g.loading, g.refreshing) = (false, false);
                g.snapshot = Some(list(rows));
                g.usage = usage.into_iter().map(|(id, u)| (id.to_owned(), u)).collect();
            }
            true
        });
    };
    for (name, size) in [("desktop", (1280.0, 2400.0)), ("phone", (390.0, 2400.0)), ("light", (1280.0, 2400.0))] {
        let mut rt = page(Some(Ok(busy())), size);
        if name == "light" {
            rt.update_if(|s, _| {
                s.apply_theme("termul-light");
                true
            });
        }
        accounts(&mut rt);
        rt.set_touch_controls(name == "phone");
        save(&mut rt, "claude-accounts", &format!("{name}-claude"));
        save(&mut rt, "codex-accounts", &format!("{name}-codex"));
        for (i, range) in ["week", "month", "quarter"].into_iter().enumerate() {
            rt.update_if(|s, _| {
                s.accounts_ui.token_use.range = i;
                s.accounts_ui.token_use.picked = (i == 1).then_some(9);
                true
            });
            save(&mut rt, "token-use", &format!("{name}-tokens-{range}"));
        }
        for (state, answer) in [("loading", None), ("failed", Some(Err(()))), ("empty", Some(Ok(json!({ "since": day(83), "until": day(0), "rows": [], "unreadFiles": 0, "checkedAt": 1 }))))] {
            let mut rt = page(answer, size);
            rt.set_touch_controls(name == "phone");
            save(&mut rt, "token-use", &format!("{name}-tokens-{state}"));
        }
    }
}

#[test]
fn a_pi_row_shows_under_pi() {
    let rows = json!([{ "day": day(0), "agent": "pi", "model": "kimi", "input": 2_000, "cacheRead": 0, "cacheWrite": 0, "output": 0 }]);
    let rt = page(Some(Ok(json!({ "since": day(83), "until": day(0), "rows": rows, "unreadFiles": 0, "checkedAt": 1 }))), (1280.0, 2400.0));
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("token-model-pi-kimi")).expect("the Pi row");
    assert_eq!(row.label.as_deref(), Some("kimi, Pi: 2K tokens"));
    assert_eq!(super::agent_data(super::Agent::Pi).template_id.as_deref(), Some("pi-acp"));
}
