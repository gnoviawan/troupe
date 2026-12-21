//! The properties panel for one front matter block.

use crate::overlay::FieldMenu as _;
use rune::{El, Key, Tx, col, el, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::super::view::Lens;
use super::super::Editors;
use super::{Edit, Entry, File, Value, field_key, parse};
use crate::base::{Button, ButtonSize, ButtonVariant};
use crate::type_::{MONO_XS, TEXT_BASE, TEXT_SM, TEXT_XS, TEXT_XS_SEMIBOLD};

fn icon_for(key: &str) -> &'static rune::Icon {
    match key {
        "title" => &i::TYPE,
        "type" => &i::TAG,
        "created" => &i::CALENDAR,
        "status" => &i::CIRCLE_DOT,
        "context" => &i::FOLDER_OPEN,
        _ => &i::HASH,
    }
}

/// `FrontmatterProperties` for the front matter block `src`.
pub fn panel<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, src: &str) -> El {
    let c = &t.colors;
    let entries = parse(src);
    let file = editors.fm.get(path);
    let mut list = col().w_full().gap(4.0);
    for entry in &entries {
        if matches!(entry.value, Value::Kept(_)) {
            continue;
        }
        list = list.child(row_for(editors, t, lens, path, entry));
    }
    let mut body = col()
        .key(format!("frontmatter-{path}"))
        .w_full()
        .gap(4.0)
        .py(8.0)
        .mb(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .role("region")
        .label("Properties")
        .child(text("Properties").font(TEXT_XS_SEMIBOLD).color(c.muted_foreground))
        .child(list);
    if file.is_some_and(|f| f.adding) {
        body = body.child(add_form(t, lens, path, file));
    } else {
        let picked = path.to_owned();
        body = body.child(
            Button::new("Add property")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .icon(&i::PLUS)
                .build(t)
                .key(format!("fm-add-{path}"))
                .on_press(move |s: &mut S| lens(s).start_add(&picked)),
        );
    }
    body
}

fn row_for<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, entry: &Entry) -> El {
    let c = &t.colors;
    let key = entry.key.clone();
    let mut row_el = row()
        .key(format!("fm-row-{path}-{key}"))
        .w_full()
        .gap(8.0)
        .items_center()
        .child(icon(icon_for(&key), 14.0).color(c.muted_foreground))
        .child(text(key.clone()).font(TEXT_XS).color(c.muted_foreground).w(96.0));
    row_el = row_el.child(value_el(editors, t, lens, path, entry));
    let remove = path.to_owned();
    let label = format!("Remove {key}");
    row_el.child(
        Button::icon_only(&i::TRASH2, label, ButtonSize::IconXs)
            .variant(ButtonVariant::Ghost)
            .build(t)
            .key(format!("fm-remove-{path}-{key}"))
            .on_press(move |s: &mut S| lens(s).edit_frontmatter(&remove, Edit::Remove { key: key.clone() })),
    )
}

fn value_el<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, entry: &Entry) -> El {
    let c = &t.colors;
    match &entry.value {
        Value::Nested { display, .. } => text(display.clone())
            .font(MONO_XS)
            .color(c.muted_foreground)
            .key(format!("fm-nested-{path}-{}", entry.key))
            .role("group")
            .label(entry.key.clone())
            .help("Nested value (read-only)")
            .grow(1.0)
            .min_w(0.0),
        Value::List { items, .. } => list_value(t, lens, path, &entry.key, items),
        Value::Scalar { .. } => scalar_field(editors, t, lens, path, &entry.key),
        Value::Kept(_) => el(),
    }
}

fn scalar_field<S: 'static>(editors: &Editors, t: &'static Tokens, lens: Lens<S>, path: &str, key: &str) -> El {
    let c = &t.colors;
    let Some(edit) = editors.fm.get(path).and_then(|f| f.drafts.get(key)) else {
        return el().grow(1.0);
    };
    let (path_e, key_e) = (path.to_owned(), key.to_owned());
    text_input(edit, if crate::pointer::coarse() { TEXT_BASE } else { TEXT_SM })
        .single_line()
        .align_y(rune::Align::Center)
        .key(field_key(path, key))
        .label(key.to_owned())
        .color(c.foreground)
        .grow(1.0)
        .min_w(0.0)
        .h(32.0)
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

fn list_value<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, key: &str, items: &[String]) -> El {
    let c = &t.colors;
    let mut wrap = row()
        .key(format!("fm-list-{path}-{key}"))
        .role("group")
        .label(key.to_owned())
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0);
    if items.is_empty() {
        wrap = wrap.child(text("[]").font(TEXT_XS).color(c.muted_foreground));
    }
    for (index, item) in items.iter().enumerate() {
        let (path_i, key_i) = (path.to_owned(), key.to_owned());
        let shown = super::unquote(item);
        let label = format!("Remove {shown} from {key}");
        wrap = wrap.child(
            row()
                .gap(4.0)
                .items_center()
                .fill(c.secondary)
                .radius(6.0)
                .px(6.0)
                .h(24.0)
                .child(icon(&i::LIST, 12.0).color(c.muted_foreground))
                .child(text(shown).font(TEXT_XS).color(c.foreground))
                .child(
                    Button::icon_only(&i::X, label, ButtonSize::IconXs)
                        .variant(ButtonVariant::Ghost)
                        .build(t)
                        .key(format!("fm-item-{path}-{key}-{index}"))
                        .on_press(move |s: &mut S| {
                            lens(s).edit_frontmatter(&path_i, Edit::RemoveItem { key: key_i.clone(), index });
                        }),
                ),
        );
    }
    wrap
}

fn add_form<S: 'static>(t: &'static Tokens, lens: Lens<S>, path: &str, file: Option<&File>) -> El {
    let c = &t.colors;
    let Some(file) = file else { return el() };
    let path_k = path.to_owned();
    let path_a = path.to_owned();
    let path_c = path.to_owned();
    let path_add = path.to_owned();
    let path_cancel = path.to_owned();
    let mut form = col().gap(4.0).w_full();
    form = form.child(
        row()
            .gap(8.0)
            .items_center()
            .child(
                text_input(&file.key, if crate::pointer::coarse() { TEXT_BASE } else { TEXT_SM })
                    .single_line()
                    .align_y(rune::Align::Center)
                    .key(format!("fm-new-key-{path}"))
                    .label("Property key")
                    .placeholder("Property key".to_owned(), c.muted_foreground)
                    .color(c.foreground)
                    .grow(1.0)
                    .h(32.0)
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
            .child(Button::new("Add").size(ButtonSize::Xs).build(t).key(format!("fm-commit-{path}")).on_press(move |s: &mut S| lens(s).commit_add(&path_add)))
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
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
