//! The Keyboard shortcuts page of App Preferences.

use model::shortcuts::{Shortcut, format_key_for_display};
use rune::{El, col, row, text};
use theme::Tokens;
use ui::settings::{Tone, card, group, toned_notice_with};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_view::RESET_SHORTCUTS;

/// `SHORTCUT_GROUPS`, in order; ids not listed fall into Other.
const SHORTCUT_GROUPS: [(&str, &[&str]); 5] = [
    (
        "General",
        &[
            "commandPalette",
            "commandPaletteAlt",
            "commandHistory",
            "newTerminal",
            "colorThemePicker",
            "settings",
        ],
    ),
    (
        "Tabs and panels",
        &[
            "newBrowserTab",
            "nextTerminal",
            "prevTerminal",
            "closeTab",
            "sidebarToggle",
            "toggleFileExplorer",
        ],
    ),
    ("Zoom", &["zoomIn", "zoomOut", "zoomReset"]),
    (
        "Files and search",
        &[
            "newProject",
            "saveFile",
            "fileExplorerRename",
            "fileExplorerDelete",
            "terminalSearch",
        ],
    ),
    (
        "Worktrees",
        &[
            "worktreeCreate",
            "worktreeSwitchNext",
            "worktreeSwitchPrev",
            "worktreeOpenTerminal",
            "worktreeSwitchRoot",
        ],
    ),
];

fn glyph(name: &str) -> &'static rune::Icon {
    theme::icons::named(name).expect("bundled icon")
}

/// `ShortcutRecorder` `variant="row"`: the label, "Default …" and its reset while the keys are
/// custom, then the recorder. A chord another shortcut holds stays pending under a danger
/// notice until Use anyway, another chord or Escape.
fn shortcut_row(s: &State, t: &Tokens, shortcut: &Shortcut) -> El {
    let c = &t.colors;
    let platform = s.shortcuts.platform;
    let id = shortcut.id.clone();
    let recording = s.keys.recording.as_deref() == Some(id.as_str());
    // A conflict is pending only while its row still records.
    let conflict = s
        .keys
        .conflict
        .as_ref()
        .filter(|(cid, _, _)| recording && *cid == id);
    let pending = conflict.map(|(_, key, _)| key.as_str());
    let customized = shortcut.custom_key.is_some();
    let shown = match pending {
        Some(key) => key,
        None if recording => "",
        None => shortcut.active_key(),
    };
    let mut keys = row()
        .key(format!("record-{id}"))
        .role("button")
        .label(format!("Record {} shortcut", shortcut.label))
        .min_h(24.0)
        .px(if recording { 8.0 } else { 4.0 })
        .py(2.0)
        .gap(4.0)
        .radius(6.0)
        .items_center()
        .focusable(true);
    keys = if recording {
        keys.fill(c.background).border(
            1.0,
            if conflict.is_some() {
                c.destructive
            } else {
                c.ring
            },
        )
    } else {
        keys.hover(c.foreground.alpha(0.04))
    };
    if shown.is_empty() {
        let word = if recording {
            "Press keys…"
        } else {
            "Not set"
        };
        keys = keys.child(
            text(word)
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground),
        );
    } else {
        let ink = if customized || pending.is_some() {
            c.foreground
        } else {
            c.secondary_foreground
        };
        for (i, part) in format_key_for_display(shown, platform)
            .split('+')
            .enumerate()
        {
            keys = keys.child(keycap(t, &format!("key-{i}"), part, ink));
        }
    }
    let rec = id.clone();
    let keys = keys.on_press(move |s: &mut State| {
        if s.keys.recording.as_deref() != Some(rec.as_str()) {
            s.keys.recording = Some(rec.clone());
            s.keys.conflict = None;
        }
    });
    let mut line = row()
        .key("line")
        .w_full()
        .min_h(24.0)
        .gap(12.0)
        .items_center()
        .child(
            text(shortcut.label.clone())
                .font(sans(12.0, 400.0, 16.0))
                .color(c.foreground)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if customized {
        let reset_id = id.clone();
        line = line
            .child(
                text(format!(
                    "Default {}",
                    format_key_for_display(&shortcut.default_key, platform)
                ))
                .key("default")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .single_line(),
            )
            .child(
                ui::quiet_icon_button(
                    t,
                    glyph("RotateCcw"),
                    format!("Reset {} shortcut to default", shortcut.label),
                    24.0,
                    13.0,
                )
                .key(format!("reset-{id}"))
                .on_press(move |s: &mut State| s.reset_shortcut(&reset_id)),
            );
    }
    let mut r = col()
        .key(format!("shortcut-{id}"))
        .role("group")
        .label(shortcut.label.clone())
        .w_full()
        .gap(8.0)
        .py(8.0)
        .pl(16.0)
        .pr(12.0)
        .items_stretch()
        .child(line.child(keys));
    if let Some((cid, key, holder)) = conflict {
        let (cid, key) = (cid.clone(), key.clone());
        let anyway = Button::new("Use anyway")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .key("use-anyway")
            .on_press(move |s: &mut State| s.rebind(&cid, key.clone()));
        r = r.child(toned_notice_with(
            t,
            "conflict",
            Tone::Danger,
            &format!(
                "Conflicts with \"{holder}\". Both commands keep these keys if you use it anyway."
            ),
            Some(anyway),
        ));
    }
    r
}

