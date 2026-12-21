//! The project settings pages (`pages/project-settings/`): General, Shell, Environment variables
//! and Worktree symlinks, and the footer that holds Save and Discard while the draft is dirty.
//! Accounts and Browser are later units' pages. The window frame is `settings_view`.

use ui::overlay::FieldMenu as _;
use model::settings::project::{self, NO_SHELL};
use rune::{El, TextEdit, col, icon, row, text, text_input};
use theme::Tokens;
use ui::settings::{Tone, card, described, empty_state, group, setting, setting_stacked, toned_notice};
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

pub fn page(s: &State, t: &'static Tokens, id: &str, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    match id {
        "general" => general(s, t, phone),
        "shell" => shell(s, t, phone, layer),
        "env-vars" => env_vars(s, t, phone),
        "symlinks" => symlinks(s, t),
        crate::project_accounts::PAGE => crate::project_accounts::page(s, t, phone, layer),
        crate::settings_browser::PAGE => crate::settings_browser::project_page(s, t, phone, layer),
        crate::settings_comu::PAGE => crate::settings_comu::project_page(s, t, phone),
        _ => Vec::new(),
    }
}

/// `PANEL_FIELD_CLASS` at 32 px (44 px on touch), `font-mono` where the text is a path or a key.
pub(crate) fn field(t: &Tokens, edit: &TextEdit, label: String, placeholder: &str, code: bool, coarse: bool) -> El {
    let c = &t.colors;
    let font = match (code, coarse) {
        (true, true) => mono(16.0, 400.0, 24.0),
        (true, false) => mono(12.0, 400.0, 16.0),
        (false, true) => sans(16.0, 400.0, 24.0),
        (false, false) => sans(12.0, 400.0, 16.0),
    };
    text_input(edit, font)
        .single_line()
        .align_y(rune::Align::Center)
        .label(label)
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .h(if coarse { 44.0 } else { 32.0 })
        .py(if coarse { 9.0 } else { 7.0 })
        .px(10.0)
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border.alpha(0.6))
        .focus_within_ring(1.0, -1.0, c.focus_ring)
}

/// A `SettingsRow` that stacks under 35rem, as on a phone.
fn responsive(t: &Tokens, phone: bool, key: &str, label: &str, description: &str, control: El) -> El {
    if phone { setting_stacked(t, key, label, description, control) } else { setting(t, key, label, description, Some(control)) }
}

fn general(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let ui = &s.session.project_ui;
    let sized = |e: El| if phone { e.grow(1.0).min_w(0.0) } else { e.w(240.0) };
    let name = sized(field(t, &ui.name, "Name".into(), "", false, phone).key("project-name").on_edit_menu(|s: &mut State| &mut s.session.project_ui.name));
    let root = sized(field(t, &ui.path, "Root directory".into(), "", true, phone).key("project-root-directory").on_edit_menu(|s: &mut State| &mut s.session.project_ui.path));
    let browse = Button::new("Browse")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .build(t)
        .key("browse")
        .h(if phone { 44.0 } else { 32.0 })
        .on_press(|s: &mut State, tx: &mut rune::Tx| s.browse_folder(crate::new_project::PickFor::ProjectSettings, tx));
    let colours = crate::settings_pages::swatches(t, "Project color", &ui.color, phone, |s, colour| s.session.project_ui.color = colour.to_owned());
    let mut rows = vec![];
    if let Some(project) = s.settings_project() {
        rows.push(responsive(
            t,
            phone,
            "project-icon-row",
            "Icon",
            "PNG, JPG, WebP, SVG or ICO, up to 1 MB. Shown on every device.",
            icon_field(s, t, project, phone),
        ));
    }
    vec![described(
        t,
        "project",
        "Project",
        "Name, folder on disk, and how the sidebar marks it.",
        vec![],
        vec![card(
            t,
            "project-card",
            vec![
                responsive(t, phone, "project-name-row", "Name", "", name),
                responsive(t, phone, "project-root-row", "Root directory", "Changing it only affects new terminals.", row().key("root").gap(8.0).grow(1.0).items_center().child(root).child(browse)),
                responsive(t, phone, "project-color-row", "Color", "Marks this project in the sidebar.", colours),
            ]
            .into_iter()
            .chain(rows)
            .collect(),
        )],
    )]
}

