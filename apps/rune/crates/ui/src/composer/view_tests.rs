//! The composer's shell: what the card and the row under it hold in each state.

use std::rc::Rc;

use rune::{Env, Runtime, TextEdit};

use super::connectors::{ConnectorRow, Connectors};
use super::controls::{ControlAct, ModeRow, ModeView, UsageView};
use super::selector::samples::{self, Fields};
use super::selector::{SelectorHooks, SelectorSpec};
use super::queue::QueueRow;
use super::view::{AttachAct, Foot, Hooks, PLACEHOLDER, Place, Spec, composer};
use super::Attachment;

/// What a test varies; the rest is a chat in a worktree with a mode, connectors and a model.
pub(super) struct App {
    edit: TextEdit,
    pub(super) place: Place,
    pub(super) narrow: bool,
    busy: bool,
    attachments: Vec<Attachment>,
    pub(super) mode: &'static str,
    pub(super) used: f64,
    pub(super) foot: Foot,
    /// The composer's width, where a test sets one.
    pub(super) width: Option<f32>,
    /// The model selector's sample data; without it the plain agent chip shows.
    pub(super) selector: Option<Fields>,
    prompt: bool,
    removed: Vec<usize>,
    opened: Vec<&'static str>,
    /// The slash or mention menu `menu_view_tests` draws on its own.
    pub(super) menu: Option<super::view::MenuView>,
    queue: Vec<&'static str>,
    steer: Option<bool>,
    resuming: bool,
    card_waits: bool,
    locked: bool,
    add_open: bool,
    panel_open: bool,
    history: bool,
}

impl Default for App {
    fn default() -> Self {
        App {
            edit: TextEdit::new(""),
            place: Place::Chat,
            narrow: false,
            busy: false,
            attachments: Vec::new(),
            mode: "default",
            used: 0.0,
            foot: Foot::Chat { worktree: Some("charming".into()), branch: Some("claude/charming".into()) },
            width: None,
            selector: None,
            prompt: false,
            removed: Vec::new(),
            opened: Vec::new(),
            menu: None,
            queue: Vec::new(),
            steer: Some(false),
            resuming: false,
            card_waits: false,
            locked: false,
            add_open: false,
            panel_open: false,
            history: false,
        }
    }
}

impl App {
    pub(super) fn showing(menu: super::view::MenuView) -> Self {
        App { menu: Some(menu), ..App::default() }
    }
}

pub(super) fn hooks() -> Hooks<App> {
    let edit: Rc<dyn for<'a> Fn(&'a mut App) -> &'a mut TextEdit> = Rc::new(|s| &mut s.edit);
    Hooks {
        edit: edit.clone(),
        send: Rc::new(|_, _| {}),
        cancel: Rc::new(|_, _| {}),
        changed: Rc::new(|_, _| {}),
        key: Rc::new(|_, _, _| false),
        history: Rc::new(|_, _, _| false),
        measured: Rc::new(|_, _, _| {}),
        paste: Rc::new(|_, _, _| false),
        pick: Rc::new(|_, _, _| {}),
        hover: Rc::new(|_, _| {}),
        back: Rc::new(|_, _| {}),
        add_menu: Rc::new(|s: &mut App, _| s.opened.push("c-add")),
        add_sheet: Rc::new(|_, _| {}),
        add: Rc::new(|_, _, _| {}),
        agent: Rc::new(|s: &mut App, _| s.opened.push("c-agent")),
        pick_agent: Rc::new(|_, _, _| {}),
        switch: Rc::new(|_, _, _| {}),
        selector: SelectorHooks {
            act: Rc::new(|_, _, _| {}),
            search_edit: edit.clone(),
            api_key_edit: edit.clone(),
            gateway_url_edit: edit.clone(),
            gateway_key_edit: edit.clone(),
            factory_key_edit: edit,
        },
        attachment: Rc::new(|s, act| {
            if let AttachAct::Remove(n) = act {
                s.removed.push(n);
            }
        }),
        queue: Rc::new(|_, _, _| {}),
        control: Rc::new(|s: &mut App, act| s.opened.push(if act == ControlAct::ModeMenu(true) { "c-mode" } else { "c-context" })),
        workspace: Rc::new(|_, _| {}),
        connectors: Rc::new(|s: &mut App, _| s.opened.push("c-connectors")),
    }
}

