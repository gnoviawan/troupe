//! The panel's layout, its states and what each press sends, over the sample data.

use std::rc::Rc;

use model::selector::ListRow;
use rune::{ElementInfo, Env, Key, El, KeyEvent, Mods, Runtime, col, el, row};

use super::samples::{self, Fields, Sample};
use super::*;

const KEY: &str = "chat";

struct S {
    sample: Sample,
    fields: Fields,
    flyout: Option<String>,
    accounts_open: bool,
    /// A pick of an account closes the list and starts the switch, as the app's does.
    switches: bool,
    switching: bool,
    /// What a test sets on the sample's spec.
    change: fn(&mut SelectorSpec<'_>),
    open: bool,
    narrow: bool,
    /// The width of the pane the composer sits in, against the window's left edge.
    pane: f32,
    acts: Vec<SelectorAct>,
}

fn hooks() -> SelectorHooks<S> {
    fn empty(s: &mut S) -> &mut rune::TextEdit {
        &mut s.fields.empty
    }
    SelectorHooks {
        act: Rc::new(|s: &mut S, act, _| {
            match &act {
                SelectorAct::ToggleFlyout(id) => s.flyout.clone_from(id),
                SelectorAct::Account { act: AccountAct::Open(open), .. } => s.accounts_open = *open,
                SelectorAct::Account { act: AccountAct::Choose(_), .. } if s.switches => {
                    s.accounts_open = false;
                    s.switching = true;
                }
                _ => {}
            }
            s.acts.push(act);
        }),
        search_edit: Rc::new(|s: &mut S| &mut s.fields.search),
        api_key_edit: Rc::new(empty),
        gateway_url_edit: Rc::new(empty),
        gateway_key_edit: Rc::new(empty),
        factory_key_edit: Rc::new(empty),
    }
}

/// The chip at the bottom right of a clipped pane, with a second pane drawn after it.
fn view(s: &S, _: &mut rune::Cx<S>) -> El {
    let t = theme::tokens(theme::DEFAULT_FAMILY, true);
    let mut spec = samples::spec(s.sample, KEY, &s.fields);
    spec.open = s.open;
    spec.open_flyout.clone_from(&s.flyout);
    if let Some(account) = &mut spec.account {
        account.open |= s.accounts_open;
        account.switching = s.switching;
    }
    (s.change)(&mut spec);
    let chip = selector_chip(t, &spec, ChipRoom { name: true, effort: !s.narrow }, &hooks(), |_| {});
    let pane = col()
        .w(s.pane)
        .h_full()
        .clip_rounded(0.0)
        .padding(16.0)
        .justify_end()
        .child(row().w_full().justify_end().child(chip));
    let other = el().key("other-pane").grow(1.0).h_full().fill(t.colors.background).on_press(|_: &mut S| {});
    crate::overlay::root(row().w_full().h_full().child(pane).child(other), Vec::new())
}

fn window(sample: Sample, size: (f32, f32), pane: f32) -> Runtime<S> {
    let state = S { sample, fields: Fields::of(sample), flyout: None, accounts_open: false, switches: false, switching: false, change: |_| {}, open: true, narrow: false, pane, acts: Vec::new() };
    let mut rt = Runtime::new(state, view, size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn shown(sample: Sample) -> Runtime<S> {
    window(sample, (900.0, 900.0), 900.0)
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..40 {
        rt.frame(0.016);
    }
}

fn find(rt: &Runtime<S>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn at(rt: &Runtime<S>, part: &str) -> ElementInfo {
    let key = format!("{KEY}-{part}");
    find(rt, &key).unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn tap(rt: &mut Runtime<S>, part: &str) {
    let r = at(rt, part).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn press(rt: &mut Runtime<S>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn focused(rt: &Runtime<S>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn texts(rt: &Runtime<S>) -> Vec<String> {
    let panel = at(rt, "agent-menu-content").path;
    rt.elements().into_iter().filter(|e| e.path.starts_with(&panel) && !e.exiting).filter_map(|e| e.text).collect()
}

fn says(rt: &Runtime<S>, words: &str) -> bool {
    texts(rt).iter().any(|t| t == words)
}

fn bottom(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

/// Every text and control of the panel sits inside its surface, side to side.
fn assert_inside(rt: &Runtime<S>, sample: Sample) {
    let surface = at(rt, "agent-menu-content");
    let (left, right) = (surface.rect[0], surface.rect[0] + surface.rect[2]);
    for e in rt.elements().into_iter().filter(|e| e.path.starts_with(&surface.path) && !e.exiting && e.rect[2] > 0.0) {
        assert!(e.rect[0] >= left - 0.5 && e.rect[0] + e.rect[2] <= right + 0.5, "{sample:?}: {:?} {:?} {:?} leaves {:?}", e.key, e.text, e.rect, surface.rect);
    }
}

#[test]
fn no_state_draws_past_the_panels_sides() {
    for sample in Sample::ALL {
        assert_inside(&shown(sample), sample);
    }
}

#[test]
fn the_panel_and_its_providers_keep_their_place_whatever_the_list_shows() {
    let place = |rt: &Runtime<S>, part: &str| {
        let (surface, r) = (at(rt, "agent-menu-content").rect, at(rt, part).rect);
        [r[0] - surface[0], r[1] - surface[1], r[2], r[3]]
    };
    let main = shown(Sample::Main);
    let surface = at(&main, "agent-menu-content").rect;
    assert_eq!([surface[2], surface[3]], [PANEL_WIDTH + 2.0, PANEL_HEIGHT + 2.0]);
    let providers = [samples::CLAUDE, samples::CODEX, samples::GEMINI, samples::DROID].map(|id| format!("tab-{id}"));
    for sample in Sample::ALL {
        let rt = shown(sample);
        let size = at(&rt, "agent-menu-content").rect;
        assert_eq!([size[2], size[3]], [surface[2], surface[3]], "{sample:?}");
        for part in ["tab-favorites", "selector-search-band", "selector-strip"].into_iter().chain(providers.iter().map(String::as_str)) {
            assert_eq!(place(&rt, part), place(&main, part), "{sample:?}: {part}");
        }
    }
}

#[test]
fn the_panel_stays_where_it_opened_while_the_window_keeps_its_width() {
    let end = |change: fn(&mut SelectorSpec)| {
        let mut rt = shown(Sample::Main);
        rt.state.change = change;
        rt.update(|_, _| {});
        settle(&mut rt);
        let (panel, chip) = (at(&rt, "agent-menu-content").rect, at(&rt, "agent-menu-trigger").rect);
        assert!((bottom(panel) + 4.0 - chip[1]).abs() <= 1.0, "{panel:?} over {chip:?}");
        (panel[0] + panel[2], chip[0] + chip[2])
    };
    let (panel, chip) = end(|_| {});
    assert!((panel - chip).abs() <= 1.0, "{panel} at the chip's {chip}");
    assert_eq!(end(|spec| spec.pinned = Some([600, 900])).0, 600.0);
    assert_eq!(end(|spec| spec.pinned = Some([600, 800])).0, panel, "another width: back to the chip");
}

#[test]
fn a_provider_shows_its_icon_and_says_its_name_under_the_pointer() {
    let mut rt = shown(Sample::Main);
    let rail = at(&rt, "selector-rail");
    assert_eq!((rail.role, rail.rect[2]), ("tablist", 40.0));
    let words: Vec<_> = rt.elements().into_iter().filter(|e| e.path.starts_with(&format!("{}/", rail.path))).filter_map(|e| e.text).collect();
    assert!(words.iter().all(|w| w.chars().count() <= 1), "no names in the rail: {words:?}");
    let codex = format!("tab-{}", samples::CODEX);
    let tile = at(&rt, &codex);
    assert_eq!((tile.label.as_deref(), tile.help.as_deref()), (Some("Codex"), Some("Codex")));
    tap(&mut rt, &codex);
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::SelectTab(samples::CODEX.into())));
    tap(&mut rt, "tab-favorites");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::ShowFavorites));
    tap(&mut rt, "tab-more");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::ShowMore));
    press(&mut rt, Key::Home);
    assert_eq!(focused(&rt).as_deref(), Some("chat-tab-favorites"));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(format!("chat-tab-{}", samples::CLAUDE)));
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::ShowMore), "the arrows open nothing");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::SelectTab(samples::CLAUDE.into())));
}

