use client::ws::Command;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::settings_view::{APP, RESET_ALL};
use crate::tests::{loaded, present, runtime_at, runtime_with, tap};

fn desktop() -> Runtime<State> {
    runtime_at((1280.0, 800.0))
}

fn focus(rt: &mut Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.focus(key.to_owned(), true));
    rt.frame(0.1);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

fn focus_shown(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .is_some_and(|e| e.focus_visible)
}

/// The `settings/app` records written, oldest first.
fn written(rt: &Runtime<State>) -> Vec<Value> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: WsRequestType::StoreWrite,
                payload,
                ..
            } if payload["key"] == "shared/lww/settings/app" => {
                Some(payload["value"]["data"].clone())
            }
            _ => None,
        })
        .collect()
}

fn open(rt: &mut Runtime<State>) {
    tap(rt, "rail-settings");
    assert_eq!(rt.state.overlays.top(), Some(APP));
    assert!(present(rt, "settings-page-preferences"));
}

/// #2484: React's rail moves focus with ArrowDown/ArrowRight and ArrowUp/ArrowLeft, wrapping
/// at either end, and never changes the selected page (`SettingsLayout.tsx`
/// `handleCategoryKeyDown`).
#[test]
fn arrow_keys_move_the_rail_focus_without_changing_the_page() {
    let mut rt = desktop();
    open(&mut rt);
    assert_eq!(rt.state.settings_page().id, "preferences");
    focus(&mut rt, "page-preferences");
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("page-terminal"));
    assert!(focus_shown(&rt, "page-terminal"), "the arrow-focused row draws its ring");
    press(&mut rt, Key::Right);
    assert_eq!(focused(&mut rt).as_deref(), Some("page-terminal-profiles"));
    assert!(focus_shown(&rt, "page-terminal-profiles"), "and keeps it on the next key");
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("page-terminal"));
    press(&mut rt, Key::Left);
    assert_eq!(focused(&mut rt).as_deref(), Some("page-preferences"));

    // The ends wrap: Up from the first page lands on the last, Down from it on the first.
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("page-about"));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("page-preferences"));
    assert_eq!(rt.state.settings_page().id, "preferences", "arrows move focus, not the selection");
}