/// A keycap (`keycap` in a `kbd`): `h-5 min-w-5 px-1.5`, its ink set by whether the keys are
/// custom.
fn keycap(t: &Tokens, key: &str, part: &str, ink: rune::Color) -> El {
    row()
        .key(key.to_owned())
        .h(20.0)
        .min_w(20.0)
        .px(6.0)
        .radius(4.0)
        .justify_center()
        .items_center()
        .border(1.0, t.colors.border)
        .child(
            text(part.to_owned())
                .font(sans(12.0, 500.0, 16.0))
                .color(ink)
                .single_line(),
        )
}

pub fn shortcuts(s: &State, t: &'static Tokens, coarse: bool) -> Vec<El> {
    let query = s.settings_ui.shortcut_filter.text.trim().to_lowercase();
    let visible: Vec<&Shortcut> = s
        .shortcuts
        .shortcuts
        .0
        .iter()
        .map(|(_, sc)| sc)
        .filter(|sc| s.shortcuts.platform.desktop || sc.id != "newBrowserTab")
        .filter(|sc| {
            query.is_empty()
                || sc.label.to_lowercase().contains(&query)
                || sc.description.to_lowercase().contains(&query)
        })
        .collect();
    // `SettingsFilter` and a `size="sm"` `h-8` Reset all.
    let filter = ui::settings::filter(
        t,
        "shortcut-filter",
        &s.settings_ui.shortcut_filter,
        "Filter shortcuts",
        "Filter shortcuts",
        coarse,
        |e| e.on_edit(|s: &mut State| &mut s.settings_ui.shortcut_filter),
        |e| e.on_press(|s: &mut State| s.settings_ui.shortcut_filter = rune::TextEdit::new("")),
    )
    .grow(1.0);
    let reset = Button::new("Reset all")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Sm)
        .icon(theme::icons::named("RotateCcw").expect("bundled icon"))
        .build(t)
        .key("reset-shortcuts")
        .h(32.0)
        .label("Reset all shortcuts")
        .on_press(|s: &mut State| s.overlays.open(RESET_SHORTCUTS));
    let mut out = vec![
        row()
            .key("shortcut-tools")
            .w_full()
            .gap(8.0)
            .items_center()
            .child(filter)
            .child(reset),
    ];
    // The toolbar leads the page: the first group draws its top hairline under it.
    ui::settings::after_lead();
    let known: Vec<&str> = SHORTCUT_GROUPS
        .iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    let mut groups: Vec<(&str, Vec<&Shortcut>)> = SHORTCUT_GROUPS
        .iter()
        .map(|(title, ids)| {
            (
                *title,
                ids.iter()
                    .filter_map(|id| visible.iter().find(|sc| sc.id == *id).copied())
                    .collect(),
            )
        })
        .collect();
    groups.push((
        "Other",
        visible
            .iter()
            .filter(|sc| !known.contains(&sc.id.as_str()))
            .copied()
            .collect(),
    ));
    let groups: Vec<_> = groups
        .into_iter()
        .filter(|(_, items)| !items.is_empty())
        .collect();
    if groups.is_empty() {
        out.push(no_match(s, t));
    }
    for (title, items) in groups {
        let rows = items.into_iter().map(|sc| shortcut_row(s, t, sc)).collect();
        out.push(group(
            t,
            &format!("shortcuts-{title}"),
            title,
            vec![],
            vec![card(t, &format!("card-{title}"), rows)],
        ));
    }
    out
}

/// `No shortcuts match "…"` with Clear filter, in a card (`SETTINGS_CARD_CLASS`).
fn no_match(s: &State, t: &Tokens) -> El {
    let c = &t.colors;
    let query = s.settings_ui.shortcut_filter.text.trim();
    let clear = Button::new("Clear filter")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .key("clear-shortcut-filter")
        .on_press(|s: &mut State| s.settings_ui.shortcut_filter = rune::TextEdit::new(""));
    let body = col()
        .key("body")
        .w_full()
        .items_center()
        .gap(12.0)
        .px(16.0)
        .py(32.0)
        .child(
            text(format!("No shortcuts match \"{query}\"."))
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .wrap(),
        )
        .child(clear);
    card(t, "shortcuts-empty", vec![body])
}

#[cfg(test)]
#[path = "settings_shortcuts_tests.rs"]
mod tests;
