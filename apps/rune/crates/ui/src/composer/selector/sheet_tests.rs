//! The phone sheet's layout and what its account rows send, over the panel's sample data.

use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{El, ElementInfo, Env, Runtime, col, icon};

use super::sheet::{SheetAct, SheetHooks, SheetRoute, SheetSpec, sheet_body};
use super::samples::{self, Fields, Sample};
use super::{SelectorAct, SelectorHooks};
use crate::composer::account_chip::{AccountAct, AccountChipView, ChipDot};

struct S {
    sample: Sample,
    fields: Fields,
    routes: Vec<SheetRoute>,
    account: AccountChipView,
    armed: bool,
    context: Option<u32>,
    acts: Vec<SheetAct>,
}

fn empty(s: &mut S) -> &mut rune::TextEdit {
    &mut s.fields.empty
}

fn hooks() -> SheetHooks<S> {
    SheetHooks {
        selector: SelectorHooks {
            act: Rc::new(|s: &mut S, act, _| s.acts.push(SheetAct::Selector(act))),
            search_edit: Rc::new(|s: &mut S| &mut s.fields.search),
            api_key_edit: Rc::new(empty),
            gateway_url_edit: Rc::new(empty),
            gateway_key_edit: Rc::new(empty),
            factory_key_edit: Rc::new(empty),
        },
        act: Rc::new(|s: &mut S, act, _| s.acts.push(act)),
        provider_edit: Rc::new(empty),
    }
}

/// The body in the 12 points of padding the sheet gives it.
fn view(s: &S, _: &mut rune::Cx<S>) -> El {
    let t = theme::tokens(theme::DEFAULT_FAMILY, true);
    let mut selector = samples::spec(s.sample, "chat", &s.fields);
    selector.account = Some(s.account.clone());
    selector.armed = s.armed;
    let spec = SheetSpec {
        selector,
        routes: &s.routes,
        provider_edit: &s.fields.empty,
        mode: None,
        model_counts: BTreeMap::new(),
        context: s.context.map(|percent| super::sheet::ContextUse { percent, compact: Some(super::sheet::CompactView { phase: model::compact::CompactPhase::Idle, blocked: false }) }),
        glyph: &|_, size| icon(&theme::icons::BOT, size),
    };
    col().w_full().px(12.0).gap(8.0).children(sheet_body(t, &spec, &hooks()).children)
}