#[test]
fn the_heading_says_whose_models_they_are_and_when_a_pick_takes_effect() {
    let heading = |sample: Sample| {
        let rt = shown(sample);
        let path = at(&rt, "selector-heading").path;
        rt.elements().into_iter().filter(|e| e.path.starts_with(&path)).filter_map(|e| e.text).take(2).collect::<Vec<_>>()
    };
    assert_eq!(heading(Sample::OtherAgent), ["Codex", "· from your next message"]);
    assert_eq!(heading(Sample::StartsChat), ["Codex", "· starts this chat"]);
    assert_eq!(heading(Sample::KeepsAgent)[1], "· keeps this agent");
    assert_eq!(heading(Sample::MoreAgents), ["Add provider"]);
}

#[test]
fn a_flyout_opened_in_a_split_pane_takes_presses_past_the_pane() {
    // #3118: the pane clipped the flyout, and the pane beside it covered it.
    let mut rt = window(Sample::MoreOptions, (1000.0, 900.0), 420.0);
    tap(&mut rt, "opt-style");
    let choice = at(&rt, "opt-flyout-style-style-Concise");
    assert!(choice.rect[0] + choice.rect[2] / 2.0 > 420.0, "over the other pane: {:?}", choice.rect);
    tap(&mut rt, "opt-flyout-style-style-Concise");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::SetOption { option_id: "style".into(), value: "Concise".into() }));
}