/// The phone strip is the same rail, so the same keys move its focus.
#[test]
fn arrow_keys_move_the_phone_strip_focus_too() {
    let mut rt = runtime_at((390.0, 844.0));
    rt.update_if(|s, _| {
        s.open_settings(None);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    focus(&mut rt, "page-preferences");
    press(&mut rt, Key::Down);
    assert_eq!(focused(&mut rt).as_deref(), Some("page-terminal"));
    press(&mut rt, Key::Up);
    assert_eq!(focused(&mut rt).as_deref(), Some("page-preferences"));
}

#[test]
fn open_links_in_writes_link_open_mode() {
    let mut rt = desktop();
    open(&mut rt);
    assert!(
        present(&rt, "link-open-mode"),
        "the desktop preferences page draws the row"
    );
    assert!(!present(&rt, "translucent-rail") || cfg!(target_os = "macos"));
    tap(&mut rt, "select-link-open-mode-trigger");
    tap(&mut rt, "option1");
    assert_eq!(
        written(&rt).last().expect("a write")["linkOpenMode"],
        json!("troupe")
    );
}

#[test]
fn the_zoom_stepper_writes_the_whole_record_and_zooms_the_window() {
    let mut rt = desktop();
    open(&mut rt);
    tap(&mut rt, "ui-zoom-inc");
    let records = written(&rt);
    let last = records.last().expect("a write");
    assert_eq!(last["uiZoomLevel"], json!(1.1));
    assert_eq!(
        last["notifyOnTerminalIdle"],
        json!(true),
        "the whole record, as useUpdateAppSetting writes it"
    );
    assert!((rt.state.zoom.factor() - 1.1).abs() < 1e-6);
}

#[test]
fn a_page_switch_and_a_switch_row_write_their_setting() {
    let mut rt = desktop();
    open(&mut rt);
    tap(&mut rt, "notify-terminal-idle-switch");
    assert_eq!(
        written(&rt).last().expect("a write")["notifyOnTerminalIdle"],
        json!(false)
    );
    write_reply(&mut rt, json!({ "revision": 4, "merged": false }));
    tap(&mut rt, "page-terminal");
    assert!(present(&rt, "settings-page-terminal"));
    tap(&mut rt, "terminal-font-size-inc");
    assert_eq!(
        written(&rt).last().expect("a write")["terminalFontSize"],
        json!(15.0)
    );
}

#[test]
fn reset_waits_for_the_confirm_and_keeps_the_profiles() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.settings_step(model::settings::Event::UpdateSettings(
            serde_json::from_value(
                json!({ "colorTheme": "nord", "terminalProfiles": [{ "id": "p" }] }),
            )
            .expect("a map"),
        ));
        true
    });
    write_reply(&mut rt, json!({ "revision": 4, "merged": false }));
    open(&mut rt);
    tap(&mut rt, "page-about");
    // About includes Paired devices, Logs and Updates above Reset: scroll to the button.
    rt.update_if(|_, tx| {
        tx.scroll_into_view_in(crate::settings_search::PAGE_SCROLL, "reset-settings");
        true
    });
    for _ in 0..8 {
        rt.frame(0.05);
    }
    let before = written(&rt).len();
    tap(&mut rt, "reset-settings");
    assert_eq!(rt.state.overlays.top(), Some(RESET_ALL));
    assert_eq!(
        written(&rt).len(),
        before,
        "nothing resets before the confirm"
    );
    tap(&mut rt, "confirm");
    assert!(!rt.state.overlays.is_open(RESET_ALL));
    let last = written(&rt).last().cloned().expect("the reset's write");
    assert_eq!(last["colorTheme"], json!("termul"));
    assert_eq!(last["terminalProfiles"], json!([{ "id": "p" }]));
}

#[test]
fn an_idle_window_pick_posts_to_the_host_route() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.settings_step(model::settings::Event::SetAgentIdleWindow(json!(3600)));
        true
    });
    assert_eq!(rt.state.settings.get("agentIdleWindowSecs"), &json!(3600));
    assert_eq!(
        written(&rt).last().expect("a write")["agentIdleWindowSecs"],
        json!(3600)
    );
}

/// The `baseRevision` of each `settings/app` write, oldest first.
fn bases(rt: &Runtime<State>) -> Vec<Value> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: WsRequestType::StoreWrite,
                payload,
                ..
            } if payload["key"] == "shared/lww/settings/app" => {
                Some(payload["baseRevision"].clone())
            }
            _ => None,
        })
        .collect()
}

/// Answers the newest `settings/app` write with `reply`.
fn write_reply(rt: &mut Runtime<State>, reply: Value) {
    let call = rt
        .state
        .session.sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call {
                call,
                kind: WsRequestType::StoreWrite,
                payload,
                ..
            } if payload["key"] == "shared/lww/settings/app" => Some(*call),
            _ => None,
        })
        .expect("a settings write");
    rt.update_if(move |s, _| {
        s.apply(client::ws::Output::Reply {
            call,
            result: Ok(Some(reply.clone())),
        });
        true
    });
    rt.frame(0.016);
}

#[test]
fn quick_edits_write_one_at_a_time_and_the_last_one_lands() {
    let mut rt = desktop();
    open(&mut rt);
    tap(&mut rt, "page-terminal");
    tap(&mut rt, "terminal-font-size-inc");
    tap(&mut rt, "terminal-font-size-inc");
    tap(&mut rt, "terminal-font-size-inc");
    assert_eq!(
        written(&rt).len(),
        1,
        "the later edits wait for the first write's reply"
    );
    write_reply(
        &mut rt,
        json!({ "revision": 4, "merged": false, "value": { "_version": 1, "data": {} } }),
    );
    let records = written(&rt);
    assert_eq!(records.len(), 2, "the two waiting edits go as one write");
    assert_eq!(records[1]["terminalFontSize"], json!(17.0));
    assert_eq!(
        bases(&rt)[1],
        json!(4),
        "over the revision the first write made"
    );
    assert_eq!(rt.state.settings.get("terminalFontSize"), &json!(17.0));
}

