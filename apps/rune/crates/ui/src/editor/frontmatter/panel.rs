//! The properties panel for one front matter block: a header that folds, then one row per key.

use crate::overlay::FieldMenu as _;
use rune::{El, Key, TextStyle, Tx, col, el, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::super::Editors;
use super::super::view::Lens;
use super::{Edit, Entry, File, Value, field_key, parse, summary};
use crate::base::shimmer_text::reduced_motion;
use crate::base::{Button, ButtonSize, ButtonVariant};
use crate::chat::turn;
use crate::pointer::{TOUCH_TARGET, coarse, hit_area};
use crate::type_::{MONO_TOUCH, MONO_XS, TEXT_BASE, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};

/// The panel's sizes, which a finger and a narrow pane change.
#[derive(Clone, Copy)]
struct Look {
    touch: bool,
    label: TextStyle,
    strong: TextStyle,
    mono: TextStyle,
    row: f32,
    key: f32,
}

impl Look {
    fn new(narrow: bool) -> Look {
        let touch = coarse();
        Look {
            touch,
            label: if touch { TEXT_TOUCH } else { TEXT_XS },
            strong: if touch { TEXT_TOUCH_MEDIUM } else { TEXT_XS_MEDIUM },
            mono: if touch { MONO_TOUCH } else { MONO_XS },
            row: if touch { 44.0 } else { 28.0 },
            key: if touch { 128.0 } else if narrow { 112.0 } else { 144.0 },
        }
    }
}

/// A chip's height on touch, and the square its remove button is drawn in.
const TOUCH_REMOVE: f32 = 28.0;

/// `FrontmatterProperties` for the front matter block `src`, in a `narrow` page or a wide one.
pub fn panel<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, src: &str, narrow: bool) -> El {
    let look = Look::new(narrow);
    let entries: Vec<Entry> = parse(src).into_iter().filter(|e| !matches!(e.value, Value::Kept(_))).collect();
    let file = editors.fm.get(path);
    let open = file.is_some_and(|f| f.open);
    let panel = col()
        .key(format!("frontmatter-{path}"))
        .w_full()
        .role("region")
        .label("Properties")
        .child(header(t, lens, path, &entries, open, look));
    if !open {
        return panel;
    }
    let mut body = col().key(format!("fm-body-{path}")).w_full().min_w(0.0).pt(8.0).px(4.0).transition(turn::fold_body(reduced_motion()));
    for entry in &entries {
        body = body.child(row_for(editors, t, lens, path, entry, look));
    }
    body = body.child(match file.filter(|f| f.adding) {
        Some(file) => add_form(t, lens, path, file),
        None => {
            let picked = path.to_owned();
            row().child(
                Button::new("Add property")
                    .variant(ButtonVariant::Ghost)
                    .size(if look.touch { ButtonSize::Touch } else { ButtonSize::Xs })
                    .icon(&i::PLUS)
                    .rest_ink(t.colors.muted_foreground)
                    .build(t)
                    .key(format!("fm-add-{path}"))
                    .on_press(move |s: &mut S| lens(s).start_add(&picked)),
            )
        }
    });
    panel.child(body)
}

/// The row that shows and folds the properties. Folded, its end says what the file is.
fn header<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, entries: &[Entry], open: bool, look: Look) -> El {
    let c = &t.colors;
    let picked = path.to_owned();
    let said = if open { String::new() } else { summary(entries) };
    let mut header = row()
        .key(format!("fm-toggle-{path}"))
        .role("button")
        .label(format!("Properties {} {said}", entries.len()).trim_end().to_owned())
        .expanded(open)
        .w_full()
        .h(if look.touch { 44.0 } else { 36.0 })
        .px(12.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(c.foreground.alpha(0.03))
        .hover(c.foreground.alpha(0.06))
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, c.focus_ring)
        .on_press(move |s: &mut S, tx: &mut Tx| {
            lens(s).toggle_frontmatter(&picked);
            turn::glide(tx, reduced_motion());
        })
        .child(turn::chevron(open, 12.0, c.muted_foreground))
        .child(text("Properties").font(look.strong).color(c.foreground))
        .child(text(entries.len().to_string()).font(crate::base::diff_stat_counts::tabular(look.label)).color(c.muted_foreground));
    if !said.is_empty() {
        header = header.child(
            row()
                .key(format!("fm-summary-{path}"))
                .grow(1.0)
                .min_w(0.0)
                .justify_end()
                .child(text(said).font(look.label).color(c.muted_foreground).truncate()),
        );
    }
    header
}