#[test]
fn options_with_no_room_in_the_strip_wait_behind_more_options() {
    let mut rt = shown(Sample::ManyModels);
    assert!(find(&rt, "chat-opt-fast").is_some() && find(&rt, "chat-opt-style").is_none());
    let strip = at(&rt, "selector-strip").rect;
    let more = at(&rt, "options-more").rect;
    assert!(more[0] + more[2] <= strip[0] + strip[2] - 8.0, "{more:?} in {strip:?}");
    tap(&mut rt, "options-more");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::ShowOptions(true)));
    assert!(find(&shown(Sample::Main), "chat-options-more").is_none(), "nothing waits when they all fit");

    let mut rt = shown(Sample::MoreOptions);
    assert!(find(&rt, "chat-selector-list").is_none() && find(&rt, "chat-opt-thinking").is_some(), "they take the list's place, and the strip stays");
    tap(&mut rt, "opt-verbose");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::ToggleOption { option_id: "verbose".into(), checked: true }));
    tap(&mut rt, "options-back");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::ShowOptions(false)));
}

#[test]
fn a_long_list_folds_by_family() {
    let mut rt = shown(Sample::Families);
    let fusion = at(&rt, "family-Fusion");
    assert_eq!(fusion.label.as_deref(), Some("Fusion, 40 models"));
    assert!(find(&rt, "chat-model-Claude 1").is_some() && find(&rt, "chat-model-Fusion 1").is_none());
    rt.update(|_, tx| tx.scroll_into_view("chat-family-Fusion"));
    settle(&mut rt);
    tap(&mut rt, "family-Fusion");
    assert!(matches!(rt.state.acts.last(), Some(SelectorAct::ToggleSection { key, open: true }) if key.ends_with(":Fusion")));
}

#[test]
fn a_short_window_takes_the_room_from_the_list() {
    let list = |h: f32| {
        let rt = window(Sample::ManyModels, (900.0, h), 900.0);
        let surface = at(&rt, "agent-menu-content").rect;
        assert!(surface[1] >= 0.0 && bottom(surface) <= h, "{h}: {surface:?}");
        for part in ["selector-search-band", "selector-strip"] {
            let r = at(&rt, part).rect;
            assert!(r[1] >= surface[1] && bottom(r) <= bottom(surface) + 0.5, "{h}: {part} {r:?} in {surface:?}");
        }
        at(&rt, "selector-list").rect[3]
    };
    let (tall, short) = (list(1000.0), list(360.0));
    assert_eq!(tall, list(700.0), "one height wherever it fits");
    assert!(short < tall && short > 56.0, "{short} of {tall}");
}