#[test]
fn a_merged_reply_shows_what_the_host_kept() {
    let mut rt = desktop();
    open(&mut rt);
    tap(&mut rt, "ui-zoom-inc");
    let mut kept = written(&rt).last().cloned().expect("a write");
    kept["colorTheme"] = json!("nord");
    write_reply(
        &mut rt,
        json!({ "revision": 9, "merged": true, "value": { "_version": 1, "data": kept } }),
    );
    assert_eq!(
        rt.state.settings.get("colorTheme"),
        &json!("nord"),
        "another device's theme"
    );
    assert_eq!(
        rt.state.settings.get("uiZoomLevel"),
        &json!(1.1),
        "our zoom"
    );
    assert_eq!(
        written(&rt).len(),
        1,
        "adopting the merge writes nothing back"
    );
}

fn rect(rt: &Runtime<State>, path: &str) -> [f32; 4] {
    let (x, y) = rt
        .find(path)
        .unwrap_or_else(|| panic!("no element at {path}"));
    let leaf = path.rsplit('/').next().unwrap_or(path);
    rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some(leaf) && !e.exiting)
        .map(|e| e.rect)
        .find(|r| x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3])
        .unwrap_or_else(|| panic!("no rect for {path}"))
}

#[test]
fn a_wide_window_splits_each_group_into_a_heading_column_and_its_cards() {
    let mut rt = desktop();
    open(&mut rt);
    let column = rect(&rt, "settings-page-preferences");
    assert_eq!(
        column[2],
        1280.0 - 240.0 - 80.0,
        "the column takes the body up to 1080"
    );
    let head = rect(&rt, "appearance/split/head");
    let card = rect(&rt, "appearance/split/body");
    assert_eq!(head[2], 240.0, "a 240 px heading column");
    assert_eq!(
        card[0] - (head[0] + head[2]),
        32.0,
        "cards start 32 px to its right"
    );
    assert!((card[1] - head[1]).abs() < 1.0, "side by side");
    assert!(
        rt.find("appearance/split/head/description").is_some(),
        "the group's help shows"
    );
    assert!(
        !rt.find("appearance/rule").is_some(),
        "the first section has no hairline"
    );
    assert!(rt.find("notifications/rule").is_some(), "later sections do");
    tap(&mut rt, "page-about");
    assert!(
        rt.find("version/rule").is_none(),
        "About's first section on the desktop, Version, has no hairline"
    );
    assert!(rt.find("experimental/rule").is_some());
    assert!(rt.find("logs/rule").is_some());

    tap(&mut rt, "page-terminal");
    let words = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text.clone())
        .collect::<Vec<_>>();
    assert!(
        !words.iter().any(|w| w == "Show options"),
        "the advanced card shows its summary while closed"
    );
    tap(&mut rt, "terminal-advanced-head");
    let words = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text.clone())
        .collect::<Vec<_>>();
    assert!(
        words.iter().any(|w| w == "Hide options"),
        "open, the header says Hide options"
    );
}

#[test]
fn a_narrow_window_keeps_groups_stacked() {
    let mut rt = runtime_at((1000.0, 800.0));
    open(&mut rt);
    let head = rect(&rt, "appearance/head");
    let column = rect(&rt, "settings-page-preferences");
    assert_eq!(head[2], column[2], "the heading spans the 680 px column");
    assert!(!rt.find("notifications/rule").is_some());
}

