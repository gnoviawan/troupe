//! The "Import chats" dialog (`ImportChatsDialog.tsx`): the Agent select when more than
//! one agent is configured, the listing's state, the Select-all row and the chat list
//! with each row's run state and failure reason, and the footer's status and buttons.
//! On a phone the rows and buttons take the 44 px touch floor and 15 px text.

use model::import_chats::{self as rules, Phase, RowRun};
use rune::{El, col, icon, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::overlay::{Dialog, Select};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, Spinner};

use crate::State;
use crate::import_chats::{AGENT_SELECT, IMPORT_CHATS};

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).unwrap_or(&theme::icons::X)
}

/// Text sizes: desktop `text-xs` (12), phone 15.
#[derive(Clone, Copy)]
struct Metrics {
    phone: bool,
}

impl Metrics {
    fn text(self) -> f32 {
        if self.phone { 15.0 } else { 12.0 }
    }
    fn line(self) -> f32 {
        if self.phone { 20.0 } else { 16.0 }
    }
    fn row_h(self) -> f32 {
        if self.phone { 44.0 } else { 36.0 }
    }
}

fn muted(t: &Tokens, m: Metrics, key: &str, words: &str) -> El {
    text(words.to_owned())
        .key(key.to_owned())
        .font(sans(m.text(), 400.0, m.line()))
        .color(t.colors.muted_foreground)
        .wrap()
        .py(16.0)
}

/// The drawn box of a checkbox: off, on (a check) or mixed (a dash).
fn checkbox_mark(t: &Tokens, on: bool, mixed: bool) -> El {
    let c = &t.colors;
    let mark = row().w(16.0).h(16.0).radius(5.0).center().a11y_hidden();
    if on || mixed {
        mark.fill(c.primary_fill).child(
            icon(glyph(if on { "Check" } else { "Minus" }), 12.0).color(c.primary_foreground),
        )
    } else {
        mark.border(1.0, c.foreground.alpha(0.3))
    }
}

/// A row's left slot: its checkbox, or the run state of its chat.
fn row_mark(t: &Tokens, run: RowRun, selected: bool) -> El {
    match run {
        RowRun::InFlight => row().w(16.0).h(16.0).center().child(
            Spinner::new()
                .size(14.0)
                .decorative()
                .build(t.colors.muted_foreground, false),
        ),
        RowRun::Done => row().w(16.0).h(16.0).center().child(
            icon(glyph("Check"), 14.0)
                .color(t.colors.success)
                .role("img")
                .label("Imported"),
        ),
        _ => checkbox_mark(t, selected, false),
    }
}