#[test]
fn the_picked_row_is_filled_and_shows_its_star_and_the_others_on_hover() {
    let mut rt = shown(Sample::Main);
    assert!(at(&rt, "model-Opus 4.5").fill.a > 0.0);
    assert_eq!(at(&rt, "model-Sonnet 4.5").fill.a, 0.0);
    assert_eq!(at(&rt, "model-Opus 4.5-star").opacity, 1.0);
    assert_eq!(at(&rt, "model-Sonnet 4.5-star").opacity, 0.0);
    let r = at(&rt, "model-Sonnet 4.5").rect;
    rt.pointer_move(r[0] + 40.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    assert_eq!(at(&rt, "model-Sonnet 4.5-star").opacity, 1.0);
    tap(&mut rt, "model-Sonnet 4.5-star");
    assert!(matches!(rt.state.acts.last(), Some(SelectorAct::ToggleFavorite { model_id, in_favorites: false, .. }) if model_id == "Sonnet 4.5"));
}

#[test]
fn favorites_list_the_starred_models_of_every_agent() {
    let mut rt = shown(Sample::Favorites);
    let row = format!("fav-{}", model::selector::favorite_id(&model::selector::favorite_key(samples::CODEX, "GPT-5.2-Codex", None)));
    assert_eq!(at(&rt, &format!("{row}-btn")).label.as_deref(), Some("GPT-5.2-Codex · Codex"), "another agent's favorite names its agent");
    let help = at(&rt, &format!("{row}-btn")).help.expect("a tooltip");
    assert!(help.starts_with("GPT-5.2-Codex\n\nCodex"), "under the pointer too, since two agents can share a glyph: {help:?}");
    assert!(at(&rt, "tab-favorites").fill.a > 0.0, "its tile is the open one");
    tap(&mut rt, &format!("{row}-btn"));
    let picked = |act: Option<&SelectorAct>| matches!(act, Some(SelectorAct::PickModel { config_id: Some(id), model_id, .. }) if id == samples::CODEX && model_id == "GPT-5.2-Codex");
    assert!(picked(rt.state.acts.last()));
    assert!(says(&shown(Sample::NoFavorites), "No favorites yet."));
}

#[test]
fn the_strip_names_the_model_in_use_whatever_the_list_shows() {
    assert_eq!(at(&shown(Sample::PinnedModel), "strip-model").text.as_deref(), Some("Opus 4.1"), "also one the list does not have");
    for sample in [Sample::OtherAgent, Sample::Search, Sample::MoreAgents, Sample::Setup, Sample::Accounts] {
        let rt = shown(sample);
        assert_eq!(at(&rt, "strip-model").text.as_deref(), Some("Opus 4.5"), "{sample:?}");
        assert!(find(&rt, "chat-opt-thinking").is_some(), "{sample:?}");
    }
    assert!(says(&shown(Sample::NoOptions), "No effort levels for this model"));
}

#[test]
fn a_search_groups_its_matches_by_agent_counts_them_and_dims_the_rest() {
    let rt = shown(Sample::Search);
    assert_eq!(at(&rt, "selector-count").text.as_deref(), Some("5 matches"));
    assert!(says(&rt, "Claude Code") && says(&rt, "Factory Droid"));
    assert_eq!(at(&rt, "search-own-Sonnet 4.5-btn").label.as_deref(), Some("Sonnet 4.5 · Claude Code"));
    assert_eq!(at(&rt, &format!("search-other-{}-Sonnet 4.5-btn", samples::DROID)).label.as_deref(), Some("Sonnet 4.5 · Factory Droid"));
    let dimmed = |id: &str| {
        let tile = at(&rt, &format!("tab-{id}")).path;
        rt.elements().into_iter().any(|e| e.path.starts_with(&format!("{tile}/")) && e.opacity < 0.5)
    };
    assert!(dimmed(samples::CODEX), "no match there");
    assert!(!dimmed(samples::CLAUDE) && !dimmed(samples::DROID));
    assert!(!dimmed(samples::GEMINI), "its models are not listed yet, so nobody knows");
}

#[test]
fn a_search_says_which_providers_it_waits_for_and_which_it_could_not_look_through() {
    assert!(says(&shown(Sample::Search), "Loading models from Gemini…"), "under the matches it has");
    let none = shown(Sample::NoMatch);
    assert!(says(&none, "No models or providers match."));
    assert!(says(&none, "Not searched: Gemini. Open a provider to load its models."));
    let noted = |t: &String| t.starts_with("Not searched") || t.starts_with("Loading models");
    assert!(!texts(&shown(Sample::Main)).iter().any(noted), "only a search");
}

#[test]
fn the_composers_own_agent_carries_a_dot_while_another_is_viewed() {
    let rt = shown(Sample::OtherAgent);
    let tab = at(&rt, &format!("tab-{}", samples::CLAUDE));
    assert_eq!(tab.label.as_deref(), Some("Claude Code, current agent"));
    let c = &theme::tokens(theme::DEFAULT_FAMILY, true).colors;
    let fills: Vec<_> = rt.elements().into_iter().filter(|e| e.path.starts_with(&tab.path) && e.rect[2] == 6.0).map(|e| e.fill).collect();
    assert_eq!(fills, [c.muted_foreground], "a neutral mark: it says nothing about the connection");
    let rt = shown(Sample::Main);
    assert_eq!(at(&rt, &format!("tab-{}", samples::CLAUDE)).label.as_deref(), Some("Claude Code"));
}

#[test]
fn a_busy_chat_asks_in_the_strips_place() {
    let mut rt = shown(Sample::Busy);
    assert!(at(&rt, "other-GPT-5.2-Codex").fill.a > 0.0, "the model it asks about is marked");
    assert!(at(&rt, "busy").rect[1] >= bottom(at(&rt, "selector-list").rect));
    assert!(says(&rt, "Claude Code is still replying. Switch to Codex?"));
    tap(&mut rt, "busy-cancel");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::CancelTurnAndSwitch));
    let mut rt = shown(Sample::BusyWait);
    assert!(find(&rt, "chat-busy-cancel").is_none(), "nothing to cancel");
    tap(&mut rt, "busy-wait");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::Wait));
}