#[test]
fn the_idle_window_note_follows_the_host_source() {
    let mut rt = desktop();
    open(&mut rt);
    tap(&mut rt, "page-ai-agents");
    let shown = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
    };
    assert!(
        shown(&rt)
            .iter()
            .any(|w| w.contains("A chat closes after you leave it this long"))
    );
    assert!(
        !shown(&rt)
            .iter()
            .any(|w| w.contains("The server applies this window"))
    );
    rt.update_if(|s, _| {
        s.settings_step(model::settings::Event::Loaded {
            read: model::settings::Read::Found(json!({ "appearanceMode": "dark" })),
            system_dark: true,
        });
        s.settings_step(model::settings::Event::IdleWindowRead(Ok(
            model::settings::IdleWindow {
                secs: 3600.0,
                source: "env".into(),
            },
        )));
        true
    });
    rt.frame(0.016);
    let locked = shown(&rt);
    assert!(
        locked
            .iter()
            .any(|w| w.contains("Using 1 hour from server setup")),
        "{locked:?}"
    );
    rt.update_if(|s, _| {
        s.settings_step(model::settings::Event::Loaded {
            read: model::settings::Read::Found(json!({ "appearanceMode": "dark" })),
            system_dark: true,
        });
        s.settings_step(model::settings::Event::IdleWindowRead(
            Err("offline".into()),
        ));
        true
    });
    rt.frame(0.016);
    assert!(
        shown(&rt)
            .iter()
            .any(|w| w.contains("Could not read the current time"))
    );
}

#[test]
fn the_terminal_page_lists_detected_shells_and_hides_the_renderer_row() {
    let mut rt = desktop();
    open(&mut rt);
    rt.update_if(|s, _| {
        s.settings_ui.shells = Some(vec![model::settings::project::Shell {
            name: "zsh".into(),
            path: "/bin/zsh".into(),
            display_name: "Zsh".into(),
        }]);
        true
    });
    tap(&mut rt, "page-terminal");
    assert!(
        !present(&rt, "terminal-renderer"),
        "Rune draws one grid, so the renderer row is absent"
    );
    tap(&mut rt, "select-default-shell-trigger");
    tap(&mut rt, "option1");
    assert_eq!(
        written(&rt).last().expect("a write")["defaultShell"],
        json!("/bin/zsh")
    );
}

#[test]
fn the_agents_page_keeps_the_suggest_switch_in_the_chats_card() {
    let mut rt = desktop();
    open(&mut rt);
    tap(&mut rt, "page-ai-agents");
    assert!(
        rt.find("chats/split/body/chats-card/suggest-automations")
            .is_some(),
        "the switch is a row of the Chats card"
    );
    assert!(
        rt.find("settings-available-agents/split/body/agents-filter")
            .is_some(),
        "the agent list sits in the Available agents section"
    );
    assert!(
        rt.find("settings-available-agents/rule").is_none(),
        "Available agents leads the page"
    );
}

fn shown(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref() == Some(words) || e.label.as_deref() == Some(words) || e.text.as_deref().is_some_and(|t| t.contains(words)))
}

/// The time limits are editable, as in React: the closed disclosure sums up the saved choices
/// and the open one has a select for each of the four.
#[test]
fn the_time_limits_are_editable_rows() {
    let mut rt = runtime_at((900.0, 800.0));
    open(&mut rt);
    tap(&mut rt, "page-ai-agents");
    assert!(
        shown(&rt, "Quiet answer no limit · longest answer no limit · new chat 1 minute · saved chat 1 minute"),
        "the closed disclosure sums up the limits"
    );
    assert!(!shown(&rt, "Set on the server."));
    tap(&mut rt, "agents-limits-head");
    for row in ["If an answer goes quiet", "Longest one answer", "Start a new chat", "Open a saved chat"] {
        assert!(shown(&rt, row), "a row for {row}");
    }
    for key in ["acpTurnIdleTimeoutSecs", "acpTurnTimeoutSecs", "acpSessionNewTimeoutSecs", "acpSessionReopenTimeoutSecs"] {
        assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.contains(&format!("select-{key}")))), "a select for {key}");
    }
}

