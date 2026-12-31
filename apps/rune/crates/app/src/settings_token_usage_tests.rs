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
    assert_eq!(asked["days"], 90);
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

#[test]
fn a_day_a_range_and_the_models_show_their_tokens() {
    let mut rt = page(Some(Ok(history(6))), (1280.0, 2400.0));
    assert_eq!(words(&rt, "token-total").as_deref(), Some("2M"));
    assert_eq!(words(&rt, "token-parts").as_deref(), Some("506K input · 500K output · 1M cached"));
    assert_eq!(words(&rt, "token-note").as_deref(), Some("2 chat files could not be read, so the count is low."));
    assert!(present(&rt, "token-day-6") && !present(&rt, "token-day-7"));

    tap(&mut rt, "token-day-0");
    assert_eq!(words(&rt, "token-total").as_deref(), Some("6K"));
    tap(&mut rt, "token-day-0");
    assert_eq!(words(&rt, "token-total").as_deref(), Some("2M"), "a second press shows the range again");

    assert!(present(&rt, "token-model-codex-gpt") && !present(&rt, "token-model-claude-model-5"));
    tap(&mut rt, "token-models");
    assert!(present(&rt, "token-model-claude-model-5"));

    rt.update_if(|s, _| {
        s.accounts_ui.token_use.range = 1;
        true
    });
    rt.frame(1.0);
    assert_eq!(words(&rt, "token-total").as_deref(), Some("3M"));
    assert_eq!(calls(&rt.state, WsRequestType::ListTokenUsage).len(), 1, "a range is a slice of the one read");
}

#[test]
fn reading_empty_and_failed_each_say_what_they_are() {
    assert!(present(&page(None, (1280.0, 2400.0)), "token-loading"));
    let empty = page(Some(Ok(json!({ "since": day(89), "until": day(0), "rows": [], "unreadFiles": 0, "checkedAt": 1 }))), (1280.0, 2400.0));
    assert!(present(&empty, "token-message") && !present(&empty, "token-chart"));

    let mut failed = page(Some(Err(())), (1280.0, 2400.0));
    tap(&mut failed, "token-retry");
    assert_eq!(calls(&failed.state, WsRequestType::ListTokenUsage).len(), 2);
    assert!(present(&failed, "token-loading") || present(&failed, "token-message"));
}

#[test]
fn a_quarter_fits_a_phone() {
    let mut rt = page(Some(Ok(history(2))), (390.0, 844.0));
    // By its own control, which has to be on the screen.
    let ranges = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("token-range")).expect("the ranges").rect;
    assert!(ranges[0] >= 0.0 && ranges[0] + ranges[2] <= 390.0, "{ranges:?}");
    rt.update_if(|s, _| {
        s.accounts_ui.token_use.range = 2;
        true
    });
    rt.frame(1.0);
    let rect = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("no {key}"));
    let (first, last, card) = (rect("token-day-89"), rect("token-day-0"), rect("token-card"));
    assert!(first[2] >= 1.0, "a day has a bar: {first:?}");
    assert!(last[0] + last[2] <= card[0] + card[2], "{last:?} in {card:?}");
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
        save(&mut rt, "claude-accounts", &format!("{name}-claude"));
        save(&mut rt, "codex-accounts", &format!("{name}-codex"));
        for (i, range) in ["week", "month", "quarter"].into_iter().enumerate() {
            rt.update_if(|s, _| {
                s.accounts_ui.token_use.range = i;
                s.accounts_ui.token_use.day = (i == 1).then_some(9);
                true
            });
            save(&mut rt, "token-use", &format!("{name}-tokens-{range}"));
        }
        save(&mut page(None, size), "token-use", &format!("{name}-tokens-loading"));
        save(&mut page(Some(Err(())), size), "token-use", &format!("{name}-tokens-failed"));
    }
}