#[test]
fn an_agent_that_needs_a_sign_in_offers_it_and_a_retry() {
    let mut rt = shown(Sample::SignIn);
    assert!(says(&rt, "Codex opens its sign-in page. Come back here when you are done."));
    tap(&mut rt, "retry");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::RetryModels));
    tap(&mut rt, "other-signin");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::OpenSetup(samples::CODEX.into())));
}

#[test]
fn the_heading_shows_the_account_and_its_usage_and_the_chip_warns() {
    let rt = shown(Sample::Main);
    assert!(says(&rt, "Work") && says(&rt, "5h 42%"));
    assert!(find(&rt, "account-dot").is_none(), "no dot on the chip while all is well");
    let t = theme::tokens(theme::DEFAULT_FAMILY, true);
    let rt = shown(Sample::AccountWarning);
    let reading = find(&rt, "reading").expect("the reading");
    assert_eq!((reading.text.as_deref(), reading.text_color), (Some("5h 86%"), Some(t.colors.warning)));
    assert_eq!(find(&rt, "account-dot").expect("the chip's dot").fill, t.colors.warning);
    assert!(at(&rt, "agent").label.is_some_and(|l| l.contains("this chat only")), "and says why");
    for hidden in [Sample::OtherAgent, Sample::NoOptions, Sample::KeepsAgent, Sample::MoreAgents, Sample::Setup, Sample::Search, Sample::Favorites] {
        assert!(find(&shown(hidden), "chat-account").is_none(), "{hidden:?}");
    }
}

