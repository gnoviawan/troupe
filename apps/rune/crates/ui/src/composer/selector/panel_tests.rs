//! The panel's layout, its states and what each press sends, over the sample data.

use std::rc::Rc;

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
fn the_hint_under_another_agents_models_wraps() {
    // #3166: the line ran out of the panel.
    let rt = shown(Sample::OtherAgent);
    let hint = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Choose a model to set Effort and Fast mode for Codex.")).expect("the hint");
    assert!(hint.rect[3] >= 32.0, "two lines: {:?}", hint.rect);
    assert_inside(&rt, Sample::OtherAgent);
}

#[test]
fn a_flyout_opened_in_a_split_pane_takes_presses_past_the_pane() {
    // #3118: the pane clipped the flyout, and the pane beside it covered it.
    let mut rt = window(Sample::Favorites, (1000.0, 900.0), 420.0);
    tap(&mut rt, "opt-style");
    let choice = at(&rt, "opt-flyout-style-style-Chatty");
    assert!(choice.rect[0] + choice.rect[2] / 2.0 > 420.0, "over the other pane: {:?}", choice.rect);
    tap(&mut rt, "opt-flyout-style-style-Chatty");
    assert_eq!(rt.state.acts.last(), Some(&SelectorAct::SetOption { option_id: "style".into(), value: "Chatty".into() }));
}

#[test]
fn the_list_shrinks_to_three_rows_before_the_middle_scrolls() {
    let sizes = |h: f32| {
        let rt = window(Sample::ManyModels, (900.0, h), 900.0);
        let surface = at(&rt, "agent-menu-content").rect;
        assert!(surface[1] >= 0.0 && bottom(surface) <= h, "{h}: {surface:?}");
        (at(&rt, "selector-list").rect[3], at(&rt, "account").rect, at(&rt, "selector-middle").rect)
    };
    let (list, account, middle) = sizes(1000.0);
    assert_eq!(list, 288.0, "at most 288 high");
    assert!(bottom(account) <= bottom(middle) + 0.5, "with everything under it in sight");
    let (list, account, middle) = sizes(700.0);
    assert!(list < 288.0 && list > 160.0, "a shorter window takes it from the list: {list}");
    assert!(bottom(account) <= bottom(middle) + 0.5, "and still shows the rest: {account:?} {middle:?}");
    let (list, account, middle) = sizes(480.0);
    assert_eq!(list, 160.0, "down to three rows");
    assert!(bottom(account) > bottom(middle), "then the middle scrolls");
}

#[test]
fn the_picked_row_is_filled_and_shows_its_star_and_the_others_on_hover() {
    let mut rt = shown(Sample::Main);
    assert!(at(&rt, "model-Opus 4.5").fill.a > 0.0);
    assert_eq!(at(&rt, "model-Sonnet 4.5").fill.a, 0.0);
    assert_eq!(at(&rt, "model-Opus 4.5-star").opacity, 1.0);
    assert_eq!(at(&rt, "model-Sonnet 4.5-star").opacity, 0.0);
    let r = at(&rt, "model-Sonnet 4.5").rect;
    rt.pointer_move(r[0] + 40.0, r[1] + 20.0);
    settle(&mut rt);
    assert_eq!(at(&rt, "model-Sonnet 4.5-star").opacity, 1.0);
    tap(&mut rt, "model-Sonnet 4.5-star");
    assert!(matches!(rt.state.acts.last(), Some(SelectorAct::ToggleFavorite { model_id, in_favorites: false, .. }) if model_id == "Sonnet 4.5"));
}

#[test]
fn favorites_and_models_share_one_list() {
    let rt = shown(Sample::Favorites);
    let list = at(&rt, "selector-list").path;
    let labels: Vec<String> = rt.elements().into_iter().filter(|e| e.path.starts_with(&list)).filter_map(|e| e.text).collect();
    let at_of = |w: &str| labels.iter().position(|l| l == w).unwrap_or_else(|| panic!("{w} in {labels:?}"));
    assert!(at_of("Favorites") < at_of("GPT-5.2-Codex") && at_of("GPT-5.2-Codex") < at_of("Claude Code"), "{labels:?}");
    assert_eq!(labels[at_of("GPT-5.2-Codex") + 1], "Codex", "another agent's favorite names its agent");
}

#[test]
fn a_model_missing_from_the_list_is_pinned_under_it() {
    let rt = shown(Sample::PinnedModel);
    assert!(says(&rt, "Current model"));
    let row = at(&rt, "pinned-row");
    assert!(row.fill.a > 0.0 && row.rect[1] >= bottom(at(&rt, "selector-list").rect));
    assert!(find(&shown(Sample::Main), "chat-pinned-row").is_none());
}