/// `ProjectIconField`: the 40 px preview (the Rail's tile, with the draft name and colour),
/// Upload image… (Change… once a custom icon is set), Reset to default, and the inline error.
/// The icon applies at once on every device, not through the footer Save.
fn icon_field(s: &State, t: &'static Tokens, project: &model::projects::Project, phone: bool) -> El {
    let ui = &s.session.project_ui;
    let custom = crate::project_custom_icons::is_custom(project);
    let height = if phone { 44.0 } else { 32.0 };
    let preview = crate::project_icons::tile(s, t, crate::project_icons::data_uri(project), &ui.name.text, &ui.color, 40.0).key("project-icon-preview");
    let upload = Button::new(if custom { "Change…" } else { "Upload image…" })
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
        .disabled(ui.icon_busy)
        .build(t)
        .key("project-icon-upload")
        .h(height)
        .on_press(|s: &mut State, tx: &mut rune::Tx| s.project_icon_upload(tx));
    // The buttons wrap rather than run past the card when the row is narrow.
    let mut buttons = row().key("project-icon-actions").flex_wrap().min_w(0.0).gap(8.0).items_center().child(preview).child(upload);
    if custom {
        buttons = buttons.child(
            Button::new("Reset to default")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .disabled(ui.icon_busy)
                .build(t)
                .key("project-icon-reset")
                .h(height)
                .on_press(|s: &mut State| s.project_icon_reset()),
        );
    }
    // At least the 240 px of the fields above, growing to fit Reset to default.
    let mut field = col().key("project-icon-field").gap(6.0).child(buttons);
    // On the phone the field takes the card's width (the buttons row stretches to it, so it can
    // wrap); on the desktop it sizes to its content.
    field = if phone { field.grow(1.0).min_w(0.0).items_stretch() } else { field.min_w(240.0).items_start() };
    if let Some(error) = &ui.icon_error {
        field = field.child(
            text(error.clone())
                .key("project-icon-error")
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.destructive)
                .role("alert"),
        );
    }
    field
}

fn shell(s: &State, t: &'static Tokens, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let value = project::shell_value(&s.session.project_ui.shell, s.shells());
    let options = project::shell_options(&value, s.shells(), "App default");
    let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
    let chosen = options.iter().position(|o| o.value == value);
    let select = crate::settings_pages::select(s, t, phone, layer, ("project-default-shell", "Shell"), &labels, chosen, |s, i| {
        let value = project::shell_value(&s.session.project_ui.shell, s.shells());
        let options = project::shell_options(&value, s.shells(), "App default");
        if let Some(picked) = options.get(i) {
            s.session.project_ui.shell = project::shell_from_value(&picked.value);
        }
    });
    debug_assert_eq!(options[0].value, NO_SHELL);
    vec![described(
        t,
        "default-shell",
        "Default shell",
        "Override the app shell for this project.",
        vec![],
        vec![card(t, "default-shell-card", vec![responsive(t, phone, "project-default-shell-row", "Shell", "App default uses the shell set in Preferences.", select)])],
    )]
}

/// The quiet trash button of a list row; `hover:text-destructive`.
fn remove_button(t: &Tokens, label: String, phone: bool) -> El {
    let side = if phone { 44.0 } else { 32.0 };
    ui::quiet_icon_button(t, glyph("Trash2"), label, side, 14.0).key("remove")
}

fn small(t: &'static Tokens, label: &str, icon_name: &str, variant: ButtonVariant, key: &str) -> El {
    Button::new(label.to_owned()).variant(variant).size(ButtonSize::Sm).icon(glyph(icon_name)).build(t).key(key.to_owned()).h(32.0)
}