#[test]
fn the_account_opens_the_list_and_every_row_of_it_works() {
    let mut rt = shown(Sample::Main);
    tap(&mut rt, "account");
    assert!(find(&rt, "chat-selector-list").is_none(), "the accounts take the models' place");
    assert!(says(&rt, "Account for this chat"));
    assert_eq!(focused(&rt).as_deref(), Some("chat-account-row-follow"), "on the one in use");
    assert!(at(&rt, "account-row-client").disabled, "a signed-out account");

    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some("chat-account-manage"), "past the one that is off");
    press(&mut rt, Key::Home);
    assert_eq!(focused(&rt).as_deref(), Some("chat-account-row-follow"));

    let choose = |id: Option<&str>| SelectorAct::Account { provider: "claude", act: AccountAct::Choose(id.map(str::to_owned)) };
    tap(&mut rt, "account-row-personal");
    assert_eq!(rt.state.acts.last(), Some(&choose(Some("personal"))));
    tap(&mut rt, "account-row-follow");
    assert_eq!(rt.state.acts.last(), Some(&choose(None)));
    tap(&mut rt, "account-manage");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::Account { provider: "claude", act: AccountAct::Manage }));

    // Escape goes back to the models, not out of the panel.
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Escape);
    assert!(find(&rt, "chat-selector-list").is_some());
    assert_eq!(focused(&rt).as_deref(), Some("chat-account"));
    press(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("chat-account-row-follow"), "Right opens it too");
}

#[test]
fn a_picked_account_keeps_the_focus_on_its_row_while_it_switches() {
    let mut rt = shown(Sample::Main);
    rt.update(|s, _| s.switches = true);
    tap(&mut rt, "account");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Text(" ".into()));
    assert!(rt.state.switching, "Space picks the account");
    assert_eq!(focused(&rt).as_deref(), Some("chat-account"));
    let sent = rt.state.acts.len();
    press(&mut rt, Key::Text(" ".into()));
    press(&mut rt, Key::Right);
    tap(&mut rt, "account");
    assert_eq!(rt.state.acts.len(), sent, "the row does nothing until the switch ends");
    assert!(at(&rt, "account").label.is_some_and(|l| l.ends_with(". Changing account")));
    rt.update(|s, _| s.switching = false);
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("chat-account"));
    press(&mut rt, Key::Right);
    assert!(find(&rt, "chat-account-list").is_some(), "then it opens the list again");
}

#[test]
fn an_effort_level_says_what_it_does_or_why_it_is_off() {
    let mut rt = shown(Sample::Main);
    rt.update(|s, _| s.change = |spec| {
        let ChoiceSection::Radio { choices, .. } = &mut spec.edit_sections[0] else { panic!("Effort is a choice") };
        choices[0].description = Some("Answers sooner".to_owned());
        choices[3].unavailable = true;
    });
    settle(&mut rt);
    let low = at(&rt, "opt-thinking/0");
    assert_eq!((low.label.as_deref(), low.help.as_deref()), (Some("Low"), Some("Answers sooner")));
    let max = at(&rt, "opt-thinking/3");
    assert!(max.disabled);
    assert_eq!((max.label.as_deref(), max.help.as_deref()), (Some("Max \u{2014} Not available for this agent"), Some("Not available for this agent")));
    assert_eq!(at(&rt, "opt-thinking/1").help, None);
}

#[test]
fn the_highlight_shows_on_the_selected_model_too() {
    fn select(spec: &mut SelectorSpec<'_>, highlight: usize) {
        spec.projection.highlight = Some(highlight);
        let ListRow::Model(first) = &mut spec.projection.list[0].rows[0] else { panic!("a model") };
        first.active = true;
    }
    let row = |change: fn(&mut SelectorSpec<'_>)| {
        let mut rt = shown(Sample::Search);
        rt.update(|s, _| s.change = change);
        settle(&mut rt);
        at(&rt, "search-own-Sonnet 4.5").fill.a
    };
    let (on, off) = (row(|spec| select(spec, 0)), row(|spec| select(spec, 1)));
    assert!(on > off + 0.02 && off > 0.0, "{on} {off}");
}

#[test]
fn an_armed_chip_drops_its_chevron_and_offers_to_cancel() {
    let mut rt = shown(Sample::KeepsAgent);
    rt.update(|s, _| s.open = false);
    settle(&mut rt);
    let chip = at(&rt, "agent");
    let cancel = at(&rt, "agent-switch-cancel");
    assert!(cancel.rect[0] >= chip.rect[0] + chip.rect[2]);
    assert!(chip.fill.a > 0.0, "the waiting switch stays marked");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("→ GPT-5.2-Codex")));
    tap(&mut rt, "agent-switch-cancel");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::CancelSwitch));
}

