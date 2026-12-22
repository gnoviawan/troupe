//! The composer's shell: what the card and the row under it hold in each state.

use std::rc::Rc;

use rune::{Env, Runtime, TextEdit};

use super::connectors::{ConnectorRow, Connectors};
use super::controls::{ModeRow, ModeView, UsageView};
use super::selector::SelectorHooks;
use super::queue::QueueRow;
use super::view::{AttachAct, Foot, Hooks, PLACEHOLDER, Place, Spec, composer};
use super::Attachment;

/// What a test varies; the rest is a chat in a worktree with a mode, connectors and a model.
pub(super) struct App {
    edit: TextEdit,
    place: Place,
    narrow: bool,
    busy: bool,
    attachments: Vec<Attachment>,
    mode: &'static str,
    used: f64,
    prompt: bool,
    removed: Vec<usize>,
    /// The slash or mention menu `menu_view_tests` draws on its own.
    pub(super) menu: Option<super::view::MenuView>,
    queue: Vec<&'static str>,
    steer: Option<bool>,
    resuming: bool,
    accounts: Vec<crate::composer::account_chip::AccountChipView>,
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
            prompt: false,
            removed: Vec::new(),
            menu: None,
            queue: Vec::new(),
            steer: Some(false),
            resuming: false,
            accounts: Vec::new(),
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
        field_width: Rc::new(|_, _, _| {}),
        paste: Rc::new(|_, _, _| false),
        pick: Rc::new(|_, _, _| {}),
        hover: Rc::new(|_, _| {}),
        back: Rc::new(|_, _| {}),
        add_menu: Rc::new(|_, _| {}),
        add_sheet: Rc::new(|_, _| {}),
        add: Rc::new(|_, _, _| {}),
        agent: Rc::new(|_, _| {}),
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
        account: Rc::new(|_, _, _| {}),
        attachment: Rc::new(|s, act| {
            if let AttachAct::Remove(n) = act {
                s.removed.push(n);
            }
        }),
        queue: Rc::new(|_, _, _| {}),
        control: Rc::new(|_, _| {}),
        workspace: Rc::new(|_, _| {}),
        connectors: Rc::new(|_, _| {}),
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
        disabled: false,
        placeholder: PLACEHOLDER.into(),
        agent: Some("Opus".into()),
        agent_visual: None,
        agents: Vec::new(),
        agent_icons: None,
        agent_open: false,
        switch: None,
        selector: None,
        accounts: s.accounts.clone(),
        foot: Foot::Chat { worktree: Some("charming".into()), branch: Some("claude/charming".into()) },
        connectors: Connectors { rows: (0..3).map(connector).collect(), ..Connectors::default() },
        attachments: &s.attachments,
        thumbs: s.attachments.iter().map(|_| None).collect(),
        attachment_hover: None,
        drop_active: false,
        menu: s.menu.clone(),
        add_open: false,
        tools_open: false,
        matched: None,
        queue: s.queue.iter().map(|q| QueueRow { id: (*q).into(), summary: (*q).into(), editable: true }).collect(),
        queue_open: true,
        queue_announcement: String::new(),
        queue_steer_joins_turn: s.steer,
        resuming: s.resuming,
        history: None,
        suggestion: None,
        prompt: s.prompt.then(|| rune::el().key("notice").w_full().h(40.0)).into_iter().collect(),
        mode: Some(ModeView {
            current: s.mode.into(),
            modes: vec![mode("default", "Default"), mode("bypassPermissions", "Bypass Permissions")],
            agent_name: None,
            open: false,
        }),
        usage: (s.used > 0.0).then_some(UsageView { used: s.used, size: 100.0, baseline: 0.0, open: false, compact: None, cost: None }),
        cta: None,
    };
    rune::col().child(rune::col().w(if s.narrow { 368.0 } else { 768.0 }).child(composer(theme::tokens("termul", true), spec, &hooks())))
}

fn draw(app: App) -> Runtime<App> {
    let mut rt = Runtime::new(app, view, (800.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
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
    assert_eq!(rect(&rt, "c-send")[2], 36.0);
}

#[test]
fn a_command_pill_reads_as_it_is_typed() {
    assert_eq!(super::Pill::Command { name: "compact".into() }.label(), "/compact");
}

#[test]
fn the_slash_menu_is_as_wide_as_the_card_and_clears_it() {
    let menu = super::view::MenuView { sections: Vec::new(), highlight: 0, title: None, crumb: String::new(), empty: "No commands match." };
    let rt = draw(App::showing(menu));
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
fn the_phones_foot_holds_its_account_chip_as_a_touch_target() {
    use crate::composer::account_chip::{AccountChipView, ChipDot};
    let chip = AccountChipView {
        provider: "codex",
        name: "Work".into(),
        chat_only: false,
        readings: Vec::new(),
        dot: ChipDot::Ok,
        aria: "Codex account: Work".into(),
        switching: false,
        open: false,
        heading: "Account for this chat".into(),
        rows: Vec::new(),
    };
    let rt = draw(App { place: Place::Phone, narrow: true, accounts: vec![chip], ..App::default() });
    assert_eq!(label(&rt, "c-account-codex").as_deref(), Some("Codex account: Work"));
    assert_eq!(rect(&rt, "c-account-codex")[3], 44.0);
    assert!(rect(&rt, "c-account-codex")[1] > rect(&rt, "c-card")[1], "in the row under the card");
}