#[test]
fn the_search_shows_only_results_with_their_agents_and_a_count() {
    let rt = shown(Sample::Search);
    assert_eq!(at(&rt, "selector-count").text.as_deref(), Some("5"));
    let part = |p: &str| find(&rt, &format!("{KEY}-{p}"));
    for gone in ["selector-tabs", "account", "opt-thinking", "pinned-row"] {
        assert!(part(gone).is_none(), "{gone} waits for the search to end");
    }
    assert!(find(&rt, "selector-context-summary").is_none());
    assert_eq!(at(&rt, "search-own-Sonnet 4.5-btn").label.as_deref(), Some("Sonnet 4.5 · Claude Code"));
    assert_eq!(at(&rt, &format!("search-other-{}-Sonnet 4.5-btn", samples::DROID)).label.as_deref(), Some("Sonnet 4.5 · Factory Droid"));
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
fn a_busy_chat_asks_under_the_list_and_keeps_its_question_in_sight() {
    let mut rt = shown(Sample::Busy);
    assert!(at(&rt, "other-GPT-5.2-Codex").fill.a > 0.0, "the model it asks about is marked");
    assert!(at(&rt, "busy").rect[1] >= bottom(at(&rt, "selector-list").rect));
    assert!(says(&rt, "Claude Code is working on a turn."));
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
fn the_account_row_shows_name_pin_and_usage_and_warns_on_the_chip() {
    let rt = shown(Sample::Main);
    assert!(says(&rt, "Work") && says(&rt, "5h 42%"));
    assert!(find(&rt, "account-dot").is_none(), "no dot on the chip while all is well");
    let t = theme::tokens(theme::DEFAULT_FAMILY, true);
    let rt = shown(Sample::AccountWarning);
    let reading = find(&rt, "reading-0").expect("the reading");
    assert_eq!((reading.text.as_deref(), reading.text_color), (Some("5h 86%"), Some(t.colors.warning)));
    assert_eq!(find(&rt, "account-dot").expect("the chip's dot").fill, t.colors.warning);
    assert!(at(&rt, "agent").label.is_some_and(|l| l.contains("this chat only")), "and says why");
    for hidden in [Sample::OtherAgent, Sample::NoOptions, Sample::KeepsAgent, Sample::MoreAgents, Sample::Setup] {
        assert!(find(&shown(hidden), "chat-account").is_none(), "{hidden:?}");
    }
}

#[test]
fn the_account_row_opens_the_list_and_every_row_of_it_works() {
    let mut rt = shown(Sample::Main);
    tap(&mut rt, "account");
    assert!(find(&rt, "chat-selector-search").is_none(), "the list takes the panel's place");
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
    assert!(find(&rt, "chat-selector-search").is_some());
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
    let row = |highlight: usize| {
        let mut rt = shown(Sample::Search);
        let change: fn(&mut SelectorSpec<'_>) = match highlight {
            0 => |spec| (spec.model_value, spec.highlight) = (Some("Sonnet 4.5".to_owned()), 0),
            _ => |spec| (spec.model_value, spec.highlight) = (Some("Sonnet 4.5".to_owned()), 1),
        };
        rt.update(|s, _| s.change = change);
        settle(&mut rt);
        at(&rt, "search-own-Sonnet 4.5").fill.a
    };
    assert!(row(0) > row(1) + 0.02 && row(1) > 0.0, "{} {}", row(0), row(1));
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
fn no_agent_name_is_cut_in_the_tabs() {
    let whole = |rt: &Runtime<S>, case: &str| {
        let strip = at(rt, "selector-tabs");
        let inside: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| e.path.starts_with(&strip.path) && !e.exiting).collect();
        let more = at(rt, "tab-more").rect;
        assert!(more[0] + more[2] <= strip.rect[0] + strip.rect[2] + 0.5, "{case}: the last tab leaves the row");
        for name in inside.iter().filter(|e| e.text.is_some()) {
            assert!(!name.text_cut, "{case}: {:?} is cut", name.text);
        }
    };
    for sample in Sample::ALL {
        let rt = shown(sample);
        if find(&rt, "chat-selector-tabs").is_some() {
            whole(&rt, &format!("{sample:?}"));
        }
    }
    let rt = window(Sample::LongName, (400.0, 900.0), 400.0);
    whole(&rt, "a narrow pane");
    for shown in [samples::CLAUDE, samples::GEMINI] {
        assert!(find(&rt, &format!("chat-tab-{shown}")).is_some(), "the chat's agent and the viewed one stay");
    }
    assert!(find(&rt, &format!("chat-tab-{}", samples::DROID)).is_none(), "the rest wait in More agents");
}

#[test]
fn a_name_too_long_for_the_row_is_cut_and_the_chats_agent_keeps_its_own() {
    fn draw(fields: &Fields, _: &mut rune::Cx<Fields>) -> El {
        let mut spec = samples::spec(Sample::LongName, KEY, fields);
        for tab in &mut spec.projection.tabs.visible {
            if tab.config_id == samples::GEMINI {
                tab.name = "An agent whose name alone is wider than the panel it sits in".to_owned();
            }
        }
        let act: SelectorHooks<Fields> = SelectorHooks {
            act: Rc::new(|_, _, _| {}),
            search_edit: Rc::new(|f| &mut f.search),
            api_key_edit: Rc::new(|f| &mut f.empty),
            gateway_url_edit: Rc::new(|f| &mut f.empty),
            gateway_key_edit: Rc::new(|f| &mut f.empty),
            factory_key_edit: Rc::new(|f| &mut f.empty),
        };
        col().child(col().w(340.0).child(selector_panel(theme::tokens(theme::DEFAULT_FAMILY, true), &spec, &act, &mut Vec::new())))
    }
    let mut rt = Runtime::new(Fields::of(Sample::LongName), draw, (600.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    let by = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let (strip, more) = (by("chat-selector-tabs").rect, by("chat-tab-more").rect);
    assert!(more[0] + more[2] <= strip[0] + strip[2] + 0.5, "More agents stays in the row");
    let cut = |words: &str| all.iter().find(|e| e.key.as_deref() == Some("name") && e.text.as_deref().is_some_and(|t| t.starts_with(words))).expect("the name").text_cut;
    assert!(cut("An agent"));
    assert!(!cut("Claude Code"));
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
    assert!(says(&shown(Sample::StartsChat), "Starts this chat on Codex."));
    assert!(says(&shown(Sample::Unavailable), "Cursor Agent is not available"));
}

#[test]
fn the_context_line_warns_as_it_nears_the_limit() {
    let c = &theme::tokens(theme::DEFAULT_FAMILY, true).colors;
    let mut rt = shown(Sample::Main);
    let ink = |rt: &Runtime<S>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("selector-context-words")).expect("the context line").text_color;
    assert_eq!(ink(&rt), Some(c.muted_foreground));
    let near: fn(&mut SelectorSpec<'_>) = |spec| spec.context_summary.as_mut().expect("a context").percent = 79.6;
    let full: fn(&mut SelectorSpec<'_>) = |spec| spec.context_summary.as_mut().expect("a context").percent = 100.0;
    for (change, want) in [(near, c.warning), (full, c.destructive)] {
        rt.update(|s, _| s.change = change);
        settle(&mut rt);
        assert_eq!(ink(&rt), Some(want));
    }
}

#[test]
fn one_wait_has_one_spinner() {
    let spinners = |sample| shown(sample).elements().into_iter().filter(|e| !e.exiting && e.loop_phase.is_some()).count();
    assert_eq!(spinners(Sample::Loading), 1);
}

#[test]
fn a_picked_models_detail_reads_on_its_fill() {
    let c = &theme::tokens(theme::DEFAULT_FAMILY, true).colors;
    let rt = shown(Sample::Main);
    let picked = rt.elements().into_iter().find(|e| e.fill == c.foreground.alpha(crate::overlay::menu::MENU_PICKED) && e.rect[3] == 44.0).expect("the picked model");
    let inks: Vec<_> = rt.elements().into_iter().filter(|e| e.text.is_some() && e.path.starts_with(&format!("{}/", picked.path))).filter_map(|e| e.text_color).collect();
    assert!(inks.len() >= 2 && inks.iter().all(|ink| *ink == c.foreground), "its name and its detail: {inks:?}");
}

#[test]
fn an_agents_badge_is_quiet() {
    let t = theme::tokens(theme::DEFAULT_FAMILY, true);
    fn draw(_: &(), _: &mut rune::Cx<()>) -> El {
        let t = theme::tokens(theme::DEFAULT_FAMILY, true);
        let tab = model::selector::tabs::AgentTab { config_id: "a".into(), name: "Cursor".into(), config: None, entry: None };
        super::rows::agent_row(t, None, "row".into(), &tab, Some("Needs Node"), false, false, false, |_: &mut (), _| {})
    }
    let mut rt = Runtime::new((), draw, (280.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Needs Node")).expect("the badge");
    let pill = rt.elements().into_iter().find(|e| Some(e.path.as_str()) == words.path.rsplit_once('/').map(|p| p.0)).expect("its pill");
    assert_eq!((pill.fill, words.text_color), (t.colors.muted, Some(t.colors.muted_foreground)));
}