fn sheet(sample: Sample, routes: Vec<SheetRoute>, account: AccountChipView, width: f32) -> Runtime<S> {
    let state = S { sample, fields: Fields::of(sample), routes, account, armed: false, context: None, acts: Vec::new() };
    let mut rt = Runtime::new(state, view, (width, 1600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn at(rt: &Runtime<S>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn press(rt: &mut Runtime<S>, key: &str) {
    let r = at(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.032);
}

fn shows(rt: &Runtime<S>, words: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref() == Some(words))
}

#[test]
fn the_actions_of_a_failed_list_wrap_inside_the_card() {
    for width in [320.0, 390.0] {
        let rt = sheet(Sample::SignIn, Vec::new(), samples::account(false), width);
        let bars = ["fallback", "sign-in", "retry"].map(|a| at(&rt, &format!("model-sheet-failed-{a}")).rect);
        for r in bars {
            assert!(r[0] >= 12.0 && r[0] + r[2] <= width - 12.0, "inside the card at {width}: {r:?}");
            assert_eq!(r[3], 44.0);
        }
        assert!(bars[2][1] >= bars[0][1] + 44.0, "Try again takes a line of its own at {width}: {bars:?}");
    }
}

#[test]
fn the_usage_row_shows_the_reading_nearest_its_limit_and_opens_the_accounts() {
    let mut rt = sheet(Sample::Main, Vec::new(), samples::account(false), 390.0);
    assert!(shows(&rt, "42%") && shows(&rt, "5-hour limit · Work"));
    press(&mut rt, "model-sheet-account");
    assert_eq!(rt.state.acts, [SheetAct::Push(SheetRoute::Accounts)]);

    let mut weekly = samples::account(true);
    weekly.readings[0].tone = model::settings::accounts::UsageTone::Normal;
    let rt = sheet(Sample::Main, Vec::new(), weekly, 390.0);
    assert!(shows(&rt, "81%"), "the weekly window is the one near its limit");
    assert!(shows(&rt, "Weekly limit · 5-hour 86% · Personal"), "the other one keeps its place under it");
}

#[test]
fn the_account_of_the_chats_agent_leaves_while_a_switch_waits() {
    let mut rt = sheet(Sample::Main, Vec::new(), samples::account(false), 390.0);
    let has = |rt: &Runtime<S>| rt.elements().iter().any(|e| e.key.as_deref() == Some("model-sheet-account") && !e.exiting);
    assert!(has(&rt));
    rt.update(|s, _| s.armed = true);
    rt.frame(0.032);
    assert!(!has(&rt), "the next message goes to another agent");
}

#[test]
fn an_account_that_cannot_run_says_why_and_one_that_changes_is_off() {
    let mut out = samples::account(false);
    out.readings.clear();
    out.dot = ChipDot::SignedOut;
    out.not_ready = Some("Signed out");
    let rt = sheet(Sample::Main, Vec::new(), out, 390.0);
    assert!(shows(&rt, "Signed out · Work"));
    assert!(at(&rt, "model-sheet-account").label.is_some_and(|l| l.starts_with("Account, Signed out.")));

    let mut changing = samples::account(false);
    changing.switching = true;
    let mut rt = sheet(Sample::Main, Vec::new(), changing, 390.0);
    assert!(at(&rt, "model-sheet-account").disabled);
    press(&mut rt, "model-sheet-account");
    assert!(rt.state.acts.is_empty());
}

#[test]
fn the_accounts_send_what_the_panels_list_sends() {
    let mut rt = sheet(Sample::Main, vec![SheetRoute::Accounts], samples::account(false), 390.0);
    assert!(at(&rt, "model-sheet-account-client").disabled, "a signed-out account cannot be picked");
    for key in ["model-sheet-account-follow", "model-sheet-account-work", "model-sheet-manage-accounts"] {
        assert!(at(&rt, key).rect[3] >= 44.0, "{key} is a touch target");
    }
    for key in ["model-sheet-account-client", "model-sheet-account-personal", "model-sheet-account-follow", "model-sheet-manage-accounts"] {
        press(&mut rt, key);
    }
    let sent = [AccountAct::Choose(Some("personal".into())), AccountAct::Choose(None), AccountAct::Manage]
        .map(|act| SheetAct::Selector(SelectorAct::Account { provider: "claude", act }));
    assert_eq!(rt.state.acts, sent);
}

#[test]
fn a_row_is_as_tall_as_its_own_words() {
    let rt = sheet(Sample::Main, vec![SheetRoute::Accounts], samples::account(false), 320.0);
    let [short, wrapped] = ["follow", "client"].map(|id| at(&rt, &format!("model-sheet-account-{id}")).rect[3]);
    assert!(wrapped >= short + 20.0, "the detail that wraps makes its own row taller: {short} {wrapped}");
}

#[test]
fn every_model_row_starts_with_its_agents_icon() {
    let rt = sheet(Sample::Main, Vec::new(), samples::account(false), 390.0);
    let row = at(&rt, "model-sheet-model-Opus 4.5");
    let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Opus 4.5") && e.rect[1] >= row.rect[1]).expect("the title");
    assert_eq!(title.rect[0] - row.rect[0], 14.0 + 16.0 + 12.0);
}

#[test]
fn every_state_keeps_the_phones_text_and_button_size_inside_320_points() {
    let setup = || vec![SheetRoute::Setup("codex".to_owned())];
    for (sample, routes) in [
        (Sample::Main, vec![]),
        (Sample::Stale, vec![]),
        (Sample::Error, vec![]),
        (Sample::Busy, vec![]),
        (Sample::BusyWait, vec![]),
        (Sample::Install, vec![]),
        (Sample::Installing, vec![]),
        (Sample::Setup, setup()),
        (Sample::SetupSignIn, setup()),
    ] {
        let rt = sheet(sample, routes, samples::account(false), 320.0);
        let buttons: Vec<String> = rt.elements().into_iter().filter(|e| e.role == "button").map(|e| e.path).collect();
        for e in rt.elements() {
            if e.text.as_deref().is_some_and(|w| !w.is_empty()) {
                let (size, weight) = e.text_style.as_ref().map(|s| (s.size, s.weight)).expect("a text style");
                // A `Button` sets its own words at 14/500.
                let on_a_button = (size, weight) == (14.0, 500.0) && buttons.iter().any(|b| e.path.starts_with(b));
                assert!(size >= 15.0 || on_a_button, "{sample:?}: {:?} is {size} points", e.text);
                assert!(e.rect[0] + e.rect[2] <= 308.5, "{sample:?}: {:?} leaves the sheet: {:?}", e.text, e.rect);
            }
            if e.role == "button" || (e.role == "textbox" && e.key.as_deref() != Some("model-sheet-search")) {
                assert!(e.target[3] >= 44.0, "{sample:?}: {:?} {:?} is {} high", e.key, e.label, e.target[3]);
                assert!(e.rect[0] >= 11.5 && e.rect[0] + e.rect[2] <= 308.5, "{sample:?}: {:?} leaves the sheet: {:?}", e.key, e.rect);
            }
        }
    }
}

#[test]
fn the_context_reading_warns_as_it_nears_the_limit() {
    let c = &theme::tokens(theme::DEFAULT_FAMILY, true).colors;
    let mut rt = sheet(Sample::Main, Vec::new(), samples::account(false), 390.0);
    for (percent, ink) in [(41, c.muted_foreground), (80, c.warning), (100, c.destructive)] {
        rt.update(|s, _| s.context = Some(percent));
        rt.frame(0.032);
        rt.settle_all();
        rt.frame(0.048);
        let words = format!("{percent}%");
        let value = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(&words)).expect("the reading");
        assert_eq!(value.text_color, Some(ink), "{percent}%");
    }
}

#[test]
fn the_search_field_shows_its_edge() {
    let c = &theme::tokens(theme::DEFAULT_FAMILY, true).colors;
    let rt = sheet(Sample::ManyModels, Vec::new(), samples::account(false), 390.0);
    assert!(rt.elements().iter().any(|e| e.border_color == Some(c.field_border) && e.rect[3] == 44.0));
}

#[test]
fn compact_keeps_off_the_context_reading() {
    let mut rt = sheet(Sample::Main, Vec::new(), samples::account(false), 320.0);
    rt.update(|s, _| s.context = Some(41));
    rt.frame(0.032);
    rt.frame(0.048);
    let reading = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("41%")).expect("the reading").rect;
    let compact = at(&rt, "model-sheet-compact").rect;
    assert!(compact[0] - (reading[0] + reading[2]) >= 8.0, "{reading:?} {compact:?}");
}
