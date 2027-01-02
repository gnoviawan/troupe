//! The phone sheet's layout and what its rows send, over the panel's sample data.

use std::rc::Rc;

use model::compact::CompactPhase;
use rune::{El, ElementInfo, Env, Runtime, col};

use super::samples::{self, Fields, Sample};
use super::sheet::{CompactView, ContextUse, HEIGHT, KEY, sheet_body};
use super::{MODE_OPTION, SelectorAct, SelectorHooks};
use crate::composer::account_chip::{AccountAct, AccountChipView, ChipDot};

struct S {
    sample: Sample,
    fields: Fields,
    account: AccountChipView,
    armed: bool,
    more: bool,
    flyout: Option<String>,
    context: Option<u32>,
    /// This many more modes than the sample has.
    long_mode: Option<usize>,
    width: f32,
    acts: Vec<SelectorAct>,
    compacts: usize,
}

fn empty(s: &mut S) -> &mut rune::TextEdit {
    &mut s.fields.empty
}

fn hooks() -> SelectorHooks<S> {
    SelectorHooks {
        act: Rc::new(|s: &mut S, act, _| s.acts.push(act)),
        search_edit: Rc::new(|s: &mut S| &mut s.fields.search),
        api_key_edit: Rc::new(empty),
        gateway_url_edit: Rc::new(empty),
        gateway_key_edit: Rc::new(empty),
        factory_key_edit: Rc::new(empty),
    }
}

/// The body in a sheet of its own height, with the chat's mode among the options.
fn view(s: &S, _: &mut rune::Cx<S>) -> El {
    let t = theme::tokens(theme::DEFAULT_FAMILY, true);
    let mut spec = samples::spec(s.sample, KEY, &s.fields);
    spec.phone_sheet = true;
    spec.touch = true;
    spec.account = spec.account.map(|a| AccountChipView { open: a.open, ..s.account.clone() });
    spec.armed |= s.armed;
    spec.options_open |= s.more;
    spec.open_flyout.clone_from(&s.flyout);
    let mode = samples::radio("mode", "Mode", "bypassPermissions", &["default", "bypassPermissions"]);
    spec.edit_sections.extend(match mode {
        model::selector::ChoiceSection::Radio { id, label, value, choices, .. } => {
            Some(model::selector::ChoiceSection::Radio { id, option_id: MODE_OPTION.to_owned(), label, value, choices })
        }
        model::selector::ChoiceSection::Toggle { .. } => None,
    });
    if let (Some(choices), Some(model::selector::ChoiceSection::Radio { choices: listed, .. })) = (s.long_mode, spec.edit_sections.last_mut()) {
        let choice = |n: usize| model::selector::OptionChoice { value: format!("v{n}"), name: format!("Choice {n}"), description: None, unavailable: false };
        listed.extend((0..choices).map(choice));
    }
    let context = s.context.map(|percent| ContextUse { percent, compact: Some(CompactView { phase: CompactPhase::Idle, blocked: false }), stale: false });
    let mut above = Vec::new();
    let body = sheet_body(t, &spec, context, s.width, &hooks(), Rc::new(|s: &mut S, _| s.compacts += 1), &mut above);
    crate::overlay::root(col().w(s.width).h(HEIGHT - 48.0).child(body), above)
}

fn sheet(sample: Sample, width: f32) -> Runtime<S> {
    let state = S {
        sample,
        fields: Fields::of(sample),
        account: samples::account(false),
        armed: false,
        more: false,
        flyout: None,
        context: None,
        long_mode: None,
        width,
        acts: Vec::new(),
        compacts: 0,
    };
    let mut rt = Runtime::new(state, view, (width, 844.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

/// The sheet of the sample chat after `change`.
fn with(change: impl Fn(&mut S)) -> Runtime<S> {
    let mut rt = sheet(Sample::Main, 390.0);
    rt.update(|s, _| change(s));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..30 {
        rt.frame(0.016);
    }
}

fn find(rt: &Runtime<S>, part: &str) -> Option<ElementInfo> {
    let key = format!("{KEY}-{part}");
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&key) && !e.exiting)
}

fn at(rt: &Runtime<S>, part: &str) -> ElementInfo {
    find(rt, part).unwrap_or_else(|| panic!("no element keyed {KEY}-{part}"))
}

fn press(rt: &mut Runtime<S>, part: &str) {
    let r = at(rt, part).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn shown(rt: &Runtime<S>, words: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words) && !e.exiting)
}