/// A pick saves the choice in `settings/app` and asks the host to apply it; a quiet-answer
/// pick of 10 minutes is what `handleAcpTurnIdleTimeoutChange` stores.
#[test]
fn a_time_limit_pick_is_saved_and_pushed() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        crate::settings_pages::pick_limit_for_tests(s, model::settings::Timeout::TurnIdleTimeout, 2);
        crate::settings_pages::pick_limit_for_tests(s, model::settings::Timeout::SessionNewTimeout, 2);
        true
    });
    assert_eq!(rt.state.settings.get("acpTurnIdleTimeoutSecs"), &json!(600));
    assert_eq!(rt.state.settings.get("acpSessionNewTimeoutSecs"), &json!(120));
    // Writes go one at a time: the first pick's record is the one in flight.
    let first = written(&rt).first().cloned().expect("a write");
    assert_eq!(first["acpTurnIdleTimeoutSecs"], json!(600));
}

fn limits_reply(idle: Value) -> Value {
    json!({
        "turn": { "secs": null, "source": "default" },
        "turnIdle": idle,
        "sessionNew": { "secs": 60, "source": "default" },
        "sessionReopen": { "secs": 60, "source": "default" },
    })
}

/// The host's answer to a push names the limit its setup pins; the page says so, and says
/// nothing for limits the host leaves to the saved choice.
#[test]
fn a_limit_the_host_setup_pins_gets_a_note() {
    use crate::settings::IdleFetch;
    use model::settings::Timeout;
    let mut rt = runtime_at((900.0, 800.0));
    open(&mut rt);
    tap(&mut rt, "page-ai-agents");
    tap(&mut rt, "agents-limits-head");
    assert!(!shown(&rt, "from server setup"));
    rt.update_if(|s, _| {
        s.idle_replied(
            IdleFetch::LimitPush(Timeout::TurnIdleTimeout),
            Ok(limits_reply(json!({ "secs": 90, "source": "env" }))),
        );
        true
    });
    rt.frame(0.016);
    assert!(
        shown(&rt, "If an answer goes quiet: using 90 seconds from server setup. This menu applies after a restart without that setup."),
        "{:?}",
        rt.elements().iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>()
    );
    rt.update_if(|s, _| {
        s.idle_replied(
            IdleFetch::LimitPush(Timeout::TurnIdleTimeout),
            Ok(limits_reply(json!({ "secs": 600, "source": "setting" }))),
        );
        true
    });
    rt.frame(0.016);
    assert!(!shown(&rt, "from server setup"), "the note goes when the host uses the saved choice");
}

/// A view-only connection's push is refused: not an error, and the host is asked once what it
/// uses, however many of the four pushes were refused.
#[test]
fn a_refused_push_reads_the_limits_once() {
    use crate::settings::IdleFetch;
    use client::http::HttpError;
    use model::settings::Timeout;
    let mut rt = desktop();
    let refused = || HttpError::Refused { status: 403, code: "FORBIDDEN".into(), message: "view-only".into() };
    rt.update_if(|s, _| {
        for timeout in Timeout::ALL {
            s.idle_replied(IdleFetch::LimitPush(timeout), Err(refused()));
        }
        true
    });
    assert!(rt.state.settings_ui.time_limits_reading, "one read is out");
    rt.update_if(|s, _| {
        s.idle_replied(
            IdleFetch::LimitsRead,
            Ok(limits_reply(json!({ "secs": null, "source": "default" }))),
        );
        true
    });
    assert!(!rt.state.settings_ui.time_limits_reading);
    assert!(rt.state.settings_ui.time_limits.is_some());
    rt.update_if(|s, _| {
        s.idle_replied(IdleFetch::LimitsRead, Err(HttpError::Network("offline".into())));
        true
    });
    assert!(rt.state.settings_ui.time_limits.is_none(), "a failed read leaves no notes");
}