#[test]
fn the_handoff_line_names_the_agent_the_next_message_goes_to() {
    type Line = (Sample, fn(&mut SelectorSpec<'_>));
    fn draw((sample, change): &Line, _: &mut rune::Cx<Line>) -> El {
        let fields = Fields::of(*sample);
        let mut spec = samples::spec(*sample, KEY, &fields);
        change(&mut spec);
        col().children(handoff_line(theme::tokens(theme::DEFAULT_FAMILY, true), &spec))
    }
    let line = |sample: Sample, change: fn(&mut SelectorSpec<'_>)| -> Option<String> {
        let mut rt = Runtime::new((sample, change), draw, (600.0, 200.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.elements().into_iter().find_map(|e| e.text)
    };
    assert_eq!(line(Sample::KeepsAgent, |_| {}).as_deref(), Some("Your next message goes to Codex with this chat's history."));
    assert_eq!(line(Sample::KeepsAgent, |s| s.empty_chat = true).as_deref(), Some("Your next message goes to Codex."));
    assert_eq!(line(Sample::KeepsAgent, |s| s.phone_sheet = true), None);
    assert_eq!(line(Sample::Main, |_| {}), None);
}

#[test]
fn a_provider_name_too_long_for_the_heading_is_cut_inside_it() {
    let mut rt = shown(Sample::ManyModels);
    rt.update(|s, _| s.change = |spec| {
        for tab in &mut spec.projection.all_tabs {
            tab.name = "An agent whose name alone is wider than the panel it sits in".to_owned();
        }
    });
    settle(&mut rt);
    assert_inside(&rt, Sample::ManyModels);
    let title = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("An agent"))).expect("the heading");
    assert!(title.text_cut);
    let account = at(&rt, "account").rect;
    assert!(title.rect[0] + title.rect[2] <= account[0], "clear of the account: {:?} {account:?}", title.rect);
}

#[test]
fn a_narrow_composers_chip_drops_the_effort_and_keeps_its_chevron() {
    let mut rt = shown(Sample::Main);
    rt.update(|s, _| s.open = false);
    settle(&mut rt);
    let width = |rt: &Runtime<S>| at(rt, "agent").rect[2];
    let words = |rt: &Runtime<S>| -> Vec<String> {
        let chip = at(rt, "agent").path;
        rt.elements().into_iter().filter(|e| e.path.starts_with(&chip)).filter_map(|e| e.text).collect()
    };
    let (wide, all) = (width(&rt), words(&rt));
    assert_eq!(all, ["Opus 4.5", "High"]);
    rt.update(|s, _| s.narrow = true);
    settle(&mut rt);
    assert_eq!(words(&rt), ["Opus 4.5"]);
    let effort = rune::text::advance("High", crate::type_::TEXT_XS) + 6.0;
    assert!((wide - width(&rt) - effort).abs() < 1.5, "only the effort went: {wide} to {}", width(&rt));
}

#[test]
fn an_agent_on_its_way_says_the_step_it_is_at() {
    let button = |sample: Sample, words: &str| {
        let rt = shown(sample);
        let label = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words) && !e.exiting).unwrap_or_else(|| panic!("{sample:?}: no {words:?} in {:?}", texts(&rt)));
        rt.elements().into_iter().filter(|e| e.role == "button" && label.path.starts_with(&e.path)).max_by_key(|e| e.path.len()).expect("a button").disabled
    };
    for (sample, words) in [
        (Sample::Installing, "Installing…"),
        (Sample::SettingUp, "Setting up…"),
        (Sample::Starting, "Starting…"),
        (Sample::SigningIn, "Signing in with ChatGPT…"),
        (Sample::Gateway, "Use a gateway"),
    ] {
        assert!(button(sample, words), "{sample:?}: {words} waits");
    }
    assert!(!button(Sample::FactoryKey, "Cancel"));
    assert!(says(&shown(Sample::StartsChat), "· starts this chat"));
    assert!(says(&shown(Sample::Unavailable), "Cursor Agent is not available"));
}