#[test]
fn the_sheet_and_its_providers_keep_their_place_whatever_the_list_shows() {
    let main = sheet(Sample::Main, 390.0);
    let parts = ["tab-favorites", "selector-search-band", "selector-strip"];
    let providers = [samples::CLAUDE, samples::CODEX, samples::GEMINI, samples::DROID].map(|id| format!("tab-{id}"));
    for sample in Sample::ALL {
        let rt = sheet(sample, 390.0);
        for part in parts.into_iter().chain(providers.iter().map(String::as_str)) {
            assert_eq!(at(&rt, part).rect, at(&main, part).rect, "{sample:?}: {part}");
        }
    }
}

#[test]
fn every_state_keeps_the_phones_text_and_a_fingers_targets_inside_320_points() {
    for sample in Sample::ALL {
        let rt = sheet(sample, 320.0);
        let buttons: Vec<String> = rt.elements().into_iter().filter(|e| e.role == "button").map(|e| e.path).collect();
        let glyphs = at(&rt, "selector-rail").path;
        for e in rt.elements() {
            // A provider's letter stands in for its logo.
            if e.text.as_deref().is_some_and(|w| w.chars().count() > 1) && !e.path.starts_with(&glyphs) {
                let (size, weight) = e.text_style.as_ref().map(|s| (s.size, s.weight)).expect("a text style");
                // A `Button` sets its own words at 14/500.
                let on_a_button = (size, weight) == (14.0, 500.0) && buttons.iter().any(|b| e.path.starts_with(b));
                assert!(size >= 15.0 || on_a_button, "{sample:?}: {:?} is {size} points", e.text);
                assert!(e.rect[0] + e.rect[2] <= 320.5, "{sample:?}: {:?} leaves the sheet: {:?}", e.text, e.rect);
            }
            if e.role == "button" || e.role == "tab" {
                assert!(e.target[3] >= 44.0, "{sample:?}: {:?} {:?} is {} high", e.key, e.label, e.target[3]);
                assert!(e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= 320.5, "{sample:?}: {:?} leaves the sheet: {:?}", e.key, e.rect);
            }
        }
    }
}

#[test]
fn a_star_shows_without_a_pointer_and_no_row_is_highlighted() {
    let rt = sheet(Sample::Search, 390.0);
    assert_eq!(at(&rt, "search-own-Sonnet 4.5-star").opacity, 1.0);
    assert_eq!(at(&rt, "search-own-Sonnet 4.5").fill.a, 0.0, "arrows are a keyboard's");
}

#[test]
fn the_account_shows_its_nearest_limit_and_opens_the_accounts() {
    let mut rt = sheet(Sample::Main, 390.0);
    assert!(shown(&rt, "5h 42%").is_some() && shown(&rt, "Work").is_some());
    press(&mut rt, "account");
    let act = |act| SelectorAct::Account { provider: "claude", act };
    assert_eq!(rt.state.acts, [act(AccountAct::Open(true))]);

    let rt = with(|s| {
        s.account = samples::account(true);
        s.account.readings[0].tone = model::settings::accounts::UsageTone::Normal;
    });
    assert!(shown(&rt, "Wk 81%").is_some(), "the weekly window is the one near its limit");

    let mut rt = sheet(Sample::Accounts, 390.0);
    assert!(at(&rt, "account-row-client").disabled, "a signed-out account cannot be picked");
    for part in ["account-row-client", "account-row-personal", "account-row-follow", "account-manage"] {
        press(&mut rt, part);
    }
    assert_eq!(rt.state.acts, [AccountAct::Choose(Some("personal".into())), AccountAct::Choose(None), AccountAct::Manage].map(act));
}

#[test]
fn an_account_that_cannot_run_says_why_and_one_that_changes_waits() {
    let rt = with(|s| {
        s.account.readings.clear();
        s.account.dot = ChipDot::SignedOut;
        s.account.not_ready = Some("Signed out");
    });
    assert!(shown(&rt, "Signed out").is_some());
    let mut rt = with(|s| s.account.switching = true);
    press(&mut rt, "account");
    assert!(rt.state.acts.is_empty());
    let rt = with(|s| s.armed = true);
    assert!(find(&rt, "account").is_none(), "while a switch waits, the next message goes to another agent");
}