/// #2525 item 12: React disables Reset at 100% (`disabled={value === resetValue}`), keeps the
/// Auto save select at `text-xs` (12 px) and rings the chosen default-colour swatch.
#[test]
fn preferences_disable_reset_at_100_ring_the_default_colour_and_size_the_auto_save_select() {
    let mut rt = desktop();
    open(&mut rt);
    // Let the settings page's open fade finish: `ElementInfo::opacity` includes ancestors.
    for _ in 0..30 {
        rt.frame(1.0 / 30.0);
    }
    let reset = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("ui-zoom-reset"))
        .expect("the Reset button is drawn");
    assert!(!reset.focusable, "Reset is inert at 100%");
    assert!((reset.opacity - 0.4).abs() < 0.01, "and dimmed: {}", reset.opacity);
    tap(&mut rt, "ui-zoom-inc");
    let reset = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("ui-zoom-reset"))
        .expect("the Reset button still draws");
    assert!(reset.focusable, "a changed zoom enables Reset");
    tap(&mut rt, "ui-zoom-dec");
    let reset = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("ui-zoom-reset"))
        .expect("the Reset button still draws");
    assert!(!reset.focusable, "back at 100%, Reset is inert again");

    let trigger = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("select-editor-auto-save-trigger"))
        .expect("the Auto save select trigger is drawn");
    assert_eq!(trigger.rect[3], 32.0, "the trigger is h-8 (32 px), as SettingsSelect");
    let value = rt
        .elements()
        .into_iter()
        .find(|e| e.path.starts_with(&trigger.path) && e.text.is_some())
        .expect("the select trigger shows its value");
    assert_eq!(value.text_style.expect("text style").size, 12.0);

    let t = theme::tokens("termul", true);
    let ring = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("swatch-ring-blue"))
        .expect("the chosen swatch's ring is drawn");
    assert_eq!(ring.rect[2], 32.0, "a 2 px offset plus a 2 px ring around 24: {:?}", ring.rect);
    assert_eq!(ring.fill, t.colors.card, "the ring's offset reads as the card");
    assert_eq!(ring.border_color, Some(t.colors.project_blue), "the ring is the swatch's colour");
}

/// #2788 item 4: React's `SettingsSelect` is `h-8` (32 px) on a pointer and `pointer-coarse:h-11`
/// (44 px) on a phone; the desktop trigger must match the 32 px control it pairs with.
#[test]
fn a_settings_select_trigger_is_44_px_on_a_phone() {
    let mut s = loaded();
    s.open_settings(None);
    let rt = runtime_with(s, (390.0, 844.0));
    let trigger = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("select-editor-auto-save-trigger"))
        .expect("the Auto save select trigger is drawn");
    assert_eq!(trigger.rect[3], 44.0, "a phone keeps the 44 px touch trigger");
}

/// #2983: on the web client a wheel over the page background beside the settings column did
/// not scroll the page. The background is inside the page's scroll area, so it scrolls too.
#[test]
fn a_wheel_over_the_background_beside_the_column_scrolls_the_settings_page() {
    let mut rt = desktop();
    open(&mut rt);
    tap(&mut rt, "page-about");
    for _ in 0..4 {
        rt.frame(0.05);
    }
    let rect = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .map(|e| e.rect)
            .unwrap_or_else(|| panic!("{key} is drawn"))
    };
    let [vx, vy, _, vh] = rect(&rt, crate::settings_search::PAGE_SCROLL);
    let [cx, ..] = rect(&rt, "settings-page-about");
    assert!(cx - vx > 40.0, "the column leaves a margin to wheel over ({vx} .. {cx})");
    let scrolled = |rt: &Runtime<State>| rt.scroll_offset_f64(crate::settings_search::PAGE_SCROLL).map_or(0.0, |o| o.1);
    assert_eq!(scrolled(&rt), 0.0);

    rt.wheel(vx + (cx - vx) / 2.0, vy + vh / 2.0, -200.0);
    for _ in 0..4 {
        rt.frame(0.05);
    }
    assert!(scrolled(&rt) > 0.0, "the page scrolled under a wheel over its background");
}