fn view(s: &App, _: &mut rune::Cx<App>) -> rune::El {
    let empty = s.edit.text.is_empty() && s.attachments.is_empty();
    let mode = |id: &str, name: &str| ModeRow { id: id.into(), name: name.into(), description: None };
    let connector = |n: usize| ConnectorRow { id: n.to_string(), name: format!("server {n}"), on: n < 2, needs_sign_in: false, icon: None };
    let spec = Spec {
        key: "c".into(),
        chat: true,
        edit: &s.edit,
        place: s.place,
        one_row: empty && !s.narrow,
        narrow: s.narrow,
        busy: s.busy,
        card_waits: s.card_waits,
        disabled: s.locked,
        locked: s.locked,
        placeholder: PLACEHOLDER.into(),
        agent: Some("Opus".into()),
        agent_visual: None,
        agents: Vec::new(),
        agent_icons: None,
        agent_open: false,
        switch: None,
        selector: s.selector.as_ref().map(|fields| SelectorSpec { open: s.panel_open, phone_sheet: s.place == Place::Phone, ..samples::spec(samples::Sample::Main, "c", fields) }),
        foot: s.foot.clone(),
        connectors: Connectors { rows: (0..3).map(connector).collect(), ..Connectors::default() },
        attachments: &s.attachments,
        thumbs: s.attachments.iter().map(|_| None).collect(),
        attachment_hover: None,
        drop_active: false,
        menu: s.menu.clone(),
        menu_in_page: false,
        add_open: s.add_open,
        skills_by_dollar: false,
        tools_open: false,
        skills: crate::composer::skills::Skills::default(),
        matched: None,
        queue: s.queue.iter().map(|q| QueueRow { id: (*q).into(), summary: (*q).into(), editable: true, left: false }).collect(),
        queue_open: true,
        queue_announcement: String::new(),
        queue_steer_joins_turn: s.steer,
        resuming: s.resuming,
        history: s.history.then_some((2, 5)),
        strips: None,
        holds: false,
        suggestion: None,
        prompt: s.prompt.then(|| rune::el().key("notice").w_full().h(40.0)).into_iter().collect(),
        mode: Some(ModeView {
            current: s.mode.into(),
            modes: vec![mode("default", "Default"), mode("acceptEdits", "Accept edits"), mode("bypassPermissions", "Bypass Permissions")],
            agent_name: None,
            open: false,
            opencode: false,
            disabled: s.locked,
        }),
        usage: (s.used > 0.0).then_some(UsageView { used: s.used, size: 100.0, baseline: 0.0, open: false, compact: None, cost: None, per_turn: false, stale: false }),
        cta: None,
        talk: None,
    };
    rune::col().child(rune::col().w(s.width.unwrap_or(if s.narrow { 368.0 } else { 768.0 })).child(composer(theme::tokens("termul", true), spec, &hooks())))
}