fn row_for<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, entry: &Entry, look: Look) -> El {
    let c = &t.colors;
    let key = entry.key.clone();
    let (remove, removed) = (path.to_owned(), key.clone());
    row()
        .key(format!("fm-row-{path}-{key}"))
        .w_full()
        .min_h(look.row)
        .pl(8.0)
        .pr(4.0)
        .gap(8.0)
        .radius(6.0)
        .hover_group()
        .hover(c.foreground.alpha(0.03))
        .child(
            row()
                .w(look.key)
                .h(look.row)
                .items_center()
                .help(key.clone())
                .child(text(key.clone()).font(look.label).color(c.muted_foreground).truncate()),
        )
        .child(value_el(editors, t, lens, path, entry, look))
        .child(
            row().h(look.row).items_center().child(
                x_button(t, format!("Remove {key}"), look)
                    .key(format!("fm-remove-{path}-{key}"))
                    .on_press(move |s: &mut S| lens(s).edit_frontmatter(&remove, Edit::Remove { key: removed.clone() })),
            ),
        )
}

/// A row's or a chip's remove button. With a mouse it shows on the row's hover or on focus. On
/// touch it takes 28 points of the layout and answers a finger over [`TOUCH_TARGET`].
fn x_button(t: &'static Tokens, label: String, look: Look) -> El {
    let c = &t.colors;
    let glyph = icon(&i::X, 12.0).color(c.muted_foreground).a11y_hidden();
    let button = if look.touch {
        let drawn = row().size(TOUCH_REMOVE, TOUCH_REMOVE).center().child(glyph);
        hit_area(drawn, TOUCH_REMOVE, TOUCH_REMOVE, TOUCH_TARGET, TOUCH_TARGET).focus_ring(2.0, (TOUCH_REMOVE - TOUCH_TARGET) / 2.0, c.focus_ring)
    } else {
        let hover = c.foreground.alpha(0.06);
        row().size(20.0, 20.0).center().hover(hover).focus_ring(2.0, 0.0, c.focus_ring).group_opacity(0.0, 1.0).child(glyph)
    };
    button.role("button").help(label.clone()).label(label).radius(5.0).focusable(true).press_on_return()
}

fn value_el<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, entry: &Entry, look: Look) -> El {
    let c = &t.colors;
    match &entry.value {
        Value::Nested { raw, display } => {
            let mut lines = col()
                .key(format!("fm-nested-{path}-{}", entry.key))
                .role("group")
                .label(entry.key.clone())
                .help("Nested value (read-only)")
                .grow(1.0)
                .min_w(0.0)
                .min_h(look.row)
                .justify_center()
                .py(6.0);
            for line in nested_lines(raw, display) {
                lines = lines.child(text(line).font(look.mono).color(c.foreground).wrap_anywhere());
            }
            lines
        }
        Value::List { items, .. } => list_value(t, lens, path, &entry.key, items, look),
        Value::Scalar { .. } => scalar_field(editors, t, lens, path, &entry.key, look),
        Value::Kept(_) => el(),
    }
}

/// A nested value a line at a time: its source lines under the key without the indent they all
/// have, or `display` when the whole value sits on the key's own line.
fn nested_lines(raw: &str, display: &str) -> Vec<String> {
    let indent = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let under: Vec<&str> = raw.lines().skip(1).map(str::trim_end).filter(|line| !line.is_empty()).collect();
    let shared = under.iter().map(|line| indent(line)).min().unwrap_or(0);
    if under.is_empty() { vec![display.to_owned()] } else { under.iter().map(|line| line[shared..].to_owned()).collect() }
}

fn scalar_field<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, key: &str, look: Look) -> El {
    let c = &t.colors;
    let Some(edit) = editors.fm.get(path).and_then(|f| f.drafts.get(key)) else {
        return el().grow(1.0);
    };
    let (path_e, key_e) = (path.to_owned(), key.to_owned());
    // 16 points on touch, so iOS does not zoom into the field.
    text_input(edit, if look.touch { TEXT_BASE } else { TEXT_XS })
        .single_line()
        .align_y(rune::Align::Center)
        .key(field_key(path, key))
        .label(key.to_owned())
        .color(c.foreground)
        .grow(1.0)
        .min_w(0.0)
        .h(look.row)
        .radius(4.0)
        .focus_ring(1.0, 0.0, c.focus_ring)
        .on_edit_menu(move |s: &mut S| {
            let editors = lens(s);
            if let Some(draft) = editors.fm.get_mut(&path_e).and_then(|f| f.drafts.get_mut(&key_e)) {
                return draft;
            }
            &mut editors.spare
        })
        .on_input_key(move |s: &mut S, ev: &rune::KeyEvent, _: &mut Tx| {
            if matches!(ev.key, Key::Enter) {
                lens(s).frontmatter_blur(None);
                return true;
            }
            false
        })
}

