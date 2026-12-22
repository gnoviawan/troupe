//! The composer in the states its shell has, drawn with the real view and hooks that do nothing.

use std::rc::Rc;

use rune::{El, TextEdit, col, row};
use theme::Tokens;
use ui::agent_icon::{AgentIconData, AgentIcons};
use ui::composer::connectors::{ConnectorRow, Connectors};
use ui::composer::controls::{ModeRow, ModeView, UsageView};
use ui::composer::field::insert_pill_at_caret;
use ui::composer::selector::samples::{self, Fields, Sample};
use ui::composer::view::{FOLLOW_UP, Foot, Hooks, PHONE_PLACEHOLDER, PLACEHOLDER, Place, Spec, composer};
use ui::composer::{Attachment, Pill};

use super::{cell, launcher};
use crate::{Ctx, State};

/// Each state with the width it is drawn at.
pub const STATES: &[(&str, f32)] = &[
    ("empty", 768.0),
    ("draft", 768.0),
    ("pills", 768.0),
    ("attachments", 768.0),
    ("running", 768.0),
    ("queueing", 768.0),
    ("near limit, bypass", 768.0),
    ("suggestion", 768.0),
    ("drop", 768.0),
    ("read-only", 768.0),
    ("narrow", 368.0),
    ("launcher", 680.0),
    ("launcher, new worktree", 680.0),
    ("launcher, worktree", 680.0),
    ("launcher, detached", 680.0),
    ("launcher, computers", 680.0),
    ("launcher, repository", 680.0),
    ("launcher, quick", 680.0),
    ("launcher, starting", 680.0),
    ("launcher, narrow", 368.0),
    ("phone launcher", 361.0),
    ("phone draft", 361.0),
    ("phone suggestion", 361.0),
];

pub fn section(c: &Ctx) -> El {
    let room = c.window.0.min(1240.0) - 64.0;
    row().w_full().flex_wrap().gap(32.0).children(STATES.iter().map(|&(name, w)| cell(c.t, name, col().w(w.min(room)).child(state(c.t, &c.s.icons, name)))))
}

pub(super) fn hooks() -> Hooks<State> {
    let edit: Rc<dyn for<'a> Fn(&'a mut State) -> &'a mut TextEdit> = Rc::new(|s| &mut s.sink_draft);
    Hooks {
        edit,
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
        selector: super::selector::hooks(),
        account: Rc::new(|_, _, _| {}),
        attachment: Rc::new(|_, _| {}),
        queue: Rc::new(|_, _, _| {}),
        control: Rc::new(|_, _| {}),
        workspace: Rc::new(|_, _| {}),
        connectors: Rc::new(|_, _| {}),
    }
}

fn pills() -> TextEdit {
    let mut edit = TextEdit::new("").rich();
    for pill in [
        Pill::Command { name: "compact".into() },
        Pill::Skill { name: "review".into(), path: String::new() },
        Pill::File { display: "view.rs".into(), abs_path: "/w/view.rs".into() },
        Pill::Tool { id: "browser".into() },
        Pill::Canvas { label: "Composer Card".into(), ids: vec!["1".into()] },
        Pill::Conversation { title: "Port the queue".into(), session_id: "s".into() },
        Pill::Note { title: "Release notes".into(), note_id: "n".into() },
    ] {
        insert_pill_at_caret(&mut edit, &pill);
    }
    edit
}

/// The composer in one of [`STATES`].
pub fn state(t: &'static Tokens, icons: &AgentIcons, name: &str) -> El {
    let edit = match name {
        "draft" | "phone draft" => TextEdit::new("Move the mode chip into the row under the card\nand keep the account chip"),
        "queueing" => TextEdit::new("Then check the foot row too"),
        "pills" => pills(),
        _ => TextEdit::new(""),
    };
    let key = format!("sink-composer-{}", name.replace([' ', ','], "-"));
    draw(t, icons, &key, name, &edit, &hooks(), |_| {})
}