pub(super) fn draw(app: App) -> Runtime<App> {
    let mut rt = Runtime::new(app, view, (800.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

pub(super) fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
}

fn middle(rt: &Runtime<App>, key: &str) -> f32 {
    let [_, y, _, h] = rect(rt, key);
    y + h / 2.0
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn label(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label)
}

fn draft(text: &str) -> App {
    App { edit: TextEdit::new(text), ..App::default() }
}

#[test]
fn an_empty_prompt_shares_its_line_and_a_draft_gets_its_own() {
    let empty = draw(App::default());
    assert!((middle(&empty, "c-field") - middle(&empty, "c-send")).abs() < 1.0, "one line");
    assert_eq!(rect(&empty, "c-card")[3], 48.0, "a 32-point row in 8 points of padding");
    assert!(rect(&empty, "c-add")[0] < rect(&empty, "c-field")[0], "Add leads the line");

    let typed = draw(draft("hi"));
    assert!(rect(&typed, "c-field")[1] + 20.0 < rect(&typed, "c-send")[1], "the draft sits over the buttons");
}

#[test]
fn the_row_under_the_card_orders_its_chips() {
    let rt = draw(App { used: 40.0, ..App::default() });
    let xs = ["c-context", "c-agent", "c-mode", "c-connectors"].map(|k| rect(&rt, k)[0]);
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "context, model, mode, connectors: {xs:?}");
    let card = rect(&rt, "c-card");
    let foot = rect(&rt, "c-foot");
    assert_eq!((foot[1] - card[1] - card[3], foot[3]), (6.0, 32.0));
    assert!(texts(&rt).contains(&"charming · claude/charming".to_owned()));
    assert_eq!(label(&rt, "c-connectors").as_deref(), Some("Connectors, 2 on"));
    assert!(texts(&rt).contains(&"2".to_owned()), "the chip counts what is on");
}

#[test]
fn a_narrow_pane_moves_the_mode_into_the_card_and_drops_the_branch() {
    let rt = draw(App { narrow: true, ..App::default() });
    let card = rect(&rt, "c-card");
    assert!(middle(&rt, "c-mode") < card[1] + card[3], "the mode chip is in the card");
    assert!(rect(&rt, "c-field")[1] + 20.0 < rect(&rt, "c-send")[1], "the prompt keeps its own line");
    let shown = texts(&rt);
    assert!(shown.contains(&"charming".to_owned()) && !shown.iter().any(|t| t.contains("claude/")), "{shown:?}");
    let chips = rect(&rt, "c-foot-chips");
    assert!(chips[0] + chips[2] <= card[0] + card[2], "the chips stay inside the composer");
}

#[test]
fn a_running_turn_says_what_its_button_does() {
    let hint = |busy, text: &str, place| label_text(&draw(App { busy, place, ..draft(text) }), "c-send-hint");
    assert_eq!(hint(true, "", Place::Chat).as_deref(), Some("esc to stop"));
    assert_eq!(hint(true, "next", Place::Chat).as_deref(), Some("Sends after this turn"));
    assert_eq!(hint(false, "next", Place::Chat), None);
    assert_eq!(hint(true, "", Place::Phone), None, "a phone has no Esc key");
}

fn label_text(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

#[test]
fn a_mode_that_asks_nothing_warns_and_keeps_its_full_name() {
    let rt = draw(App { mode: "bypassPermissions", ..App::default() });
    assert_eq!(label(&rt, "c-mode").as_deref(), Some("Bypass"));
    assert_eq!(rect(&rt, "c-mode")[3], 24.0, "the warning pill");
    assert_eq!(rect(&draw(App::default()), "c-mode")[3], 28.0);
}

#[test]
fn the_context_chip_says_its_share_only_near_the_limit() {
    let percent = |used| texts(&draw(App { used, ..App::default() })).into_iter().find(|t| t.ends_with('%'));
    assert_eq!(percent(40.0), None);
    assert_eq!(percent(84.0).as_deref(), Some("84%"));
}

#[test]
fn a_file_tile_shows_its_size_and_goes_when_removed() {
    let file = |id: &str, name: &str| Attachment::FileEmbed { id: id.into(), name: name.into(), mime_type: "text/markdown".into(), text: String::new(), size: 14 * 1024 };
    let files = || vec![file("a", "handoff.md"), file("b", "plan.md")];
    let remove = |rt: &Runtime<App>| rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Remove plan.md")).expect("a remove button").rect;
    let phone = remove(&draw(App { attachments: files(), place: Place::Phone, ..App::default() }));
    assert_eq!((phone[2], phone[3]), (44.0, 44.0), "a finger's target");

    let mut rt = draw(App { attachments: files(), ..App::default() });
    let shown = texts(&rt);
    assert!(shown.contains(&"handoff.md".to_owned()) && shown.contains(&"14 KB".to_owned()), "{shown:?}");
    assert_eq!(rect(&rt, "c-attachment-0")[3], 56.0);
    assert!(rect(&rt, "c-attachment-0")[1] < rect(&rt, "c-field")[1], "over the prompt");
    let at = remove(&rt);
    let tile = rect(&rt, "c-attachment-1");
    assert!(at[0] > tile[0] + tile[2] / 2.0, "at the tile's end");
    let (x, y) = (at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.removed, vec![1]);
}

/// Six files with long names were six rows on a phone, and the talk was gone behind them.
#[test]
fn many_files_are_one_row_on_a_phone_and_lines_on_a_desktop() {
    let file = |n: usize| Attachment::FileEmbed {
        id: format!("f{n}"),
        name: format!("wholesale-orders-of-september-{n}.csv"),
        mime_type: "text/csv".into(),
        text: String::new(),
        size: 14 * 1024,
    };
    let files = || (0..6).map(file).collect::<Vec<_>>();
    let phone = draw(App { attachments: files(), place: Place::Phone, narrow: true, ..App::default() });
    let [_, top, _, height] = rect(&phone, "c-attachment-0");
    assert_eq!(rect(&phone, "c-attachment-5")[1], top, "one row");
    assert!(rect(&phone, "c-attachment-5")[2] > 150.0, "as wide as its name");
    assert!(rect(&phone, "c-attachments")[3] < height + 12.0);
    let desktop = draw(App { attachments: files(), ..App::default() });
    assert!(rect(&desktop, "c-attachment-5")[1] > rect(&desktop, "c-attachment-0")[1]);
}

#[test]
fn a_notice_docks_at_the_top_of_the_card() {
    let rt = draw(App { prompt: true, ..App::default() });
    let (card, notice) = (rect(&rt, "c-card"), rect(&rt, "notice"));
    assert_eq!((notice[0], notice[1], notice[2]), (card[0], card[1], card[2]), "flush with the card");
    assert!(notice[1] + notice[3] <= rect(&rt, "c-field")[1]);
}

#[test]
fn a_phone_keeps_only_the_model_under_the_card() {
    let rt = draw(App { place: Place::Phone, ..App::default() });
    let drawn = |key: &str| rt.presented(key).is_some();
    assert!(drawn("c-agent") && !drawn("c-mode") && !drawn("c-connectors"));
    assert_eq!(rect(&rt, "c-foot")[3], 36.0);
    assert_eq!(rect(&rt, "c-send")[2], 44.0, "the 36-point button's reach");
}

#[test]
fn a_command_pill_reads_as_it_is_typed() {
    assert_eq!(super::Pill::Command { name: "compact".into() }.label(), "/compact");
}

#[test]
fn the_slash_menu_is_as_wide_as_the_card_and_clears_it() {
    let menu = super::view::MenuView { sections: Vec::new(), highlight: 0, title: None, crumb: String::new(), empty: "No commands match." };
    let mut rt = Runtime::new(App::showing(menu), |s: &App, cx: &mut rune::Cx<App>| rune::col().pt(400.0).pl(20.0).child(view(s, cx)), (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus("c-field", false));
    rt.frame(0.016);
    rt.settle_all();
    let (menu, card) = (rect(&rt, "c-menu"), rect(&rt, "c-card"));
    assert_eq!((menu[0], menu[2]), (card[0], card[2]));
    assert_eq!(menu[1] + menu[3] + 12.0, card[1]);
}

#[test]
fn a_resuming_chat_waits_in_the_empty_field_and_still_sends_a_draft() {
    let find = |rt: &Runtime<App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    let rt = draw(App { resuming: true, ..App::default() });
    let line = find(&rt, "c-resuming").expect("Resuming chat… in the field");
    assert_eq!(line.label.as_deref(), Some("Resuming chat…"));
    assert_eq!(line.role, "status");
    assert!(!find(&rt, "c-send").expect("Send").focusable, "nothing to send");
    assert_eq!(rect(&rt, "c-row")[3], rect(&draw(App::default()), "c-row")[3], "the field keeps its height");

    let rt = draw(App { resuming: true, ..draft("hello") });
    assert!(find(&rt, "c-resuming").is_none());
    assert_eq!(label(&rt, "c-send-hint").as_deref(), Some("Resuming…"));
    assert!(find(&rt, "c-send").expect("Send").focusable);
}

#[test]
fn steer_shows_only_while_the_chat_can_take_a_prompt() {
    let queued = |steer, resuming| draw(App { queue: vec!["one", "two"], steer, resuming, ..App::default() });
    let shows = |rt: &Runtime<App>, key: &str| rt.presented(key).is_some();
    assert!(shows(&queued(Some(true), false), "c-queue-steer-0"));
    let waiting = queued(None, true);
    assert!(!shows(&waiting, "c-queue-steer-0"));
    assert!(shows(&waiting, "c-queue-edit-0") && shows(&waiting, "c-queue-remove-0"), "the text can still be taken back");
    assert_eq!(label(&waiting, "c-send-hint").as_deref(), Some("Sends when the chat is ready"));
}

#[test]
fn return_and_space_open_every_chip() {
    for press in [rune::Key::Enter, rune::Key::Text(" ".into())] {
        for chip in ["c-add", "c-context", "c-agent", "c-mode", "c-connectors"] {
            let mut rt = draw(App { used: 40.0, ..App::default() });
            rt.update(|_, tx| tx.focus(chip, true));
            rt.frame(0.016);
            rt.key(rune::KeyEvent { key: press.clone(), mods: rune::Mods::default() });
            rt.frame(0.032);
            assert_eq!(rt.state.opened, [chip], "{press:?}");
        }
    }
}

/// The rects of the elements labelled `labels`, on a touch pointer.
fn touch_rects(app: App, labels: &[&str]) -> Vec<[f32; 4]> {
    crate::pointer::sync_coarse(true);
    let rt = draw(app);
    crate::pointer::sync_coarse(false);
    let shown = rt.elements();
    labels.iter().map(|label| shown.iter().find(|e| e.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("no {label}")).rect).collect()
}

fn apart(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1]
}

#[test]
fn a_finger_opens_a_staged_picture_and_removes_it_at_its_corner() {
    let image = |id: &str, name: &str| Attachment::Image { id: id.into(), name: name.into(), mime_type: "image/png".into(), base64: String::new() };
    let app = App { attachments: vec![image("a", "one.png"), image("b", "two.png")], place: Place::Phone, ..App::default() };
    let at = touch_rects(app, &["one.png", "Remove one.png", "two.png", "Remove two.png"]);
    assert!(at.iter().all(|r| r[2] >= 44.0 && r[3] >= 44.0), "{at:?}");
    for (picture, remove) in [(at[0], at[1]), (at[2], at[3])] {
        assert!(remove[0] + remove[2] > picture[0] + picture[2] - 1.0 && remove[1] < picture[1], "the cross lies on the corner: {at:?}");
        assert!(remove[0] >= picture[0] + picture[2] / 2.0 && remove[1] + remove[3] <= picture[1] + picture[3] / 2.0, "it leaves the rest of the picture free: {at:?}");
    }
    assert!(apart(at[1], at[2]), "{at:?}");
}

#[test]
fn a_finger_reaches_each_action_of_a_queued_prompt() {
    let app = App { queue: vec!["next"], place: Place::Phone, ..App::default() };
    let at = touch_rects(app, &["1 queued", "Clear queue", "Steer: next", "Edit: next", "Remove from queue: next"]);
    for (n, a) in at.iter().enumerate() {
        assert!(a[2] >= 44.0 && a[3] >= 44.0 && at[n + 1..].iter().all(|b| apart(*a, *b)), "{at:?}");
    }
}

#[test]
fn a_phones_add_send_and_stop_are_44_point_targets_beside_the_field() {
    for (busy, end) in [(false, "Send message"), (true, "Cancel turn")] {
        let app = || App { busy, place: Place::Phone, ..App::default() };
        let at = touch_rects(app(), &["Add to chat", end]);
        let field = rect(&draw(app()), "c-field");
        for a in at {
            assert_eq!((a[2], a[3]), (44.0, 44.0));
            assert!(apart(a, field), "{a:?} over the field {field:?}");
        }
    }
}

#[test]
fn a_full_context_is_critical_where_the_phones_sheet_says_so() {
    let label = |used| label(&draw(App { used, ..App::default() }), "c-context").unwrap_or_default();
    assert!(!label(79.0).contains("limit"));
    assert!(label(80.0).ends_with("nearing the limit"));
    assert!(label(100.0).ends_with("at the limit"));
}

#[test]
fn a_narrow_foot_does_not_cut_a_fingers_targets() {
    let app = App { narrow: true, ..App::default() };
    crate::pointer::sync_coarse(true);
    let mut rt = draw(app);
    crate::pointer::sync_coarse(false);
    let [x, y, w, h] = rect(&rt, "c-connectors");
    assert_eq!(h, 44.0);
    rt.pointer_down(x + w / 2.0, y + 2.0);
    rt.pointer_up(x + w / 2.0, y + 2.0);
    rt.frame(0.016);
    assert_eq!(rt.state.opened, ["c-connectors"], "the top of its hit box, over the row");
}

/// What `key` draws on, or none.
fn fill(rt: &Runtime<App>, key: &str) -> rune::Color {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is not drawn")).fill
}

#[test]
fn stop_goes_quiet_while_a_card_waits_on_the_user() {
    let busy = |card_waits| draw(App { busy: true, card_waits, ..App::default() });
    let (alone, waiting) = (busy(false), busy(true));
    assert!(texts(&alone).contains(&"esc to stop".to_owned()));
    let ink = fill(&alone, "c-send");
    assert!((ink.r - ink.b).abs() > 0.1, "blue: {ink:?}");
    assert!(!texts(&waiting).contains(&"esc to stop".to_owned()), "Esc is the card's to name");
    let ink = fill(&waiting, "c-send");
    assert!((ink.r - ink.b).abs() < 0.01, "neutral, as the card has the one blue button: {ink:?}");
    assert_eq!(label(&waiting, "c-send").as_deref(), Some("Cancel turn"), "it still stops the turn");
}

#[test]
fn esc_is_not_offered_to_stop_while_it_closes_the_model_panel() {
    let fields = samples::Fields::of(samples::Sample::Main);
    let rt = draw(App { busy: true, panel_open: true, selector: Some(fields), ..App::default() });
    assert!(!texts(&rt).contains(&"esc to stop".to_owned()));
}

#[test]
fn a_locked_composer_offers_nothing_to_add_or_pick() {
    let mut rt = draw(App { locked: true, ..App::default() });
    for key in ["c-add", "c-mode"] {
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is not drawn"));
        assert!(e.disabled && !e.focusable, "{key} is off");
    }
    for key in ["c-add", "c-mode"] {
        let [x, y, w, h] = rect(&rt, key);
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
    }
    assert!(rt.state.opened.is_empty());
}

#[test]
fn the_add_menu_opens_at_its_button() {
    let app = App { add_open: true, ..App::default() };
    let mut rt = Runtime::new(app, |s: &App, cx: &mut rune::Cx<App>| rune::col().pt(400.0).pl(20.0).child(view(s, cx)), (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    let (menu, add) = (rect(&rt, "c-add-menu-menu"), rect(&rt, "c-add"));
    assert!((add[1] - menu[1] - menu[3] - 4.0).abs() <= 0.5, "just over the button: {menu:?} {add:?}");
    assert_eq!(menu[0], add[0], "flush with its edge");
    assert!(fill(&rt, "c-add").a > 0.0, "the button shows its menu is open");
}

#[test]
fn a_recalled_prompt_sits_close_under_its_place_in_the_history() {
    let mut app = draft("Read the plan first");
    app.history = true;
    let rt = draw(app);
    let (hint, field) = (rect(&rt, "c-history"), rect(&rt, "c-field"));
    assert!(field[1] - (hint[1] + hint[3]) <= 7.0, "{hint:?} {field:?}");
}

/// The queue's text starts on the field's own.
#[test]
fn a_queued_prompt_lines_up_with_the_field() {
    let rt = draw(App { queue: vec!["one"], ..App::default() });
    let queued = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("one")).expect("the row").rect;
    let number = rt.elements().iter().filter(|e| e.path.contains("c-queue")).map(|e| (e.key.clone(), e.text.clone(), e.rect)).collect::<Vec<_>>();
    assert_eq!(queued[0], 36.0, "{number:?}");
}

/// In a narrow pane the hint of an empty composer stays on one line and ends in an ellipsis; wrapped, it would make the
/// empty box several lines tall.
#[test]
fn an_empty_composers_hint_stays_on_one_line_in_a_narrow_pane() {
    for place in [Place::Chat, Place::Phone] {
        let empty = |width: f32| draw(App { place, narrow: true, width: Some(width), ..App::default() });
        let (wide, narrow) = (empty(700.0), empty(150.0));
        assert_eq!(rect(&narrow, "c-field")[3], rect(&wide, "c-field")[3], "{place:?}: the empty field is as tall as with room");
        let hint = narrow.elements().into_iter().find(|e| e.text.as_deref() == Some(PLACEHOLDER) && e.role != "textbox").expect("the hint");
        assert!(hint.text_cut, "{place:?}: the hint is cut");
    }
}

/// The space around the text looks like part of the field, so a press there starts typing.
#[test]
fn a_press_beside_the_text_focuses_the_field() {
    let mut rt = draw(draft("one line"));
    let (row, field) = (rect(&rt, "c-row"), rect(&rt, "c-field"));
    let x = if field[0] - row[0] > 1.0 { row[0] + (field[0] - row[0]) / 2.0 } else { row[0] + row[2] / 2.0 };
    let y = if field[0] - row[0] > 1.0 { row[1] + row[3] / 2.0 } else { row[1] + (field[1] - row[1]) / 2.0 };
    assert!(x < field[0] || y < field[1], "the press is outside the field: {row:?} {field:?}");
    assert!(!rt.elements().iter().any(|e| e.focused), "nothing has the focus yet");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some("c-field"));
}

#[test]
fn a_skill_pill_is_the_accent_and_a_command_pill_has_no_glyph_beside_its_slash() {
    let look = |pill: super::Pill| super::input::pill_look(theme::tokens("termul", true), &super::field::pill_id(&pill));
    let c = &theme::tokens("termul", true).colors;
    let command = look(super::Pill::Command { name: "compact".into() });
    assert!(command.icon.is_none() && command.ring.is_some());
    assert_eq!(command.fg, Some(c.foreground));
    let skill = look(super::Pill::Skill { name: "review".into(), path: String::new() });
    assert_eq!((skill.fg, skill.bg), (Some(c.primary), Some(c.primary.alpha(0.1))));
    assert_eq!(skill.icon.map(|icon| icon.name), Some("Sparkles"));
}