fn session_row(s: &State, t: &Tokens, m: Metrics, session: &Value) -> El {
    let c = &t.colors;
    let chats = &s.import_ui.chats;
    let id = rules::session_id(session);
    let selected = chats.selected.contains(&id);
    let run = chats.row_run(&id);
    let error = chats.row_errors.get(&id);
    let title = rules::session_title(session);
    let time = rules::row_time(
        session,
        crate::ids::now_ms(),
        crate::automations_view::offset_min(),
    );
    let label = title.clone().unwrap_or_else(|| "Untitled chat".to_owned());
    let mut line = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(row_mark(t, run, selected))
        .child(
            text(label.clone())
                .font(sans(m.text(), 500.0, m.line()))
                .color(if title.is_some() {
                    c.foreground
                } else {
                    c.muted_foreground
                })
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if !time.is_empty() {
        line = line.child(
            text(time)
                .font(sans(m.text(), 400.0, m.line()))
                .color(c.muted_foreground),
        );
    }
    let mut option = col()
        .key(format!("import-chat-{id}"))
        .role("option")
        .label(label)
        .checked(selected)
        .focusable(true)
        .w_full()
        .min_h(m.row_h())
        .px(12.0)
        .py(8.0)
        .gap(2.0)
        .justify_center()
        .radius(8.0)
        .child(line);
    if let Some(error) = error {
        option = option
            .description(error.clone())
            .fill(c.destructive.alpha(0.06))
            .child(
                row()
                    .key("error")
                    .pl(28.0)
                    .gap(4.0)
                    .items_center()
                    .child(
                        icon(glyph("AlertCircle"), 12.0)
                            .color(c.destructive)
                            .a11y_hidden(),
                    )
                    .child(
                        text(error.clone())
                            .font(sans(m.text(), 400.0, m.line()))
                            .color(c.destructive)
                            .wrap()
                            .grow(1.0)
                            .min_w(0.0),
                    ),
            );
    } else if selected {
        option = option.fill(c.foreground.alpha(0.03));
    } else {
        option = option.hover(c.foreground.alpha(0.02));
    }
    match run {
        RowRun::Idle => option.on_press(move |s: &mut State| s.import_ui.chats.toggle(&id)),
        RowRun::Outside => option.opacity(0.5).disabled(true),
        _ => option.disabled(true),
    }
}

fn select_all(s: &State, t: &Tokens, m: Metrics, total: usize, agent_name: &str) -> El {
    let c = &t.colors;
    let chats = &s.import_ui.chats;
    let (on, mixed) = chats.all_state();
    let label = format!("All {agent_name} chats");
    let mut toggle = row()
        .key("import-chats-all")
        .role("checkbox")
        .label(label.clone())
        .checked(on)
        .focusable(true)
        .min_h(if m.phone { 44.0 } else { 32.0 })
        .min_w(0.0)
        .px(12.0)
        .gap(12.0)
        .radius(8.0)
        .items_center()
        .child(checkbox_mark(t, on, mixed))
        .child(
            text(label)
                .font(sans(m.text(), 500.0, m.line()))
                .color(c.foreground)
                .single_line()
                .truncate(),
        );
    toggle = if chats.importing {
        toggle.opacity(0.5).disabled(true)
    } else if on {
        toggle.on_press(|s: &mut State| s.import_ui.chats.clear_selection())
    } else {
        toggle.on_press(|s: &mut State| s.import_ui.chats.select_all())
    };
    row()
        .key("import-chats-all-row")
        .w_full()
        .padding(4.0)
        .pr(16.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .child(toggle)
        .child(
            text(format!("{total} in this folder"))
                .font(sans(m.text(), 400.0, m.line()))
                .color(c.muted_foreground),
        )
}

fn body(s: &State, t: &Tokens, m: Metrics, agent_name: &str) -> El {
    let c = &t.colors;
    let chats = &s.import_ui.chats;
    match &chats.phase {
        None | Some(Phase::Loading) => row()
            .key("import-chats-loading")
            .role("status")
            .py(24.0)
            .gap(8.0)
            .items_center()
            .child(
                Spinner::new()
                    .size(14.0)
                    .decorative()
                    .build(c.muted_foreground, false),
            )
            .child(
                text("Looking for chats…")
                    .font(sans(m.text(), 400.0, m.line()))
                    .color(c.muted_foreground),
            ),
        Some(Phase::Unsupported) => muted(
            t,
            m,
            "import-chats-unsupported",
            "This agent cannot list and load its chats, so there is nothing to import.",
        ),
        Some(Phase::Unavailable) => muted(
            t,
            m,
            "import-chats-unavailable",
            "The agent could not start. Check its configuration and try again.",
        ),
        Some(Phase::Error(message)) => col()
            .key("import-chats-error")
            .py(16.0)
            .gap(8.0)
            .items_start()
            .child(
                text(message.clone())
                    .role("alert")
                    .font(sans(m.text(), 400.0, m.line()))
                    .color(c.destructive)
                    .wrap(),
            )
            .child(
                Button::new("Try again")
                    .variant(ButtonVariant::Outline)
                    .size(if m.phone {
                        ButtonSize::Touch
                    } else {
                        ButtonSize::Xs
                    })
                    .build(t)
                    .key("import-chats-retry")
                    .on_press(|s: &mut State| s.import_retry()),
            ),
        Some(Phase::Ready { sessions, .. }) if sessions.is_empty() => muted(
            t,
            m,
            "import-chats-empty",
            "No chats to import. Every chat the agent keeps for this folder is already in your history.",
        ),
        Some(Phase::Ready { sessions, .. }) => {
            let list = col()
                .key("import-chats-list")
                .role("listbox")
                .label("Chats to import")
                .w_full()
                .max_h(288.0)
                .padding(4.0)
                .gap(2.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .children(sessions.iter().map(|session| session_row(s, t, m, session)));
            col()
                .key("import-chats-box")
                .w_full()
                .radius(12.0)
                .border(1.0, c.border)
                .child(select_all(s, t, m, sessions.len(), agent_name))
                .child(list)
        }
    }
}

fn footer(s: &State, t: &Tokens, m: Metrics) -> El {
    let c = &t.colors;
    let chats = &s.import_ui.chats;
    let size = if m.phone {
        ButtonSize::Touch
    } else {
        ButtonSize::Sm
    };
    let grow = |b: El| if m.phone { b.grow(1.0) } else { b };
    let mut status = row()
        .key("import-chats-status")
        .role("status")
        .min_w(0.0)
        .gap(8.0)
        .items_center();
    if chats.importing {
        status = status.child(
            Spinner::new()
                .size(12.0)
                .decorative()
                .build(c.muted_foreground, false),
        );
    }
    if let Some(words) = chats.footer_status() {
        status = status.child(
            text(words)
                .font(sans(m.text(), 400.0, m.line()))
                .color(c.muted_foreground),
        );
    }
    let buttons = if chats.importing {
        let stop = Button::new(if chats.stopping {
            "Stopping…"
        } else {
            "Stop import"
        })
        .variant(ButtonVariant::Outline)
        .size(size)
        .disabled(chats.stopping)
        .build(t)
        .key("import-chats-stop")
        .on_press(|s: &mut State| s.import_stop());
        row().gap(8.0).child(grow(stop))
    } else {
        let cancel = Button::new(if chats.summary.is_some() {
            "Close"
        } else {
            "Cancel"
        })
        .variant(ButtonVariant::Outline)
        .size(size)
        .build(t)
        .key("import-chats-cancel")
        .on_press(|s: &mut State| s.close(IMPORT_CHATS));
        let primary = Button::new(chats.primary_label())
            .size(size)
            .disabled(!chats.can_import())
            .build(t)
            .key("import-chats-import")
            .on_press(|s: &mut State| s.import_start());
        row().gap(8.0).child(grow(cancel)).child(grow(primary))
    };
    if m.phone {
        col()
            .key("import-chats-footer")
            .w_full()
            .gap(12.0)
            .child(status)
            .child(buttons.w_full())
    } else {
        row()
            .key("import-chats-footer")
            .w_full()
            .gap(12.0)
            .items_center()
            .justify_between()
            .child(status)
            .child(buttons)
    }
}

/// The dialog, when open.
pub fn build(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) {
    if !s.overlays.is_open(IMPORT_CHATS) {
        return;
    }
    let m = Metrics { phone };
    let c = &t.colors;
    let configs = s.import_configs();
    let config_id = s.import_config_id();
    let config_name = config_id
        .as_ref()
        .and_then(|id| configs.iter().find(|(c, _)| c == id))
        .map(|(_, name)| name.clone());
    let agent_name = config_name
        .clone()
        .unwrap_or_else(|| "the agent".to_owned());
    let mut dialog = Dialog::new(IMPORT_CHATS, rules::title(config_name.as_deref()))
        .description(rules::description(&agent_name));
    let mut select_layer = Vec::new();
    if configs.len() > 1 {
        let names: Vec<&str> = configs.iter().map(|(_, name)| name.as_str()).collect();
        let index = config_id
            .as_ref()
            .and_then(|id| configs.iter().position(|(c, _)| c == id));
        let select = Select::new(AGENT_SELECT, &names)
            .value(index)
            .label("Agent")
            .width(if phone { 280.0 } else { 462.0 })
            .touch(phone)
            .disabled(s.import_ui.chats.importing)
            .open(s.overlays.is_open(AGENT_SELECT))
            .on_open(|s: &mut State| s.overlays.open(AGENT_SELECT))
            .on_pick(|s: &mut State, i: usize| s.import_pick_agent(i))
            .on_close(|s: &mut State| s.close(AGENT_SELECT))
            .build(t, &mut select_layer);
        dialog = dialog.child(
            col()
                .key("import-chats-agent-field")
                .w_full()
                .gap(6.0)
                .child(
                    text("Agent")
                        .font(sans(m.text(), 500.0, m.line()))
                        .color(c.foreground),
                )
                .child(select),
        );
    }
    dialog = if config_id.is_none() {
        dialog.child(muted(
            t,
            m,
            "import-chats-no-agent",
            "Configure an agent first. Import reads the chats of a configured agent.",
        ))
    } else {
        dialog.child(body(s, t, m, &agent_name))
    };
    dialog
        .footer(footer(s, t, m))
        .open(true)
        .on_close(|s: &mut State| s.import_dismiss())
        .build(t, layer);
    layer.extend(select_layer);
}
