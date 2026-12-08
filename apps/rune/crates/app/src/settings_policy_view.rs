//! The parts the Browser and Computer Use pages share: the loading line, the read-only notice,
//! a switch row that edits the policy, and the list editor (`OriginListEditor`,
//! `PreapprovalEditor`, `AllowedAppsEditor`): entries with Remove, "None yet." when empty, an
//! add form under them, and the editor's own failure sentence.

use rune::{El, TextEdit, col, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::settings::{Tone, card, described, notice, switch_row_with, toned_notice};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_policy::{Kind, Which};

/// `Loading`: the spinner line while the first read is out.
pub fn loading(t: &Tokens, words: &'static str) -> El {
    row()
        .key("policy-loading")
        .gap(8.0)
        .items_center()
        .role("status")
        .child(
            text(words)
                .font(sans(12.0, 400.0, 16.0))
                .color(t.colors.muted_foreground),
        )
}

/// `ReadOnlyNotice`.
pub fn read_only_notice(t: &Tokens) -> El {
    notice(
        t,
        "policy-read-only",
        "These rules were saved by a newer version of Troupe, or their file is damaged. You can read them but not change them.",
    )
}

/// A failure sentence (`SettingsNotice tone="danger" role="alert"`).
pub fn failure(t: &Tokens, key: &str, message: &str) -> El {
    toned_notice(t, key, Tone::Danger, message).role("alert")
}

/// `SwitchRow`: a switch that applies `op(!checked)` from the page's switch slot.
#[allow(clippy::too_many_arguments)]
pub fn switch(
    t: &Tokens,
    kind: Kind,
    which: Which,
    key: &'static str,
    label: &str,
    description: &str,
    checked: bool,
    disabled: bool,
    op: impl Fn(bool) -> Value + 'static,
) -> El {
    switch_row_with(t, key, label, description, checked, disabled, move |e| {
        e.on_press(move |s: &mut State| s.policy_edit(kind, which, SWITCH, op(!checked)))
    })
}

/// The slot of a page's switches (`useSwitchEdit`).
pub const SWITCH: &str = "switch";

/// One listed entry: its key, its words, the Remove label, and the op Remove applies.
pub struct Entry {
    pub key: String,
    pub words: El,
    pub remove_label: String,
    pub remove: Value,
}

/// The list editor's parts.
pub struct Editor<'a> {
    pub kind: Kind,
    pub which: Which,
    /// The slot, also the group's key.
    pub slot: &'static str,
    pub label: &'a str,
    pub description: &'a str,
    pub entries: Vec<Entry>,
    /// The add form's controls before its Add button.
    pub form: Vec<El>,
    /// The op Add applies, built from the drafts when pressed; `None` while a draft is empty.
    pub add: Option<fn(&State) -> Option<Value>>,
    pub disabled: bool,
    pub phone: bool,
}

/// `EditorShell` with `EntryList` and its add form.
pub fn editor(s: &State, t: &'static Tokens, e: Editor<'_>) -> El {
    let Editor {
        kind,
        which,
        slot,
        label,
        description,
        entries,
        form,
        add,
        disabled,
        phone,
    } = e;
    let scope = s.policies.scope(kind, which);
    let busy = scope.busy(slot);
    let c = &t.colors;
    let mut rows: Vec<El> = Vec::new();
    if entries.is_empty() {
        rows.push(
            text("None yet.")
                .key("none")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .px(16.0)
                .py(12.0),
        );
    } else {
        let list = entries
            .into_iter()
            .map(|entry| {
                let op = entry.remove;
                let remove = Button::icon_only(
                    theme::icons::named("X").expect("bundled icon"),
                    entry.remove_label,
                    ButtonSize::IconSm,
                )
                .variant(ButtonVariant::Ghost)
                .disabled(disabled || busy)
                .build(t)
                .key("remove");
                let remove = if disabled || busy {
                    remove
                } else {
                    remove
                        .on_press(move |s: &mut State| s.policy_edit(kind, which, slot, op.clone()))
                };
                row()
                    .key(entry.key)
                    .w_full()
                    .min_w(0.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .items_center()
                    .child(col().key("words").grow(1.0).min_w(0.0).child(entry.words))
                    .child(remove)
            })
            .collect::<Vec<_>>();
        rows.push(
            col()
                .key("list")
                .role("list")
                .label(format!("{label} list"))
                .w_full()
                .children(list),
        );
    }
    let can_add = add.is_some_and(|build| build(s).is_some());
    let mut button = Button::new("Add")
        .variant(ButtonVariant::Secondary)
        .size(if phone {
            ButtonSize::Touch
        } else {
            ButtonSize::Sm
        })
        .icon(theme::icons::named("Plus").expect("bundled icon"))
        .disabled(disabled || busy || !can_add)
        .build(t)
        .key("add");
    if let Some(build) = add
        && can_add
        && !disabled
        && !busy
    {
        button = button.on_press(move |s: &mut State| {
            if let Some(op) = build(s) {
                s.policy_edit(kind, which, slot, op);
            }
        });
    }
    // `FORM_CLASS`: a column on a phone, a row from `sm`.
    let form_box = if phone {
        col()
            .key("form")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(8.0)
            .items_stretch()
            .children(form)
            .child(button)
    } else {
        row()
            .key("form")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(8.0)
            .items_center()
            .children(form)
            .child(button)
    };
    rows.push(form_box);
    let mut content = vec![card(t, &format!("{slot}-card"), rows)];
    if let Some(error) = scope.error(slot) {
        content.push(failure(t, &format!("{slot}-error"), error));
    }
    described(t, slot, label, description, vec![], content)
}

/// A draft field bound to `key` in [`crate::settings_policy::PoliciesUi`].
/// Enter runs `submit`, as the form's submit does.
#[allow(clippy::too_many_arguments)]
pub fn draft(
    s: &State,
    t: &Tokens,
    key: &'static str,
    label: String,
    placeholder: &str,
    disabled: bool,
    phone: bool,
    submit: fn(&mut State),
) -> El {
    let empty = TextEdit::new("");
    let edit = s.policies.draft_edit(key).unwrap_or(&empty);
    let field = crate::project_settings_view::field(t, edit, label, placeholder, true, phone)
        .key(key)
        .grow(1.0)
        .min_w(0.0);
    if disabled {
        return field;
    }
    field
        .on_edit(move |s: &mut State| s.policies.draft_mut(key))
        .on_submit(move |s: &mut State, _tx: &mut rune::Tx| submit(s))
}
