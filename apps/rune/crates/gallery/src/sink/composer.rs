//! The composer in the states its shell has, drawn with the real view and hooks that do nothing.

use std::rc::Rc;

use model::compact::CompactPhase;
use rune::{El, TextEdit, col, row};
use theme::Tokens;
use ui::agent_icon::{AgentIconData, AgentIcons};
use ui::composer::connectors::{ConnectorRow, Connectors};
use ui::composer::controls::{ModeRow, ModeView, UsageView};
use ui::composer::field::insert_pill_at_caret;
use ui::composer::selector::samples::{self, Fields, Sample};
use ui::composer::selector::sheet::CompactView;
use ui::composer::view::{FOLLOW_UP, Foot, Hooks, PHONE_PLACEHOLDER, PLACEHOLDER, Place, Spec, composer};
use ui::composer::{Attachment, Pill};

use super::{cell, composer_notices, launcher};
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
    ("queue", 768.0),
    ("queue running", 768.0),
    ("resuming", 768.0),
    ("resuming draft", 768.0),
    ("resuming queue", 768.0),
    ("history", 768.0),
    ("context", 768.0),
    ("narrow", 368.0),
    ("launcher", 680.0),
    ("launcher, new worktree", 680.0),
    ("launcher, worktree", 680.0),
    ("launcher, detached", 680.0),
    ("launcher, computers", 680.0),
    ("launcher, repository", 680.0),
    ("launcher, quick", 680.0),
    ("launcher, starting", 680.0),
    ("launcher, crowded", 480.0),
    ("launcher, narrow", 368.0),
    ("phone launcher", 361.0),
    ("phone draft", 361.0),
    ("phone attachments", 361.0),
    ("phone suggestion", 361.0),
    ("phone resuming", 361.0),
    ("phone resuming draft", 361.0),
    ("phone resuming queue", 361.0),
];

pub fn section(c: &Ctx) -> El {
    let room = c.window.0.min(1240.0) - 64.0;
    let card = |name: &'static str, w: f32| cell(c.t, name, col().w(w.min(room)).child(state(c.t, &c.s.icons, name)));
    let strip = |name: &'static str| cell(c.t, name, col().w(768.0_f32.min(room)).child(composer_notices::strip(c.t, name)));
    row()
        .w_full()
        .flex_wrap()
        .gap(32.0)
        .children(STATES.iter().map(|&(name, w)| card(name, w)))
        .children(composer_notices::STATES.iter().map(|name| card(name, 768.0)))
        .children(composer_notices::STRIPS.iter().map(|name| strip(name)))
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
        "resuming draft" | "phone resuming draft" => TextEdit::new("Then run the typecheck"),
        "history" => TextEdit::new("Read the plan first"),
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
        "attachments" | "phone attachments" => vec![
            Attachment::Image { id: "a".into(), name: "screen.png".into(), mime_type: "image/png".into(), base64: String::new() },
            Attachment::FileEmbed { id: "b".into(), name: "handoff.md".into(), mime_type: "text/markdown".into(), text: String::new(), size: 14 * 1024 },
        ],
        _ => Vec::new(),
    };
    let busy = matches!(name, "running" | "queueing" | "queue running");
    let bypass = name == "near limit, bypass";
    let context = name == "context";
    let stopped = matches!(name, "stopped" | "signed out" | "interrupted");
    let resuming = name.contains("resuming");
    let queued = match name {
        "queue" | "queue running" => 2,
        "resuming queue" | "phone resuming queue" => 1,
        _ => 0,
    };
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
        one_row: !start && !narrow && edit.text.is_empty() && attachments.is_empty() && !(phone && (suggestion.is_some() || queued > 0)),
        narrow,
        busy,
        card_waits: false,
        locked: matches!(name, "read-only" | "launcher, starting"),
        disabled: matches!(name, "read-only" | "launcher, starting") || stopped,
        placeholder: match () {
            _ if suggestion.is_some() => String::new(),
            _ if stopped => "Resume the chat to send a message".into(),
            _ if name == "read-only" => "This older chat is read-only".into(),
            _ if name == "launcher, starting" => "Starting the chat…".into(),
            _ if busy => FOLLOW_UP.into(),
            _ if phone || narrow => PHONE_PLACEHOLDER.into(),
            _ => PLACEHOLDER.into(),
        },
        agent: Some("Opus 4.5".into()),
        agent_visual: Some(AgentIconData { agent_id: Some("claude-acp".into()), ..AgentIconData::default() }),
        agents: Vec::new(),
        agent_icons: Some(icons),
        agent_open: false,
        switch: None,
        selector,
        foot: match name {
            "launcher, quick" => Foot::Quick,
            _ if start || name == "phone launcher" => Foot::Launcher { branch: Some("dev".into()), workspace: Some(launcher::workspace(name)) },
            _ => Foot::Chat { worktree: Some("charming-hamilton".into()), branch: Some("claude/charming-hamilton-2al45c".into()) },
        },
        connectors: Connectors {
            rows: ["GitHub", "Notion", "Gmail"].map(|n| ConnectorRow { id: n.into(), name: n.into(), on: true, needs_sign_in: false, icon: None }).into(),
            disabled: name == "launcher, starting",
            ..Connectors::default()
        },
        thumbs: attachments.iter().map(|_| None).collect(),
        attachments: &attachments,
        attachment_hover: None,
        drop_active: name == "drop",
        menu: None,
        menu_in_page: true,
        add_open: false,
        skills_by_dollar: false,
        tools_open: false,
        skills: ui::composer::skills::Skills::default(),
        matched: None,
        queue: composer_notices::queue(queued),
        queue_open: true,
        queue_announcement: String::new(),
        queue_steer_joins_turn: (!resuming).then_some(true),
        resuming,
        history: (name == "history").then_some((2, 5)),
        strips: None,
        holds: false,
        suggestion,
        prompt: composer_notices::notice(t, name, phone).into_iter().collect(),
        mode: Some(ModeView {
            current: if bypass { "bypassPermissions" } else { "default" }.into(),
            modes: vec![mode("default", "Default"), mode("bypassPermissions", "Bypass Permissions")],
            agent_name: None,
            open: false,
            opencode: false,
            disabled: matches!(name, "read-only" | "launcher, starting"),
        }),
        usage: (bypass || context).then_some(UsageView {
            used: 168_000.0,
            size: 200_000.0,
            baseline: 16_000.0,
            open: context,
            compact: context.then_some(CompactView { phase: CompactPhase::Idle, blocked: false }),
            cost: context.then(|| "$1.84".to_owned()),
            per_turn: false,
            stale: false,
        }),
        cta: None,
        talk: None,
    };
    change(&mut spec);
    composer(t, spec, hooks)
}
