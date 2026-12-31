//! `Kbd` (`components/ui/kbd.tsx`): a key chip for one key or a combo, drawn for the platform.
//! `mod` is ⌘ on a Mac and Ctrl elsewhere; `ctrl` is the Control key itself. A combo is a `+`
//! string (`"mod+shift+p"`) or a label the shortcut formatter already made (`"⇧⌘P"`,
//! `"Ctrl+Shift+P"`). The key table mirrors `src/renderer/lib/kbd-keys.ts`.

use rune::{El, KeyPlatform, el, row, text};
use theme::Tokens;

use crate::base::diff_stat_counts::tabular;
use crate::paint::{pad, shadows};
use crate::type_::{MICRO, sans};

/// `sm`: 18 px high (menus, hints, tooltips). `md`: 22 px high (lists, help sheets).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KbdSize {
    #[default]
    Sm,
    Md,
}

/// `Chip`: the control fill, a hairline edge and a 2 px bottom lip. `Keycap`: the raised
/// `.keycap` surface the Rail tooltips use, with no edge or lip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KbdSurface {
    #[default]
    Chip,
    Keycap,
}

/// One key as the chip draws it and a screen reader says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KbdKey {
    pub label: String,
    pub spoken: String,
    /// A one-character symbol (⌘ ⇧ ↵ ↑), drawn a touch larger.
    pub glyph: bool,
}

/// (id, Mac label, other label, Mac spoken, other spoken)
const NAMED: &[(&str, &str, &str, &str, &str)] = &[
    ("mod", "⌘", "Ctrl", "Command", "Control"),
    ("cmd", "⌘", "⌘", "Command", "Command"),
    ("ctrl", "⌃", "Ctrl", "Control", "Control"),
    ("alt", "⌥", "Alt", "Option", "Alt"),
    ("shift", "⇧", "Shift", "Shift", "Shift"),
    ("enter", "↵", "Enter", "Return", "Enter"),
    ("esc", "Esc", "Esc", "Escape", "Escape"),
    ("tab", "Tab", "Tab", "Tab", "Tab"),
    ("space", "Space", "Space", "Space", "Space"),
    ("backspace", "⌫", "Backspace", "Delete", "Backspace"),
    ("delete", "⌦", "Del", "Forward delete", "Delete"),
    ("up", "↑", "↑", "Up arrow", "Up arrow"),
    ("down", "↓", "↓", "Down arrow", "Down arrow"),
    ("left", "←", "←", "Left arrow", "Left arrow"),
    ("right", "→", "→", "Right arrow", "Right arrow"),
    ("pageup", "PgUp", "PgUp", "Page up", "Page up"),
    ("pagedown", "PgDn", "PgDn", "Page down", "Page down"),
    ("home", "Home", "Home", "Home", "Home"),
    ("end", "End", "End", "End", "End"),
];

const ALIAS: &[(&str, &str)] = &[
    ("command", "cmd"),
    ("meta", "cmd"),
    ("⌘", "cmd"),
    ("control", "ctrl"),
    ("⌃", "ctrl"),
    ("option", "alt"),
    ("opt", "alt"),
    ("⌥", "alt"),
    ("⇧", "shift"),
    ("return", "enter"),
    ("↵", "enter"),
    ("⏎", "enter"),
    ("escape", "esc"),
    ("del", "delete"),
    ("⌫", "backspace"),
    ("⌦", "delete"),
    ("arrowup", "up"),
    ("uparrow", "up"),
    ("↑", "up"),
    ("arrowdown", "down"),
    ("downarrow", "down"),
    ("↓", "down"),
    ("arrowleft", "left"),
    ("leftarrow", "left"),
    ("←", "left"),
    ("arrowright", "right"),
    ("rightarrow", "right"),
    ("→", "right"),
    ("pgup", "pageup"),
    ("pgdn", "pagedown"),
];

const SPOKEN: &[(&str, &str)] = &[
    (".", "Period"),
    (",", "Comma"),
    ("/", "Slash"),
    ("\\", "Backslash"),
    ("?", "Question mark"),
    ("[", "Left bracket"),
    ("]", "Right bracket"),
    ("-", "Minus"),
    ("+", "Plus"),
    ("=", "Equals"),
    (";", "Semicolon"),
    ("'", "Quote"),
    ("`", "Backtick"),
];

const MAC_GLYPHS: [char; 4] = ['⌃', '⌥', '⇧', '⌘'];

/// Split a combo into its keys: `"mod+k"` and `"Ctrl+K"` on `+`; `"⇧⌘P"` splits its leading
/// modifier glyphs off the key. A lone `+` stays a key.
pub fn split_keys(keys: &str) -> Vec<String> {
    let text = keys.trim();
    if text.is_empty() {
        return Vec::new();
    }
    if text.chars().count() > 1 && text.contains('+') {
        return text.split('+').map(str::trim).filter(|k| !k.is_empty()).map(str::to_owned).collect();
    }
    let mut parts = Vec::new();
    let mut rest = text;
    while rest.chars().count() > 1 {
        let Some(first) = rest.chars().next() else { break };
        if !MAC_GLYPHS.contains(&first) {
            break;
        }
        parts.push(first.to_string());
        rest = &rest[first.len_utf8()..];
    }
    parts.push(rest.to_owned());
    parts
}