fn list_value<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, key: &str, items: &[String], look: Look) -> El {
    let c = &t.colors;
    let mut wrap = row()
        .key(format!("fm-list-{path}-{key}"))
        .role("group")
        .label(key.to_owned())
        .grow(1.0)
        .min_w(0.0)
        .min_h(look.row)
        .py(if look.touch { 8.0 } else { 3.0 })
        // On touch, neighbouring chips keep their 44 point remove buttons apart.
        .gaps(if look.touch { TOUCH_TARGET - TOUCH_REMOVE } else { 4.0 }, if look.touch { 8.0 } else { 4.0 })
        .items_center()
        .flex_wrap();
    if items.is_empty() {
        wrap = wrap.child(text("[]").font(look.label).color(c.muted_foreground));
    }
    for (index, item) in items.iter().enumerate() {
        let (path_i, key_i) = (path.to_owned(), key.to_owned());
        let shown = super::unquote(item);
        let remove = x_button(t, format!("Remove {shown} from {key}"), look)
            .key(format!("fm-item-{path}-{key}-{index}"))
            .on_press(move |s: &mut S| {
                lens(s).edit_frontmatter(&path_i, Edit::RemoveItem { key: key_i.clone(), index });
            });
        let mut chip = row()
            .hover_group()
            .shrink()
            .min_w(0.0)
            .h(if look.touch { TOUCH_REMOVE } else { 22.0 })
            .pl(8.0)
            .pr(if look.touch { 0.0 } else { 8.0 })
            .items_center()
            .fill(c.muted)
            .radius(6.0)
            .child(text(shown).font(look.strong).color(c.secondary_foreground).truncate());
        // With a mouse the button covers the chip's end while it shows, so the chip never
        // changes width under the pointer.
        chip = if look.touch {
            chip.child(remove)
        } else {
            chip.child(remove.fill(c.muted).pin(None, Some(1.0), Some(1.0), None))
        };
        wrap = wrap.child(chip);
    }
    wrap
}

fn add_form<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, file: &File) -> El {
    let c = &t.colors;
    let path_k = path.to_owned();
    let path_a = path.to_owned();
    let path_c = path.to_owned();
    let path_add = path.to_owned();
    let path_cancel = path.to_owned();
    let touch = coarse();
    let size = if touch { ButtonSize::Touch } else { ButtonSize::Xs };
    let mut form = col().gap(4.0).w_full().px(8.0).pt(4.0);
    form = form.child(
        row()
            .gap(8.0)
            .items_center()
            .child(
                text_input(&file.key, if touch { TEXT_BASE } else { TEXT_XS })
                    .single_line()
                    .align_y(rune::Align::Center)
                    .key(format!("fm-new-key-{path}"))
                    .label("Property key")
                    .placeholder("Property key".to_owned(), c.muted_foreground)
                    .color(c.foreground)
                    .grow(1.0)
                    .h(if touch { 44.0 } else { 28.0 })
                    .px(8.0)
                    .radius(6.0)
                    .border(1.0, c.field_border)
                    .on_edit_menu(move |s: &mut S| &mut lens(s).fm.entry(path_k.clone()).or_default().key)
                    .on_input_key(move |s: &mut S, ev: &rune::KeyEvent, _: &mut Tx| {
                        if matches!(ev.key, Key::Enter) {
                            lens(s).commit_add(&path_a);
                            return true;
                        }
                        if matches!(ev.key, Key::Escape) {
                            lens(s).cancel_add(&path_c);
                            return true;
                        }
                        false
                    }),
            )
            .child(Button::new("Add").size(size).build(t).key(format!("fm-commit-{path}")).on_press(move |s: &mut S| lens(s).commit_add(&path_add)))
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(size)
                    .build(t)
                    .key(format!("fm-cancel-{path}"))
                    .on_press(move |s: &mut S| lens(s).cancel_add(&path_cancel)),
            ),
    );
    if let Some(error) = &file.error {
        form = form.child(text(error.clone()).font(TEXT_XS).color(c.destructive).key(format!("fm-error-{path}")));
    }
    form
}
