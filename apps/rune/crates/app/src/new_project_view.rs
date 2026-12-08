//! The new project modal (`NewProjectModal`) with its Advanced options, and the server folder
//! picker (`DirectoryPicker`). On a phone the fields and buttons are 44 px with 16 px text,
//! and the footer stacks full width (`PHONE_MODAL_*`, `TOUCH_FIELD_CLASS`).

use model::new_project as np;
use rune::{El, TextEdit, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use ui::overlay::Modal;
use ui::type_::{mono, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::new_project::{PICKER, PickFor};
use crate::rail::NEW_PROJECT;

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

/// The modal's text field (`bg-secondary border rounded px-3 py-1.5 text-sm`, 44 px and
/// `text-base` on touch).
fn field(t: &Tokens, edit: &TextEdit, placeholder: &str, label: &str, phone: bool) -> El {
    let c = &t.colors;
    let font = if phone {
        sans(16.0, 400.0, 24.0)
    } else {
        sans(14.0, 400.0, 20.0)
    };
    let e = text_input(edit, font)
        .single_line()
        .label(label.to_owned())
        .placeholder(placeholder.to_owned(), c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .px(12.0)
        .py(if phone { 10.0 } else { 7.0 })
        .radius(4.0)
        .fill(c.secondary)
        .border(1.0, c.border)
        .focus_within_ring(1.0, -1.0, c.focus_ring);
    if phone { e.h(44.0) } else { e }
}

/// A field's caption (`block text-xs font-medium text-muted-foreground mb-1`).
fn caption(t: &Tokens, label: &str) -> El {
    text(label.to_owned())
        .font(sans(12.0, 500.0, 16.0))
        .color(t.colors.muted_foreground)
        .mb(4.0)
}

/// The footer's Cancel and confirm: in a row at the end, or stacked full width on a phone.
fn footer(modal: Modal, phone: bool, cancel: El, confirm: El) -> Modal {
    if phone {
        modal.footer(
            col()
                .w_full()
                .gap(8.0)
                .child(confirm.w_full().h(44.0))
                .child(cancel.w_full().h(44.0)),
        )
    } else {
        modal.footer(cancel).footer(confirm)
    }
}

pub fn build(s: &State, t: &'static Tokens, phone: bool, window_h: f32, layer: &mut Vec<El>) {
    new_project(s, t, phone, window_h, layer);
}

/// The picker sits above the project settings window, so it builds after it.
pub fn build_picker(
    s: &State,
    t: &'static Tokens,
    phone: bool,
    window_h: f32,
    layer: &mut Vec<El>,
) {
    picker(s, t, phone, window_h, layer);
}

fn new_project(s: &State, t: &'static Tokens, phone: bool, window_h: f32, layer: &mut Vec<El>) {
    if !s.overlays.is_open(NEW_PROJECT) {
        return;
    }
    let c = &t.colors;
    let r = &s.rail;
    let ui = &s.new_project;
    let can_create =
        !r.project_path.text.trim().is_empty() && !r.project_name.text.trim().is_empty();
    let browse = row()
        .key("browse")
        .role("button")
        .label("Browse")
        .h(if phone { 44.0 } else { 34.0 })
        .px(12.0)
        .items_center()
        .radius(4.0)
        .fill(c.secondary)
        .border(1.0, c.border)
        .focusable(true)
        .child(
            text("Browse")
                .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
                .color(c.foreground),
        )
        .on_press_tx(|s: &mut State, tx: &mut Tx| s.browse_folder(PickFor::NewProject, tx));
    let path = row()
        .key("root-row")
        .w_full()
        .gap(8.0)
        .child(
            field(
                t,
                &r.project_path,
                "No directory selected",
                "Root Directory",
                phone,
            )
            .key("project-path")
            .grow(1.0)
            .min_w(0.0)
            .autofocus()
            .on_edit(|s: &mut State| &mut s.rail.project_path)
            .on_submit(|s: &mut State, _tx: &mut Tx| s.create_project()),
        )
        .child(browse);
    let name = field(t, &r.project_name, "My Project", "Project Name", phone)
        .key("project-name")
        .on_edit(|s: &mut State| &mut s.rail.project_name)
        .on_submit(|s: &mut State, _tx: &mut Tx| s.create_project());
    let existing = s.projects.store.projects.iter().map(|p| p.name.as_str());
    let warning = np::name_warning(&r.project_name.text, existing).map(|w| {
        text(w)
            .key("name-warning")
            .role("status")
            .font(sans(12.0, 400.0, 16.5))
            .color(c.warning)
            .wrap()
            .w_full()
            .mt(4.0)
    });
    let chevron = if ui.advanced {
        "ChevronDown"
    } else {
        "ChevronRight"
    };
    let advanced = row()
        .key("advanced")
        .role("button")
        .label("Advanced options")
        .expanded(ui.advanced)
        .focusable(true)
        .gap(4.0)
        .min_h(if phone { 44.0 } else { 16.0 })
        .items_center()
        .child(
            icon(glyph(chevron), if ui.advanced { 12.0 } else { 14.0 }).color(c.muted_foreground),
        )
        .child(
            text("Advanced options")
                .font(sans(12.0, 500.0, 16.0))
                .color(c.muted_foreground),
        )
        .on_press(|s: &mut State| s.new_project.advanced = !s.new_project.advanced);
    let mut pops = Vec::new();
    let mut modal = Modal::new(NEW_PROJECT, "Create New Project")
        .width(520.0)
        .max_height(window_h)
        .child(
            col()
                .w_full()
                .child(caption(t, "Root Directory"))
                .child(path),
        )
        .child(
            col()
                .w_full()
                .child(caption(t, "Project Name"))
                .child(name)
                .children(warning),
        )
        .child(advanced);
    if ui.advanced {
        modal = modal.child(advanced_options(s, t, phone, &mut pops));
    }
    if cfg!(target_arch = "wasm32") {
        let note = text(
            "On the web client, this project is saved on the server. It persists across server restarts when the server is configured with a projects registry file; on a memory-only server it is lost when the server restarts.",
        )
        .font(sans(12.0, 400.0, 19.5))
        .color(c.muted_foreground)
        .wrap()
        .w_full()
        .px(12.0)
        .py(8.0)
        .radius(4.0)
        .fill(c.secondary);
        modal = modal.child(note);
    }
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .build(t)
        .key("cancel")
        .on_press(|s: &mut State| s.close(NEW_PROJECT));
    let create = Button::new("Create")
        .size(ButtonSize::Sm)
        .disabled(!can_create)
        .build(t)
        .key("create")
        .on_press(|s: &mut State| s.create_project());
    footer(modal, phone, cancel, create)
        .open(true)
        .on_close(|s: &mut State| s.close(NEW_PROJECT))
        .build(t, layer);
    // A select's list opens above the modal.
    layer.extend(pops);
}

/// Template, Color, Default Terminal and, for an empty folder, the git switch.
fn advanced_options(s: &State, t: &'static Tokens, phone: bool, pops: &mut Vec<El>) -> El {
    let c = &t.colors;
    let ui = &s.new_project;
    let templates = np::templates();
    let chosen = templates
        .iter()
        .position(|tpl| tpl.id == ui.template)
        .unwrap_or(0);
    let labels: Vec<&str> = templates.iter().map(|tpl| tpl.name.as_str()).collect();
    let template = &templates[chosen];
    let full = |e: El| {
        if phone {
            e.w_full().h(44.0)
        } else {
            e.w_full()
        }
    };
    let select = full(crate::settings_pages::select(
        s,
        t,
        pops,
        ("new-project-template", "Project Template"),
        &labels,
        Some(chosen),
        |s, i| s.pick_template(i),
    ));
    let small = |label: String| {
        text(label)
            .font(sans(12.0, 400.0, 16.5))
            .color(c.muted_foreground)
            .wrap()
            .w_full()
    };
    let mut template_block = col()
        .key("template")
        .w_full()
        .child(caption(t, "Project Template"))
        .child(select)
        .child(
            small(template.description.clone())
                .key("template-description")
                .mt(4.0),
        );
    if let Some(vars) = template.env_vars.as_ref().filter(|v| !v.is_empty()) {
        let chips = vars.iter().map(|v| {
            text(format!("{}={}", v.key, v.value))
                .font(mono(12.0, 400.0, 16.0))
                .color(c.secondary_foreground)
                .px(8.0)
                .py(2.0)
                .radius(4.0)
                .fill(c.background)
                .border(1.0, c.border.alpha(0.8))
        });
        template_block = template_block.child(
            col()
                .key("template-env")
                .w_full()
                .mt(8.0)
                .padding(10.0)
                .radius(4.0)
                .fill(c.secondary.alpha(0.4))
                .border(1.0, c.border.alpha(0.6))
                .child(
                    text("Included Environment Variables:")
                        .font(sans(12.0, 600.0, 16.0))
                        .color(c.muted_foreground)
                        .mb(6.0),
                )
                .child(row().gap(6.0).flex_wrap().children(chips)),
        );
    }
    let colour = s.rail.project_colour.unwrap_or_else(|| {
        let chosen = s.settings.str("defaultProjectColor");
        crate::settings_pages::COLOURS
            .iter()
            .copied()
            .find(|c| *c == chosen)
            .unwrap_or("blue")
    });
    let colours = crate::settings_pages::swatches(t, "Color", colour, phone, |s, colour| {
        s.rail.project_colour = Some(colour)
    });
    let colour_block = col()
        .key("color")
        .w_full()
        .child(caption(t, "Color").mb(8.0))
        .child(colours);
    let shell_block = {
        let mut block = col()
            .key("default-terminal")
            .w_full()
            .child(caption(t, "Default Terminal"));
        if s.settings_ui.shells.is_none() && !s.settings_ui.shells_failed {
            block = block.child(
                row()
                    .key("shells-loading")
                    .w_full()
                    .h(36.0)
                    .radius(4.0)
                    .fill(c.muted.alpha(0.6)),
            );
        } else {
            let shells = s.shells();
            let current = s.new_project_shell();
            let (labels, chosen): (Vec<&str>, Option<usize>) = if shells.is_empty() {
                (vec!["No shells detected"], Some(0))
            } else {
                (
                    shells
                        .iter()
                        .map(|sh| {
                            if sh.display_name.is_empty() {
                                sh.name.as_str()
                            } else {
                                sh.display_name.as_str()
                            }
                        })
                        .collect(),
                    shells.iter().position(|sh| sh.name == current),
                )
            };
            let select = crate::settings_pages::select(
                s,
                t,
                pops,
                ("new-project-shell", "Default Terminal"),
                &labels,
                chosen,
                |s, i| {
                    if let Some(shell) = s.shells().get(i) {
                        s.new_project.shell = Some(shell.name.clone());
                    }
                },
            );
            block = block.child(full(select));
        }
        block
    };
    let mut out = col()
        .key("advanced-options")
        .w_full()
        .gap(16.0)
        .pt(12.0)
        .child(template_block)
        .child(colour_block)
        .child(shell_block);
    if s.new_project_folder_empty() {
        let on = ui.init_git;
        let toggle = ui::Switch::new(on)
            .size(ui::SwitchSize::Sm)
            .label("Initialize Git repository in this directory")
            .build(t)
            .key("init-git")
            .on_press(move |s: &mut State| s.new_project.init_git = !on);
        out = out.child(
            row()
                .key("init-git-row")
                .gap(8.0)
                .items_center()
                .min_h(if phone { 44.0 } else { 16.0 })
                .child(toggle)
                .child(
                    text("Initialize Git repository in this directory")
                        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, 16.0))
                        .color(c.muted_foreground)
                        .on_press(move |s: &mut State| s.new_project.init_git = !on),
                ),
        );
    }
    out
}

/// The listing's tallest: the card stays within 80 % of the window (`sm:max-h-[80dvh]`), less
/// its header, path bar and footer.
fn listing_max(window_h: f32) -> f32 {
    (window_h * 0.8 - 190.0).max(200.0)
}

fn picker(s: &State, t: &'static Tokens, phone: bool, window_h: f32, layer: &mut Vec<El>) {
    if !s.overlays.is_open(PICKER) {
        return;
    }
    let c = &t.colors;
    let p = &s.new_project.picker;
    let up = p.up();
    let can_up = up.is_some() && !p.loading;
    let text_px = if phone { 15.0 } else { 12.0 };
    let up_button = row()
        .key("picker-up")
        .role("button")
        .label("Go up one directory")
        .disabled(!can_up)
        .focusable(can_up)
        .gap(4.0)
        .px(if phone { 12.0 } else { 8.0 })
        .h(if phone { 44.0 } else { 24.0 })
        .items_center()
        .radius(4.0)
        .border(1.0, c.border)
        .child(icon(glyph("ArrowUp"), 12.0).color(if can_up {
            c.foreground
        } else {
            c.muted_foreground.alpha(0.5)
        }))
        .child(
            text("Up")
                .font(sans(text_px, 400.0, 16.0))
                .color(if can_up {
                    c.foreground
                } else {
                    c.muted_foreground.alpha(0.5)
                }),
        );
    let up_button = if can_up {
        up_button.on_press(|s: &mut State| s.folder_picker_up())
    } else {
        up_button
    };
    let shown = if p.current.is_empty() {
        "(no path)".to_owned()
    } else {
        p.current.clone()
    };
    let path_box = text(shown)
        .key("picker-path")
        .font(mono(text_px, 400.0, 16.0))
        .color(c.muted_foreground)
        .truncate()
        .grow(1.0)
        .min_w(0.0)
        .px(8.0)
        .py(4.0)
        .radius(4.0)
        .fill(c.background)
        .border(1.0, c.border);
    let bar = row()
        .key("picker-bar")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(up_button)
        .child(path_box);
    let note = |key: &str, words: String| {
        row()
            .key(key.to_owned())
            .w_full()
            .py(32.0)
            .gap(8.0)
            .justify_center()
            .items_center()
            .child(
                text(words)
                    .font(sans(text_px, 400.0, 16.0))
                    .color(c.muted_foreground)
                    .wrap(),
            )
    };
    let listing = if p.loading {
        row()
            .key("picker-loading")
            .w_full()
            .py(32.0)
            .gap(8.0)
            .justify_center()
            .items_center()
            .child(
                ui::Spinner::new()
                    .size(16.0)
                    .decorative()
                    .build(c.muted_foreground, false),
            )
            .child(
                text("Listing directory...")
                    .font(sans(text_px, 400.0, 16.0))
                    .color(c.muted_foreground),
            )
    } else if p.entries.is_empty() {
        note(
            "picker-empty",
            p.error
                .clone()
                .unwrap_or_else(|| "No subdirectories in this folder".into()),
        )
    } else {
        let rows = p.entries.iter().enumerate().map(|(i, e)| {
            let ignored = e.ignored();
            row()
                .key(format!("picker-entry{i}"))
                .role("button")
                .label(e.name.clone())
                .focusable(true)
                .w_full()
                .gap(8.0)
                .px(8.0)
                .min_h(if phone { 44.0 } else { 30.0 })
                .items_center()
                .radius(4.0)
                .hover(c.secondary.alpha(if ignored { 0.5 } else { 1.0 }))
                .child(icon(glyph("Folder"), 14.0).color(if ignored {
                    c.muted_foreground.alpha(0.4)
                } else {
                    c.primary.alpha(0.7)
                }))
                .child(
                    text(e.name.clone())
                        .font(sans(if phone { 15.0 } else { 14.0 }, 400.0, 20.0))
                        .color(if ignored {
                            c.muted_foreground.alpha(0.6)
                        } else {
                            c.foreground
                        })
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(icon(glyph("ChevronRight"), 12.0).color(c.muted_foreground.alpha(0.5)))
                .on_press(move |s: &mut State| s.folder_picker_into(i))
        });
        col().key("picker-list").w_full().gap(2.0).children(rows)
    };
    let list = col()
        .key("picker-listing")
        .w_full()
        .min_h(200.0)
        .max_h(listing_max(window_h))
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .child(listing);
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .build(t)
        .key("picker-cancel")
        .on_press(|s: &mut State| s.close(PICKER));
    let select = Button::new("Select Current Folder")
        .size(ButtonSize::Sm)
        .disabled(p.current.is_empty())
        .build(t)
        .key("picker-select")
        .on_press(|s: &mut State| s.folder_picker_select());
    let modal = Modal::new(PICKER, "Select Project Folder")
        .width(560.0)
        .max_height(window_h)
        .child(col().w_full().gap(8.0).child(bar).child(list));
    footer(modal, phone, cancel, select)
        .open(true)
        .on_close(|s: &mut State| s.close(PICKER))
        .build(t, layer);
}
