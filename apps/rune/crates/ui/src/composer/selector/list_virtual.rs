//! A long model list that builds only the rows in sight.

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use model::selector::ListRow;
use rune::{El, col, el};
use theme::Tokens;

use super::super::rows::{ModelRow, Scale, model_row_at};
use super::super::{SelectorHooks, SelectorSpec};
use super::{list_row, model_args, row_key, section_heading};

enum Slot {
    /// A heading or an agent: few, and they read the icon cache.
    Built(El),
    Model(Box<ModelRow>),
}

/// The rows of `spec`'s list for a scroll viewport.
pub(super) fn rows<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> El {
    let p = &spec.projection;
    let (scale, disabled) = (Scale::of(spec), spec.disabled);
    let highlight = p.highlight.filter(|_| !spec.phone_sheet);
    let (mut keys, mut slots) = (Vec::new(), Vec::new());
    let mut at = 0;
    for section in &p.list {
        if let Some(heading) = section_heading(t, spec, section, hooks) {
            keys.push(match (&section.open, &section.label) {
                (Some(_), Some(label)) => format!("{}-family-{label}", spec.key),
                _ => format!("{}-section-{}", spec.key, section.key),
            });
            slots.push(Slot::Built(heading));
        }
        for row in section.shown() {
            let key = row_key(&spec.key, p, row);
            let lit = highlight == Some(at);
            slots.push(match row {
                ListRow::Model(model) => Slot::Model(Box::new(model_args(spec, key.clone(), model, lit))),
                ListRow::Agent(_) => Slot::Built(list_row(t, spec, row, lit, hooks)),
            });
            keys.push(key);
            at += 1;
        }
    }
    let mut version = DefaultHasher::new();
    keys.hash(&mut version);
    let (keys, slots, hooks) = (Rc::new(keys), Rc::new(slots), hooks.clone());
    col()
        .key(format!("{}-selector-rows", spec.key))
        .w_full()
        .growth(rune::GrowthSpec::default())
        .virtual_rows_version(version.finish())
        .virtual_rows(
            slots.len(),
            scale.row() + 1.0,
            move |_: &S, n| Cow::Owned(keys.get(n).cloned().unwrap_or_default()),
            move |_: &S, n| {
                let row = match slots.get(n) {
                    Some(Slot::Built(built)) => built.clone(),
                    Some(Slot::Model(args)) => model_row_at(t, scale, disabled, None, (**args).clone(), &hooks),
                    None => return el(),
                };
                // The gap of the plain list.
                col().w_full().pb(1.0).child(row)
            },
        )
}