/// One key described for `mac` (true) or Windows and Linux (false).
pub fn describe_key(raw: &str, mac: bool) -> KbdKey {
    let key = raw.trim();
    let lower = key.to_lowercase();
    let id = ALIAS
        .iter()
        .find(|(from, _)| *from == lower || *from == key)
        .map_or(lower.as_str(), |(_, to)| to);
    if let Some(&(_, mac_label, other_label, mac_spoken, other_spoken)) = NAMED.iter().find(|(n, ..)| *n == id) {
        let label = if mac { mac_label } else { other_label };
        return KbdKey {
            label: label.to_owned(),
            spoken: (if mac { mac_spoken } else { other_spoken }).to_owned(),
            glyph: label.chars().count() == 1,
        };
    }
    let label = if key.chars().count() == 1 { key.to_uppercase() } else { key.to_owned() };
    let spoken = SPOKEN.iter().find(|(k, _)| *k == key).map_or(label.clone(), |(_, s)| (*s).to_owned());
    KbdKey { label, spoken, glyph: false }
}

/// Every key of a combo, described for `mac`.
pub fn describe_keys(keys: &str, mac: bool) -> Vec<KbdKey> {
    split_keys(keys).iter().map(|k| describe_key(k, mac)).collect()
}

/// A key chip; build it with [`Kbd::build`] or the [`kbd`] shorthand.
pub struct Kbd {
    keys: String,
    size: KbdSize,
    surface: KbdSurface,
    mac: Option<bool>,
}

impl Kbd {
    pub fn new(keys: impl Into<String>) -> Kbd {
        Kbd { keys: keys.into(), size: KbdSize::Sm, surface: KbdSurface::Chip, mac: None }
    }
    pub fn size(mut self, size: KbdSize) -> Self {
        self.size = size;
        self
    }
    pub fn surface(mut self, surface: KbdSurface) -> Self {
        self.surface = surface;
        self
    }
    /// Draw for a Mac (true) or Windows and Linux (false); detected when left unset.
    pub fn mac(mut self, mac: bool) -> Self {
        self.mac = Some(mac);
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let c = &t.colors;
        let mac = self.mac.unwrap_or(KeyPlatform::current() == KeyPlatform::Mac);
        let parts = describe_keys(&self.keys, mac);
        if parts.is_empty() {
            // Nothing to show: an out-of-flow point, so it takes neither room nor a gap.
            return el().absolute(0.0, 0.0).a11y_hidden();
        }
        let (h, radius) = match self.size {
            KbdSize::Sm => (18.0, 5.0),
            KbdSize::Md => (22.0, 6.0),
        };
        let spoken = parts.iter().map(|p| p.spoken.as_str()).collect::<Vec<_>>().join(" ");
        let keys = row()
            .items_center()
            .gap(if mac { 1.0 } else { 3.0 })
            .a11y_hidden()
            .children(parts.into_iter().map(|p| {
                let size = if p.glyph { MICRO * 1.1 } else { MICRO };
                // `tracking-[0.02em] tabular-nums`.
                let font = tabular(sans(size, 500.0, 12.0).tracking(TRACKING_EM * MICRO));
                text(p.label).font(font).color(c.muted_foreground)
            }));
        let chip = pad(row(), padding(self.size, self.surface))
            .h(h)
            .min_w(h)
            .items_center()
            .justify_center()
            .radius(radius)
            .label(spoken)
            .child(keys);
        match self.surface {
            KbdSurface::Chip => chip.fill(c.control_fill).border_sides(CHIP_EDGE, c.border),
            KbdSurface::Keycap => shadows(chip.fill(c.keycap_fill), &t.shadows.keycap_shadow),
        }
    }
}

/// `tracking-[0.02em]` on the key labels, in ems.
pub const TRACKING_EM: f32 = 0.02;
/// The chip's edge: a hairline with a 2 px lip under it (top, right, bottom, left).
const CHIP_EDGE: [f32; 4] = [1.0, 1.0, 2.0, 1.0];

/// Padding (top, right, bottom, left). A Rune border takes no room, so the chip pads by its
/// edge as CSS's border box would: `px-[5px]` (`md`: 6) plus the hairline, and the edge's 1 px
/// top and 2 px lip. The keycap has no edge.
pub fn padding(size: KbdSize, surface: KbdSurface) -> [f32; 4] {
    let px = match size {
        KbdSize::Sm => 5.0,
        KbdSize::Md => 6.0,
    };
    match surface {
        KbdSurface::Chip => [CHIP_EDGE[0], px + CHIP_EDGE[1], CHIP_EDGE[2], px + CHIP_EDGE[3]],
        KbdSurface::Keycap => [0.0, px, 0.0, px],
    }
}

/// A small chip for `keys` ("mod+k", "Esc", "⇧⌘P"), drawn for this platform.
pub fn kbd(t: &Tokens, keys: impl Into<String>) -> El {
    Kbd::new(keys).build(t)
}

#[cfg(test)]
#[path = "kbd_tests.rs"]
mod tests;