/// [`state`] holding `edit`, with what `change` sets on it.
pub(super) fn draw(t: &'static Tokens, icons: &AgentIcons, key: &str, name: &str, edit: &TextEdit, hooks: &Hooks<State>, change: impl FnOnce(&mut Spec)) -> El {
    let start = name.starts_with("launcher");
    let place = match () {
        _ if name.starts_with("phone") => Place::Phone,
        _ if start => Place::Start,
        _ => Place::Chat,
    };
    let phone = place == Place::Phone;
    let narrow = name.ends_with("narrow");
    let suggestion = name.ends_with("suggestion").then(|| "Run the typecheck and commit the composer changes".to_owned());
    let attachments = match name {
        "attachments" => vec![
            Attachment::Image { id: "a".into(), name: "screen.png".into(), mime_type: "image/png".into(), base64: String::new() },
            Attachment::FileEmbed { id: "b".into(), name: "handoff.md".into(), mime_type: "text/markdown".into(), text: String::new(), size: 14 * 1024 },
        ],
        _ => Vec::new(),
    };
    let busy = matches!(name, "running" | "queueing");
    let bypass = name == "near limit, bypass";
    let fields = Fields::of(Sample::Main);
    let selector = (!phone).then(|| {
        let mut chip = samples::spec(Sample::Main, key, &fields);
        chip.open = false;
        chip.agent_icons = Some(icons);
        chip
    });
    let mode = |id: &str, name: &str| ModeRow { id: id.into(), name: name.into(), description: None };
    let mut spec = Spec {
        key: key.to_owned(),
        chat: !start && name != "phone launcher",
        edit,
        place,
        one_row: !start && !narrow && edit.text.is_empty() && attachments.is_empty() && !(phone && suggestion.is_some()),
        narrow,
        busy,
        disabled: matches!(name, "read-only" | "launcher, starting"),
        placeholder: match () {
            _ if suggestion.is_some() => String::new(),
            _ if name == "read-only" => "This older chat is read-only".into(),
            _ if name == "launcher, starting" => "Starting the chat…".into(),
            _ if busy => FOLLOW_UP.into(),
            _ if phone => PHONE_PLACEHOLDER.into(),
            _ => PLACEHOLDER.into(),
        },
        agent: Some("Opus 4.5".into()),
        agent_visual: Some(AgentIconData { agent_id: Some("claude-acp".into()), ..AgentIconData::default() }),
        agents: Vec::new(),
        agent_icons: Some(icons),
        agent_open: false,
        switch: None,
        selector,
        accounts: Vec::new(),
        foot: match name {
            "launcher, quick" => Foot::Quick,
            _ if start || name == "phone launcher" => Foot::Launcher { branch: Some("dev".into()), workspace: Some(launcher::workspace(name)) },
            _ => Foot::Chat { worktree: Some("charming-hamilton".into()), branch: Some("claude/charming-hamilton-2al45c".into()) },
        },
        connectors: Connectors {
            rows: ["GitHub", "Notion", "Gmail"].map(|n| ConnectorRow { id: n.into(), name: n.into(), on: true, needs_sign_in: false, icon: None }).into(),
            ..Connectors::default()
        },
        thumbs: attachments.iter().map(|_| None).collect(),
        attachments: &attachments,
        attachment_hover: None,
        drop_active: name == "drop",
        menu: None,
        add_open: false,
        tools_open: false,
        matched: None,
        queue: Vec::new(),
        queue_open: false,
        queue_announcement: String::new(),
        queue_steer_joins_turn: false,
        history: None,
        suggestion,
        prompt: None,
        mode: Some(ModeView {
            current: if bypass { "bypassPermissions" } else { "default" }.into(),
            modes: vec![mode("default", "Default"), mode("bypassPermissions", "Bypass Permissions")],
            agent_name: None,
            open: false,
        }),
        usage: bypass.then_some(UsageView { used: 168_000.0, size: 200_000.0, baseline: 0.0, open: false, compact: None, cost: None }),
        cta: None,
    };
    change(&mut spec);
    composer(t, spec, hooks)
}