fn env_vars(s: &State, t: &'static Tokens, phone: bool) -> Vec<El> {
    let ui = &s.session.project_ui;
    let actions = || {
        vec![
            small(t, "Import from .env", "Upload", ButtonVariant::Outline, "import-env").on_press(|s: &mut State| s.import_env()),
            small(t, "Add variable", "Plus", ButtonVariant::Default, "add-env").on_press(|s: &mut State| s.add_env_var()),
        ]
    };
    let mut notices = Vec::new();
    if let Some(e) = &ui.import_error {
        notices.push(toned_notice(t, "import-error", Tone::Danger, e));
    }
    if let Some(w) = &ui.import_warning {
        notices.push(toned_notice(t, "import-warning", Tone::Warning, w));
    }
    if ui.env.is_empty() {
        let mut out = notices;
        out.push(empty_state(
            t,
            "env-empty",
            "Braces",
            "No environment variables",
            "Add variables by hand, or import them from the .env file in the project root.",
            Some(row().gap(8.0).children(actions())),
        ));
        return vec![col().key("env-vars").w_full().gap(8.0).items_stretch().children(out)];
    }
    let rows = ui
        .env
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let name = if v.key.text.is_empty() { format!("variable {}", i + 1) } else { v.key.text.clone() };
            row()
                .key(format!("env-{i}"))
                .w_full()
                .px(16.0)
                .py(8.0)
                .gap(8.0)
                .items_center()
                .child(
                    field(t, &v.key, format!("Name of {name}"), "KEY", true, phone)
                        .key(format!("env-key-{i}"))
                        .w_frac(0.4)
                        .min_w(0.0)
                        .on_edit_menu(move |s: &mut State| &mut s.session.project_ui.env[i].key),
                )
                .child(
                    field(t, &v.value, format!("Value of {name}"), "value", true, phone)
                        .key(format!("env-value-{i}"))
                        .grow(1.0)
                        .min_w(0.0)
                        .on_edit_menu(move |s: &mut State| &mut s.session.project_ui.env[i].value),
                )
                .child(remove_button(t, format!("Remove {name}"), phone).on_press(move |s: &mut State| s.remove_env_var(i)))
        })
        .collect();
    let title = if ui.env.len() == 1 { "1 variable".to_owned() } else { format!("{} variables", ui.env.len()) };
    let mut content = notices;
    content.push(card(t, "env-card", rows));
    vec![group(t, "env-vars", &title, actions(), content)]
}

/// The rows stay 32 px on touch too, as `symlinks-section.tsx` draws them.
fn symlinks(s: &State, t: &'static Tokens) -> Vec<El> {
    let ui = &s.session.project_ui;
    let can_sync = s.settings_project().is_some_and(|p| p.client.is_git_repo == Some(true));
    let actions = || {
        let sync = Button::new("Sync from .gitignore")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .icon(glyph(if ui.syncing { "Loader2" } else { "RefreshCw" }))
            .disabled(ui.syncing || !can_sync)
            .build(t)
            .key("sync-gitignore")
            .h(32.0)
            .on_press(|s: &mut State| s.sync_gitignore());
        vec![sync, small(t, "Add directory", "Plus", ButtonVariant::Default, "add-dir").on_press(|s: &mut State| s.add_symlink_dir())]
    };
    if ui.dirs.is_empty() {
        return vec![empty_state(
            t,
            "symlinks-empty",
            "Link2",
            "No linked directories",
            "New worktrees link these from the project root instead of reinstalling them. Sync finds ignored folders such as node_modules.",
            Some(row().gap(8.0).children(actions())),
        )];
    }
    let rows = ui
        .dirs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let name = if d.text.is_empty() { format!("directory {}", i + 1) } else { d.text.clone() };
            row()
                .key(format!("dir-{i}"))
                .w_full()
                .px(16.0)
                .py(8.0)
                .gap(8.0)
                .items_center()
                .child(
                    field(t, d, format!("Path of {name}"), "node_modules", true, false)
                        .key(format!("dir-path-{i}"))
                        .grow(1.0)
                        .min_w(0.0)
                        .on_edit_menu(move |s: &mut State| &mut s.session.project_ui.dirs[i]),
                )
                .child(remove_button(t, format!("Remove {name}"), false).on_press(move |s: &mut State| s.remove_symlink_dir(i)))
        })
        .collect();
    let title = if ui.dirs.len() == 1 { "1 directory".to_owned() } else { format!("{} directories", ui.dirs.len()) };
    vec![group(t, "symlinks", &title, actions(), vec![card(t, "symlinks-card", rows)])]
}

/// The bar under the page while the draft is dirty: "Unsaved changes", Discard, Save changes.
pub fn footer(t: &'static Tokens, phone: bool) -> El {
    let c = &t.colors;
    let status = row()
        .key("unsaved")
        .role("status")
        .gap(8.0)
        .items_center()
        .grow(1.0)
        .child(icon(glyph("Info"), 14.0).color(c.warning).a11y_hidden())
        .child(text("Unsaved changes").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    let discard = Button::new("Discard").variant(ButtonVariant::Ghost).size(ButtonSize::Sm).build(t).key("discard").h(32.0).on_press(|s: &mut State| s.discard_project_settings());
    let save = Button::new("Save changes").size(ButtonSize::Sm).build(t).key("save").h(32.0).on_press(|s: &mut State| s.save_project_settings());
    row()
        .key("settings-footer")
        .w_full()
        .px(if phone { 16.0 } else { 40.0 })
        .py(12.0)
        .justify_center()
        .fill(c.background)
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .child(row().key("bar").w_full().max_w(ui::settings::COLUMN).gap(8.0).items_center().child(status).child(discard).child(save))
}