#[test]
fn more_options_hold_the_mode_and_a_mode_that_asks_for_nothing_warns() {
    let c = &theme::tokens(theme::DEFAULT_FAMILY, true).colors;
    let mut rt = sheet(Sample::Main, 390.0);
    assert!(find(&rt, "opt-fast").is_some() && find(&rt, "opt-mode").is_none(), "Fast mode alone shares the model's line");
    press(&mut rt, "options-more");
    assert_eq!(rt.state.acts, [SelectorAct::ShowOptions(true)]);
    let mut rt = with(|s| s.more = true);
    assert_eq!(shown(&rt, "bypassPermissions").and_then(|e| e.text_color), Some(c.warning));
    press(&mut rt, "opt-mode");
    assert_eq!(rt.state.acts, [SelectorAct::ToggleFlyout(Some("mode".into()))]);
    let mut rt = with(|s| (s.more, s.flyout) = (true, Some("mode".into())));
    let risky = at(&rt, "opt-flyout-mode-mode-bypassPermissions").path;
    assert!(rt.elements().iter().any(|e| e.path.starts_with(&risky) && e.text_color == Some(c.warning)), "before it is picked, too");
    press(&mut rt, "opt-flyout-mode-mode-default");
    assert_eq!(rt.state.acts, [SelectorAct::SetOption { option_id: MODE_OPTION.into(), value: "default".into() }]);
}

#[test]
fn the_context_ends_the_options_and_warns_as_it_nears_the_limit() {
    let c = &theme::tokens(theme::DEFAULT_FAMILY, true).colors;
    for (percent, ink) in [(41, c.muted_foreground), (80, c.warning), (100, c.destructive)] {
        let mut rt = with(|s| (s.more, s.context) = (true, Some(percent)));
        let value = shown(&rt, &format!("{percent}%")).expect("the reading");
        assert_eq!(value.text_color, Some(ink), "{percent}%");
        let compact = at(&rt, "compact").rect;
        assert!(compact[0] - (value.rect[0] + value.rect[2]) >= 8.0, "{:?} {compact:?}", value.rect);
        press(&mut rt, "compact");
        assert_eq!(rt.state.compacts, 1);
    }
}

#[test]
fn a_favorite_names_its_agent_on_its_second_line() {
    let rt = sheet(Sample::Favorites, 390.0);
    assert!(rt.elements().iter().filter_map(|e| e.text.as_deref()).any(|t| t == "Codex" || t.starts_with("Codex · ")));
}

#[test]
fn an_effort_track_keeps_a_fingers_targets() {
    let levels = |n: usize| -> Vec<model::selector::OptionChoice> {
        (1..=n).map(|i| model::selector::OptionChoice { value: i.to_string(), name: i.to_string(), description: None, unavailable: false }).collect()
    };
    let (phone, pointer) = (super::rows::Scale { touch: true, phone: true }, super::rows::Scale { touch: false, phone: false });
    let fits = |n: usize, scale| super::options::fits_track(&levels(n), 296.0, scale);
    assert!(fits(6, phone) && !fits(8, phone), "8 levels are 34 points each, so they open a menu");
    assert!(fits(8, pointer));
}

#[test]
fn the_search_field_shows_its_edge() {
    let c = &theme::tokens(theme::DEFAULT_FAMILY, true).colors;
    let field = at(&sheet(Sample::ManyModels, 390.0), "selector-search-band");
    assert_eq!((field.border_color, field.rect[3]), (Some(c.field_border), 44.0));
}

#[test]
fn a_finger_reads_a_models_description_under_its_name() {
    let rt = sheet(Sample::Main, 390.0);
    let row = at(&rt, "model-Opus 4.5").rect;
    let words = shown(&rt, "Most capable for hard work").expect("the description").rect;
    assert!(words[1] > row[1] && words[1] + words[3] <= row[1] + row[3], "{words:?} in {row:?}");
}

/// A long list of choices keeps its title and a strip of the page above it in reach, and scrolls to its last choice. A
/// short one is as tall as its choices.
#[test]
fn a_long_list_of_choices_stays_on_the_phone_and_scrolls_to_its_last_one() {
    let mut rt = with(|s| (s.more, s.flyout) = (true, Some("mode".into())));
    let short = at(&rt, "opt-flyout-mode-sheet").rect;
    assert!(short[3] < 200.0, "two choices need no more: {short:?}");
    rt.update(|s, _| s.long_mode = Some(60));
    settle(&mut rt);
    let long = at(&rt, "opt-flyout-mode-sheet").rect;
    assert!(long[1] >= 844.0 * 0.3 - 1.0 && long[1] + long[3] <= 844.5, "inside the window: {long:?}");
    let last = |rt: &Runtime<S>| {
        let e = at(rt, "opt-flyout-mode-mode-v59");
        e.visible[3] >= e.rect[3] - 0.5 && e.rect[1] + e.rect[3] <= 844.5
    };
    assert!(!last(&rt), "the last choice starts out of view");
    let r = at(&rt, "opt-flyout-mode").visible;
    for _ in 0..40 {
        rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.wheel(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, -200.0);
        rt.frame(0.016);
    }
    settle(&mut rt);
    assert!(last(&rt), "and scrolls into view");
}