#[test]
fn a_list_on_its_way_keeps_the_place_of_its_rows() {
    let rt = shown(Sample::Loading);
    let list = at(&rt, "selector-list");
    let wait = rt.elements().into_iter().find(|e| e.role == "status" && e.path.starts_with(&list.path)).expect("the wait");
    assert_eq!(wait.label.as_deref(), Some("Loading Claude Code models…"));
    assert_eq!(wait.rect[3], 6.0 * 28.0 + 5.0);
}

#[test]
fn a_models_description_shows_under_the_pointer() {
    let rt = shown(Sample::Main);
    let row = at(&rt, "model-Opus 4.5-btn");
    assert_eq!((row.rect[3], row.help.as_deref()), (28.0, Some("Opus 4.5\n\nMost capable for hard work")));
    assert!(!says(&rt, "Most capable for hard work"));
}

#[test]
fn an_agents_badge_is_quiet() {
    let t = theme::tokens(theme::DEFAULT_FAMILY, true);
    fn draw(_: &(), _: &mut rune::Cx<()>) -> El {
        let t = theme::tokens(theme::DEFAULT_FAMILY, true);
        let tab = model::selector::tabs::AgentTab { config_id: "a".into(), name: "Cursor".into(), config: None, entry: None };
        super::rows::agent_row(t, None, "row".into(), &tab, Some("Needs Node"), false, false, super::rows::Scale { touch: false, phone: false }, |_: &mut (), _| {})
    }
    let mut rt = Runtime::new((), draw, (280.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Needs Node")).expect("the badge");
    let pill = rt.elements().into_iter().find(|e| Some(e.path.as_str()) == words.path.rsplit_once('/').map(|p| p.0)).expect("its pill");
    assert_eq!((pill.fill, words.text_color), (t.colors.muted, Some(t.colors.muted_foreground)));
}

/// Turns the wheel over `list` until its end and says whether `last` came fully into view, which it was not before.
fn reaches_the_end(rt: &mut Runtime<S>, list: &str, last: &str) -> bool {
    let shown = |rt: &Runtime<S>| {
        let e = find(rt, last).unwrap_or_else(|| panic!("no {last}"));
        e.visible[3] >= e.rect[3] - 0.5 && bottom(e.rect) <= rt.window_viewport().1 && e.rect[3] > 0.0
    };
    assert!(!shown(rt), "{last} starts out of view, or the list is not long enough");
    let r = find(rt, list).unwrap_or_else(|| panic!("no {list}")).visible;
    for _ in 0..40 {
        rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.wheel(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, -200.0);
        rt.frame(0.016);
    }
    settle(rt);
    shown(rt)
}

/// An agent can offer more options than fit: the last one must be reachable, not cut off under the panel's edge.
#[test]
fn a_long_list_of_options_scrolls_to_its_last_one() {
    let mut rt = window(Sample::MoreOptions, (900.0, 600.0), 900.0);
    rt.state.change = |spec| {
        spec.rest_sections = (0..40)
            .map(|n| model::selector::ChoiceSection::Toggle { id: format!("o{n}"), option_id: format!("o{n}"), label: format!("Option {n}"), checked: false })
            .collect();
    };
    rt.invalidate();
    settle(&mut rt);
    assert!(reaches_the_end(&mut rt, "chat-options", "chat-opt-o39"));
}

/// An option can have more choices than the window has room for: the last one must be reachable (#608).
#[test]
fn a_long_list_of_choices_scrolls_to_its_last_one() {
    let mut rt = window(Sample::MoreOptions, (900.0, 600.0), 900.0);
    rt.state.change = |spec| {
        let choice = |n: usize| model::selector::OptionChoice { value: format!("v{n}"), name: format!("Choice {n}"), description: None, unavailable: false };
        spec.rest_sections = vec![model::selector::ChoiceSection::Radio {
            id: "style".into(),
            option_id: "style".into(),
            label: "Output style".into(),
            value: Some("v0".into()),
            choices: (0..60).map(choice).collect(),
        }];
    };
    rt.invalidate();
    settle(&mut rt);
    rt.state.flyout = Some("style".into());
    rt.invalidate();
    settle(&mut rt);
    assert!(reaches_the_end(&mut rt, "chat-opt-flyout-style", "chat-opt-flyout-style-style-v59"));
}
