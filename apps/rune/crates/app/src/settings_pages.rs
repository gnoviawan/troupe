//! The bodies of the App Preferences pages this client draws: Preferences, Terminal, Agents
//! (the chat window and time limits), Keyboard shortcuts and About. Every control writes
//! `settings/app` through `model::settings`, as `useUpdateAppSetting` does.

use model::settings::{Event, IdleNote, Timeout, project};
use rune::{El, col, el, icon, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::overlay::Select;
use ui::settings::{Stepper, card, described, notice, setting, stepper, switch_row};
use ui::type_::{TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::{State, settings_shortcuts};

type Pick = fn(&mut State, usize);

pub fn page(s: &State, t: &'static Tokens, id: &str, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    match id {
        "terminal-profiles" => crate::settings_profiles::profiles_page(s, t),
        "skills" => crate::settings_profiles::skills_page(s, t, phone),
        crate::settings_subagents::PAGE => crate::settings_subagents::page(s, t, layer),
        crate::settings_accounts::PAGE => crate::settings_accounts::page(s, t, layer),
        crate::settings_mcp::PAGE => crate::settings_mcp::page(s, t, phone),
        crate::settings_browser::PAGE => crate::settings_browser::app_page(s, t, phone, layer),
        crate::settings_comu::PAGE => crate::settings_comu::app_page(s, t, phone),
        crate::settings_remote_access::PAGE => crate::settings_remote_access_view::page(s, t, phone, layer),
        model::privacy::PAGE => crate::settings_privacy::page(s, t, phone),
        model::settings::troupe_mcp::PAGE => crate::settings_troupe_mcp::page(s, t),
        "preferences" => preferences(s, t, phone, layer),
        "terminal" => terminal(s, t, phone, layer),
        "ai-agents" => agents(s, t, phone, layer),
        "shortcuts" => settings_shortcuts::shortcuts(s, t, phone),
        "experimental" => crate::client_switch::experimental_page(s, t),
        "about" => crate::settings_about::about(s, t, phone, layer),
        _ => Vec::new(),
    }
}

/// `SettingsSelect`: a menu of `options`, its trigger 240 wide.
pub(crate) fn select(
    s: &State,
    t: &'static Tokens,
    phone: bool,
    layer: &mut Vec<El>,
    (id, label): (&'static str, &str),
    options: &[&str],
    value: Option<usize>,
    pick: Pick,
) -> El {
    Select::new(format!("select-{id}"), options)
        .value(value)
        .label(label)
        .width(240.0)
        .height(32.0)
        .text_size(12.0)
        .touch(phone)
        .open(s.settings_ui.select == Some(id))
        .on_open(move |s: &mut State| s.open_select(id))
        .on_pick(move |s: &mut State, i| {
            s.close_select();
            pick(s, i);
        })
        .on_close(|s: &mut State| s.close_select())
        .build(t, layer)
}

pub(crate) fn select_raw(
    s: &State,
    t: &'static Tokens,
    phone: bool,
    layer: &mut Vec<El>,
    id: &'static str,
    label: &str,
    options: &[&str],
    value: Option<usize>,
    pick: impl Fn(&mut State, usize) + Clone + 'static,
) -> El {
    Select::new(format!("select-{id}"), options)
        .value(value)
        .label(label)
        .width(180.0)
        .height(32.0)
        .text_size(12.0)
        .touch(phone)
        .open(s.settings_ui.select == Some(id))
        .on_open(move |s: &mut State| s.open_select(id))
        .on_pick(move |s: &mut State, i| {
            s.close_select();
            pick(s, i);
        })
        .on_close(|s: &mut State| s.close_select())
        .build(t, layer)
}

fn toggle(
    s: &State,
    t: &Tokens,
    key: &'static str,
    label: &str,
    description: &str,
    setting_key: &'static str,
) -> El {
    let on = s.settings.get(setting_key) != &Value::Bool(false);
    switch_row(t, key, label, description, on, move |e| {
        e.on_press(move |s: &mut State| s.set_setting(setting_key, json!(!on)))
    })
}

fn number(s: &State, key: &str) -> Option<f64> {
    s.settings.get(key).as_f64()
}

/// Full or Light sync of the computers you are not working in. Desktop only: the browser
/// connects one computer at a time.
fn background_sync(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> El {
    described(
        t,
        "background-sync",
        "Other computers",
        "How computers you are not working in stay connected.",
        vec![],
        vec![card(
            t,
            "background-sync-card",
            vec![setting(
                t,
                "background-sync",
                "Background sync",
                "Full keeps each computer's projects, chats and terminals connected. Light connects their projects and chats, and a computer's terminals when you open it.",
                Some(select(
                    s,
                    t,
                    phone,
                    layer,
                    ("background-sync", "Background sync"),
                    &["Full", "Light"],
                    Some(usize::from(s.fleet.light_sync)),
                    |s, i| s.set_background_sync(i == 1),
                )),
            )],
        )],
    )
}

/// The Glass switch and its opacity. Light themes and the phone layout stay solid, so there the
/// controls keep their values and say why they are off.
fn glass_rows(s: &State, t: &'static Tokens, phone: bool) -> [El; 2] {
    use ui::glass::{OPACITY_MAX, OPACITY_MIN};
    let on = s.glass_setting();
    let usable = t.dark && !phone;
    let desktop = cfg!(any(target_os = "macos", target_os = "windows")) && !cfg!(target_arch = "wasm32");
    let about = if phone {
        "Not available on this screen size."
    } else if !t.dark {
        "Available with a dark theme."
    } else if desktop {
        "Show the blurred desktop through the window, and frost menus and dialogs."
    } else {
        "Frost menus, dialogs and the composer. The window itself stays solid here."
    };
    let toggle = ui::settings::switch_row_with(t, "glass", "Glass", about, on, !usable, move |e| {
        e.on_press(move |s: &mut State| s.set_setting(crate::glass::ON, json!(!on)))
    });
    let opacity = s.glass_opacity();
    let track = rune_kit::Slider::new("glass-opacity-slider", opacity as f32)
        .range(OPACITY_MIN as f32..=OPACITY_MAX as f32)
        .step(1.0)
        .keyboard_step(5.0)
        .label("Glass opacity")
        .hide_label()
        .value_text(format!("{opacity:.0}%"))
        .width(160.0)
        .control_size(if ui::pointer::coarse() { rune_kit::ControlSize::ExtraLarge } else { rune_kit::ControlSize::Small })
        .disabled(!(usable && on && desktop))
        .on_change(|s: &mut State, at: f32, done| {
            let at = f64::from(at).round();
            if done {
                s.glass.drag = None;
                s.set_setting(crate::glass::OPACITY, json!(at));
            } else {
                s.glass.drag = Some(at);
            }
        })
        .build(theme::kit(&t.family, t.dark));
    let value = text(format!("{opacity:.0}%")).font(TEXT_XS_MEDIUM).color(t.colors.foreground).single_line().a11y_hidden();
    let control = row().gap(12.0).items_center().child(track).child(row().w(36.0).justify_end().child(value));
    let about = if desktop { "How much of the desktop the window covers." } else { "Applies to the macOS and Windows apps." };
    [toggle, setting(t, "glass-opacity", "Glass opacity", about, Some(control))]
}

fn preferences(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let theme_name = s.tokens().name.clone();
    let change = Button::new("Change theme")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .key("change-theme")
        .on_press(|s: &mut State| s.change_theme_from_settings());
    let zoom = number(s, "uiZoomLevel").unwrap_or(1.0);
    let zoom_stepper = stepper(
        t,
        Stepper {
            key: "ui-zoom",
            label: "Interface zoom",
            value: format!("{}%", (zoom * 100.0).round()),
            decrement: "Decrease interface zoom",
            increment: "Increase interface zoom",
            at_min: zoom <= 0.5,
            at_max: zoom >= 3.0,
            at_reset: (zoom * 100.0).round() == 100.0,
            reset: Some("Reset to 100%"),
        },
        |key, e| {
            let next = match key {
                "ui-zoom-dec" => zoom - 0.1,
                "ui-zoom-inc" => zoom + 0.1,
                _ => 1.0,
            };
            let next = (next.clamp(0.5, 3.0) * 10.0).round() / 10.0;
            e.on_press(move |s: &mut State| s.set_setting("uiZoomLevel", json!(next)))
        },
    );
    let zoom_keys = if cfg!(target_arch = "wasm32") {
        "Alt+=, Alt+- and Alt+0"
    } else {
        "Ctrl+=, Ctrl+- and Ctrl+0"
    };
    let mut appearance_rows = vec![
        setting(t, "color-theme", "Theme", &theme_name, Some(change)),
        setting(
            t,
            "ui-zoom-row",
            "Interface zoom",
            &format!("Make everything larger or smaller, from 50% to 300%. {zoom_keys} also work."),
            Some(zoom_stepper),
        ),
    ];
    appearance_rows.extend(glass_rows(s, t, phone));
    let appearance = described(
        t,
        "appearance",
        "Appearance",
        "Theme, interface zoom, and window chrome.",
        vec![],
        vec![card(t, "appearance-card", appearance_rows)],
    );
    let (mut push_rows, push_notices) = crate::push_view::controls(s, t);
    let mut notification_rows = vec![
        toggle(
            s,
            t,
            "notify-needs-you",
            "Notify when an agent chat needs you",
            "An agent waits for your approval or an answer.",
            "notifyOnAgentChatNeedsYou",
        ),
        toggle(
            s,
            t,
            "notify-turn-finished",
            "Notify when an agent chat turn finishes",
            "A chat turn ends and nothing is queued.",
            "notifyOnAgentChatTurnFinished",
        ),
        toggle(
            s,
            t,
            "notify-terminal-idle",
            "Notify when a terminal agent finishes",
            "A long-running terminal tab goes quiet.",
            "notifyOnTerminalIdle",
        ),
    ];
    notification_rows.append(&mut push_rows);
    let mut notification_items = vec![card(t, "notifications-card", notification_rows)];
    notification_items.extend(push_notices);
    let notifications = described(
        t,
        "notifications",
        "Notifications",
        "Choose when Troupe alerts you in the background.",
        vec![],
        notification_items,
    );
    const DELAYS: [u64; 4] = [500, 1000, 2000, 5000];
    let delay = number(s, "editorAutoSaveDelayMs")
        .map(|d| d as u64)
        .filter(|d| DELAYS.contains(d))
        .unwrap_or(1000);
    let auto_save = if s.settings.bool("editorAutoSave") {
        DELAYS.iter().position(|d| *d == delay).map(|i| i + 1)
    } else {
        Some(0)
    };
    let editor = described(
        t,
        "editor",
        "Editor",
        "How edited files are written to disk.",
        vec![],
        vec![card(
            t,
            "editor-card",
            vec![setting(
                t,
                "editor-auto-save",
                "Auto save",
                "Save files after you stop typing. Files with changes save as soon as you turn it on.",
                Some(select(
                    s,
                    t,
                    phone,
                    layer,
                    ("editor-auto-save", "Auto save"),
                    &[
                        "Off",
                        "After 0.5 seconds",
                        "After 1 second",
                        "After 2 seconds",
                        "After 5 seconds",
                    ],
                    auto_save,
                    |s, i| {
                        if i == 0 {
                            s.set_setting("editorAutoSave", json!(false));
                            return;
                        }
                        s.set_setting("editorAutoSaveDelayMs", json!(DELAYS[i - 1]));
                        if !s.settings.bool("editorAutoSave") {
                            s.set_setting("editorAutoSave", json!(true));
                        }
                    },
                )),
            )],
        )],
    );
    let links = links_group(s, t, phone, layer);
    let colours = swatches(
        t,
        "Default project color",
        s.settings.str("defaultProjectColor"),
        phone,
        |s, colour| s.set_setting("defaultProjectColor", json!(colour)),
    );
    let new_projects = described(
        t,
        "new-projects",
        "New projects",
        "Defaults applied when you add a project.",
        vec![],
        vec![card(
            t,
            "new-projects-card",
            vec![setting(
                t,
                "default-project-color",
                "Default color",
                "New projects start with this color. You can change it per project.",
                Some(colours),
            )],
        )],
    );
    let mut page = vec![appearance, notifications];
    page.extend(links);
    page.push(editor);
    page.push(new_projects);
    if !cfg!(target_arch = "wasm32") {
        page.push(background_sync(s, t, phone, layer));
    }
    page
}

/// `LinksGroup`. The Troupe browser is the desktop app's, so the web client has no row.
fn links_group(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Option<El> {
    if crate::settings_about::is_web(s) {
        return None;
    }
    let mode = s.settings.str("linkOpenMode");
    let picked = Some(usize::from(mode == "troupe"));
    let click_key = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    let control = select(
        s,
        t,
        phone,
        layer,
        ("link-open-mode", "Open links in"),
        &["Default browser", "Troupe browser"],
        picked,
        |s, i| {
            s.set_setting(
                "linkOpenMode",
                json!(if i == 1 { "troupe" } else { "system" }),
            )
        },
    );
    Some(described(
        t,
        "links",
        "Links",
        "Control where links from chats and terminals open.",
        vec![],
        vec![card(
            t,
            "links-card",
            vec![setting(
                t,
                "link-open-mode",
                "Open links in",
                &format!(
                    "For links in chats, terminals, Markdown and files. In a terminal, {click_key}\u{2011}click a link."
                ),
                Some(control),
            )],
        )],
    ))
}

pub(crate) const COLOURS: [&str; 9] = [
    "blue", "purple", "pink", "red", "orange", "yellow", "green", "cyan", "gray",
];

/// `ColorSwatchGroup`: 24 px dots, the chosen one checked; `pick` stores a press. On touch each
/// dot sits in a 44 px hit area (`TOUCH_HIT_AREA_CLASS`), so the dots stand 20 px apart.
pub(crate) fn swatches(
    t: &Tokens,
    label: &str,
    chosen: &str,
    coarse: bool,
    pick: fn(&mut State, &'static str),
) -> El {
    let check = theme::icons::named("Check").expect("bundled icon");
    let mut group = row()
        .key("swatches")
        .role("radiogroup")
        .label(label.to_owned())
        .gap(if coarse { 0.0 } else { 8.0 })
        .shrink()
        .flex_wrap()
        .items_center();
    for colour in COLOURS {
        let name = format!("{}{}", colour[..1].to_uppercase(), &colour[1..]);
        let ink = ui::shell::project_color(t, colour);
        let mut dot = row()
            .key("dot")
            .w(24.0)
            .h(24.0)
            .radius(12.0)
            .items_center()
            .justify_center()
            .fill(ink);
        if colour == chosen {
            dot = dot.child(icon(check, 12.0).color(t.colors.background).a11y_hidden());
        }
        let hit = if coarse { 44.0 } else { 24.0 };
        let mut cell = row()
            .key(format!("swatch-{colour}"))
            .role("radio")
            .label(name)
            .checked(colour == chosen)
            .w(hit)
            .h(hit)
            .radius(hit / 2.0)
            .items_center()
            .justify_center()
            .focusable(true)
            .on_press(move |s: &mut State| pick(s, colour));
        if colour == chosen {
            // `data-[state=checked]:ring-2 ring-current ring-offset-2 ring-offset-card`: a 2 px
            // card-coloured gap, then a 2 px ring in the swatch's colour, drawn outside the
            // 24 px dot so the swatch's box does not grow.
            let offset = (hit - 32.0) / 2.0;
            cell = cell.child(
                el()
                    .key(format!("swatch-ring-{colour}"))
                    .absolute(offset, offset)
                    .size(32.0, 32.0)
                    .radius(16.0)
                    .fill(t.colors.card)
                    .border(2.0, ink)
                    .a11y_hidden(),
            );
        }
        group = group.child(cell.child(dot));
    }
    group
}

/// `SettingsDisclosure`: a card whose header row opens the rows under it. On a split page the
/// title and help sit in the left column and the header reads the summary, "Show options" or
/// "Hide options".
pub(crate) fn disclosure(
    s: &State,
    t: &Tokens,
    id: &'static str,
    title: &str,
    description: &str,
    summary: &str,
    rows: Vec<El>,
) -> El {
    disclosure_in(s, t, id, (title, description, summary), rows, ui::settings::split())
}

/// [`disclosure`] as a card only, its title in its header row, for a group's right column
/// that is already split (About → Server). Nesting the split there would put a second
/// heading column inside the first and shrink the card.
pub(crate) fn disclosure_card(s: &State, t: &Tokens, id: &'static str, title: &str, summary: &str, rows: Vec<El>) -> El {
    disclosure_in(s, t, id, (title, "", summary), rows, false)
}

fn disclosure_in(s: &State, t: &Tokens, id: &'static str, (title, description, summary): (&str, &str, &str), rows: Vec<El>, split: bool) -> El {
    let c = &t.colors;
    let open = s.settings_ui.open.contains(&id);
    let chevron =
        theme::icons::named(if open { "ChevronUp" } else { "ChevronDown" }).expect("bundled icon");
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0);
    if !split {
        words = words.child(
            text(title)
                .font(TEXT_XS_MEDIUM)
                .color(c.foreground),
        );
    }
    let line = match (open, split) {
        (false, _) if !summary.is_empty() => Some((summary, TEXT_XS)),
        (false, true) => Some(("Show options", TEXT_XS)),
        (true, true) => Some(("Hide options", TEXT_XS_MEDIUM)),
        _ => None,
    };
    if let Some((words_line, font)) = line {
        words = words.child(
            text(words_line)
                .font(font)
                .color(c.muted_foreground)
                .single_line()
                .truncate(),
        );
    }
    let head = row()
        .key(format!("{id}-head"))
        .role("button")
        .label(title.to_owned())
        .expanded(open)
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .focusable(true)
        .hover(c.foreground.alpha(0.03))
        .press(c.foreground.alpha(0.06))
        .child(words)
        .child(icon(chevron, 14.0).color(c.muted_foreground).a11y_hidden())
        .on_press(move |s: &mut State| s.toggle_disclosure(id));
    let mut all = vec![head];
    if open {
        all.extend(rows);
    }
    let body = card(t, id, all);
    if !split {
        return body;
    }
    let heading = ui::settings::split_heading(
        t,
        ui::settings::Heading {
            title,
            description,
            meta: "",
        },
        vec![],
    )
    .a11y_hidden();
    ui::settings::split_row(
        t,
        &format!("{id}-section"),
        title,
        heading,
        body.grow(1.0).min_w(0.0),
    )
}

fn terminal(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let c = &t.colors;
    let size = number(s, "terminalFontSize").unwrap_or(14.0);
    let font = stepper(
        t,
        Stepper {
            key: "terminal-font-size",
            label: "Font size",
            value: format!("{size} px"),
            decrement: "Decrease font size",
            increment: "Increase font size",
            at_min: size <= 10.0,
            at_max: size >= 24.0,
            at_reset: false,
            reset: None,
        },
        |key, e| {
            let next = if key.ends_with("-dec") {
                size - 1.0
            } else {
                size + 1.0
            }
            .clamp(10.0, 24.0);
            e.on_press(move |s: &mut State| s.set_setting("terminalFontSize", json!(next)))
        },
    );
    let line = |i: usize, words: &str| {
        text(words.to_owned())
            .key(format!("preview{i}"))
            .font(ui::type_::mono(size as f32, 400.0, (size * 1.2) as f32))
            .color(t.terminal.foreground)
            .single_line()
    };
    let preview = col()
        .key("terminal-preview")
        .role("figure")
        .label("Preview")
        .w_full()
        .px(16.0)
        .py(12.0)
        .fill(t.terminal.background)
        .child(line(0, "$ echo \"Hello, World!\""))
        .child(line(1, "Hello, World!"))
        .child(line(2, "$ ls -la"))
        .child(line(3, "drwxr-xr-x 5 user staff 160 Jan 11 10:00 ."));
    let text_group = described(
        t,
        "text",
        "Text",
        "Font size and live preview for terminal tabs.",
        vec![],
        vec![card(
            t,
            "text-card",
            vec![
                setting(
                    t,
                    "terminal-font-size-row",
                    "Font size",
                    "Terminal text size, from 10 to 24 px.",
                    Some(font),
                ),
                preview,
            ],
        )],
    );
    let stored = s.settings.str("defaultShell");
    let value = project::shell_value(stored, s.shells());
    let options = project::shell_options(&value, s.shells(), "System default");
    let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
    let chosen = options.iter().position(|o| o.value == value);
    let new_terminals = described(
        t,
        "new-terminals",
        "New terminals",
        "Default shell and accessibility behavior.",
        vec![],
        vec![card(
            t,
            "new-terminals-card",
            vec![
                setting(
                    t,
                    "default-shell",
                    "Default shell",
                    "A project can choose its own shell in Project settings.",
                    Some(select(
                        s,
                        t,
                        phone,
                        layer,
                        ("default-shell", "Default shell"),
                        &labels,
                        chosen,
                        |s, i| {
                            let stored = s.settings.str("defaultShell");
                            let value = project::shell_value(stored, s.shells());
                            let options =
                                project::shell_options(&value, s.shells(), "System default");
                            if let Some(picked) = options.get(i) {
                                s.set_setting(
                                    "defaultShell",
                                    json!(project::shell_from_value(&picked.value)),
                                );
                            }
                        },
                    )),
                ),
                {
                    let on = s.settings.bool("terminalScreenReaderMode");
                    switch_row(
                        t,
                        "terminal-screen-reader-mode",
                        "Screen reader mode",
                        "Makes terminal output readable by screen readers. Can repeat typed characters in some setups. Changes apply to new terminals.",
                        on,
                        move |e| {
                            e.on_press(move |s: &mut State| {
                                let next = !on;
                                log::info!(
                                    "[settings] terminal screen reader mode {}; applies to new terminals only",
                                    if next { "enabled" } else { "disabled" }
                                );
                                s.set_setting("terminalScreenReaderMode", json!(next));
                            })
                        },
                    )
                },
            ],
        )],
    );
    const BUFFERS: [(u64, &str); 5] = [
        (1000, "1,000 lines"),
        (5000, "5,000 lines"),
        (10000, "10,000 lines"),
        (25000, "25,000 lines"),
        (50000, "50,000 lines"),
    ];
    let buffer = number(s, "terminalBufferSize").unwrap_or(10000.0) as u64;
    let buffer_at = BUFFERS.iter().position(|(v, _)| *v == buffer);
    let refresh = s.settings.get("automaticCompletionRefresh") != &Value::Bool(false);
    // Rune draws one grid. The React renderer menu (Auto / WebGL / DOM) does not change it,
    // so the row is not shown. The stored `terminalRenderer` key is left as it is.
    let summary = format!(
        "{} · completion refresh {}",
        buffer_at.map_or_else(|| format!("{buffer} lines"), |i| BUFFERS[i].1.to_owned()),
        if refresh { "on" } else { "off" }
    );
    let advanced = disclosure(
        s,
        t,
        "terminal-advanced",
        "Advanced",
        "Scrollback history and command completions.",
        &summary,
        vec![
            setting(
                t,
                "terminal-scrollback",
                "Scrollback",
                "Lines kept in terminal history. More lines use more memory. Applies to new terminals.",
                Some(select(
                    s,
                    t,
                    phone,
                    layer,
                    ("terminal-scrollback", "Scrollback"),
                    &BUFFERS.map(|(_, l)| l),
                    buffer_at,
                    |s, i| {
                        s.set_setting("terminalBufferSize", json!(BUFFERS[i].0));
                    },
                )),
            ),
            switch_row(
                t,
                "terminal-automatic-completion-refresh",
                "Automatic completion refresh",
                "Updates command suggestions while you type. When off, press Tab to ask for suggestions. Applies immediately.",
                refresh,
                move |e| {
                    e.on_press(move |s: &mut State| {
                        s.set_setting("automaticCompletionRefresh", json!(!refresh))
                    })
                },
            ),
        ],
    );
    let _ = c;
    vec![text_group, new_terminals, advanced]
}

/// `formatAgentIdleWindow` and the option labels of each limit.
const IDLE: [(Option<u64>, &str); 6] = [
    (Some(900), "15 minutes"),
    (None, "30 minutes"),
    (Some(3600), "1 hour"),
    (Some(7200), "2 hours"),
    (Some(21600), "6 hours"),
    (Some(86400), "24 hours"),
];
const TURN_IDLE: [(Option<u64>, &str); 6] = [
    (None, "No limit"),
    (Some(300), "5 minutes"),
    (Some(600), "10 minutes"),
    (Some(900), "15 minutes"),
    (Some(1800), "30 minutes"),
    (Some(3600), "1 hour"),
];
const TURN: [(Option<u64>, &str); 6] = [
    (None, "No limit"),
    (Some(3600), "1 hour"),
    (Some(7200), "2 hours"),
    (Some(21600), "6 hours"),
    (Some(86400), "24 hours"),
    (Some(31_536_000), "1 year"),
];
const SESSION: [(Option<u64>, &str); 4] = [
    (None, "1 minute"),
    (Some(30), "30 seconds"),
    (Some(120), "2 minutes"),
    (Some(300), "5 minutes"),
];

fn secs(s: &State, key: &str) -> Option<u64> {
    s.settings.get(key).as_f64().map(|v| v as u64)
}

fn position(options: &[(Option<u64>, &str)], value: Option<u64>) -> Option<usize> {
    options.iter().position(|(v, _)| *v == value)
}

/// `formatLimit`: the plain words for a saved limit, `none` when nothing is saved.
fn limit_label(value: Option<u64>, none: &str) -> String {
    value.map_or_else(|| none.to_owned(), |v| model::settings::format_idle_window(v as f64))
}

/// The saved choice a limit's select shows: the 60-second host default is the "1 minute" row
/// (`acpSessionNewTimeoutSecs === 60 ? null : …`).
fn saved_limit(s: &State, timeout: Timeout) -> Option<u64> {
    let session = matches!(timeout, Timeout::SessionNewTimeout | Timeout::SessionReopenTimeout);
    secs(s, timeout.key()).filter(|v| !(session && *v == 60))
}

/// The options of a time limit and the row id it keeps in the search index.
fn limit_options(timeout: Timeout) -> &'static [(Option<u64>, &'static str)] {
    match timeout {
        Timeout::TurnIdleTimeout => &TURN_IDLE,
        Timeout::TurnTimeout => &TURN,
        Timeout::SessionNewTimeout | Timeout::SessionReopenTimeout => &SESSION,
    }
}

fn pinned_key(timeout: Timeout) -> &'static str {
    match timeout {
        Timeout::TurnIdleTimeout => "acp-turn-idle-note",
        Timeout::TurnTimeout => "acp-turn-note",
        Timeout::SessionNewTimeout => "acp-session-new-note",
        Timeout::SessionReopenTimeout => "acp-session-reopen-note",
    }
}

/// One time-limit row (`TimeoutRow`): the select for the saved choice. A pick writes
/// `settings/app` and sends the limit to the host.
fn limit_row(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>, timeout: Timeout, help: &str) -> El {
    let key = timeout.key();
    let options = limit_options(timeout);
    let pick: Pick = match timeout {
        Timeout::TurnIdleTimeout => |s, i| pick_limit(s, Timeout::TurnIdleTimeout, i),
        Timeout::TurnTimeout => |s, i| pick_limit(s, Timeout::TurnTimeout, i),
        Timeout::SessionNewTimeout => |s, i| pick_limit(s, Timeout::SessionNewTimeout, i),
        Timeout::SessionReopenTimeout => |s, i| pick_limit(s, Timeout::SessionReopenTimeout, i),
    };
    let labels: Vec<&str> = options.iter().map(|(_, l)| *l).collect();
    let control = select(s, t, phone, layer, (key, timeout.label()), &labels, position(options, saved_limit(s, timeout)), pick);
    setting(t, key, timeout.label(), help, Some(control))
}

#[cfg(test)]
pub(crate) fn pick_limit_for_tests(s: &mut State, timeout: Timeout, index: usize) {
    pick_limit(s, timeout, index);
}

fn pick_limit(s: &mut State, timeout: Timeout, index: usize) {
    let secs = limit_options(timeout)[index].0.map_or(Value::Null, |v| json!(v));
    log::info!("[settings] {} changed", timeout.key());
    s.settings_step(Event::SetTimeout(timeout, secs));
}

fn agents(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let idle = secs(s, "agentIdleWindowSecs").filter(|v| *v != 1800);
    let idle_select = select(
        s,
        t,
        phone,
        layer,
        ("agent-idle-window", "Close idle chats after"),
        &IDLE.map(|(_, l)| l),
        position(&IDLE, idle),
        |s, i| {
            let secs = IDLE[i].0.map_or(Value::Null, |v| json!(v));
            log::info!("[settings] agent idle window {secs}");
            s.settings_step(Event::SetAgentIdleWindow(secs));
        },
    );
    // `AcpAgentsSettings` heads the page, as in React.
    let available = crate::settings_agents::available(s, t, phone, layer);
    let mut chat_rows = vec![card(
        t,
        "chats-card",
        vec![
            setting(
                t,
                "agent-idle-window",
                "Close idle chats after",
                "A chat closes after you leave it this long. A running answer or a waiting question keeps it open.",
                Some(idle_select),
            ),
            toggle(
                s,
                t,
                "suggest-automations",
                "Suggest automations from repeated chats",
                "Offer to schedule something you ask on several days.",
                "suggestAutomations",
            ),
        ],
    )];
    match s.settings.idle_note() {
        IdleNote::Locked { secs } => {
            let words = format!(
                "Using {} from server setup. This menu applies after a restart without that setup.",
                model::settings::format_idle_window(*secs)
            );
            chat_rows.push(notice(t, "idle-window-note", &words));
        }
        IdleNote::Failed => chat_rows.push(notice(
            t,
            "idle-window-note",
            "Could not read the current time. Your choice is still saved.",
        )),
        IdleNote::Clear => {}
    }
    let chats = described(
        t,
        "chats",
        "Chats",
        "Idle cleanup and automation suggestions.",
        vec![],
        chat_rows,
    );
    // The four limits are the host's: each pick is saved in `settings/app` and sent to the host
    // (`POST /host/acp-time-limits`), where a `TROUPE_ACP_*` variable on the host still wins.
    let mut rows = vec![
        limit_row(s, t, phone, layer, Timeout::TurnIdleTimeout, "Cancel the answer after this long with no update."),
        limit_row(s, t, phone, layer, Timeout::TurnTimeout, "Stop an answer that is still writing."),
        limit_row(s, t, phone, layer, Timeout::SessionNewTimeout, "How long to wait for the agent to start."),
        limit_row(s, t, phone, layer, Timeout::SessionReopenTimeout, "How long to wait. A long chat can need more time."),
    ];
    if let Some(limits) = &s.settings_ui.time_limits {
        for (timeout, words) in limits.pinned_notes() {
            rows.push(notice(t, pinned_key(timeout), &words));
        }
    }
    let summary = format!(
        "Quiet answer {} · longest answer {} · new chat {} · saved chat {}",
        limit_label(secs(s, "acpTurnIdleTimeoutSecs"), "no limit"),
        limit_label(secs(s, "acpTurnTimeoutSecs"), "no limit"),
        limit_label(secs(s, "acpSessionNewTimeoutSecs"), "1 minute"),
        limit_label(secs(s, "acpSessionReopenTimeoutSecs"), "1 minute"),
    );
    let limits = disclosure(
        s,
        t,
        "agents-limits",
        "Advanced: time limits",
        "Response and startup timeouts for agent chats.",
        &summary,
        rows,
    );
    vec![available, chats, limits]
}
