//! Lucide's icons by name, for the names a program writes. The shapes are Lucide's own (ISC,
//! `lucide-LICENSE.txt`), one icon to a line of `lucide.txt` with its older names beside it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::LazyLock;

use rune::{El, OwnedIcon, icon};

static SHAPES: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let lines = include_str!("lucide.txt").lines().filter_map(|line| line.split_once('\t'));
    lines.flat_map(|(names, body)| names.split(',').map(move |name| (name, body))).collect()
});

/// Drawn for a name Lucide does not have.
const UNKNOWN: &str = "circle-help";

/// `MapPin`, `map_pin` and `map pin` all name `map-pin`.
fn canonical(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let mut before = ' ';
    for c in name.trim().chars() {
        let starts = (c.is_ascii_uppercase() && before.is_ascii_alphanumeric() && !before.is_ascii_uppercase()) || (c.is_ascii_digit() && before.is_ascii_alphabetic());
        if (starts || !c.is_ascii_alphanumeric()) && !out.ends_with('-') {
            out.push('-');
        }
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        }
        before = c;
    }
    out.trim_matches('-').to_owned()
}

/// Whether Lucide has an icon of this name.
pub(super) fn known(name: &str) -> bool {
    SHAPES.contains_key(name) || SHAPES.contains_key(canonical(name).as_str())
}

/// The icon that stands for a category of them, for a name Lucide does not have.
pub(super) fn of_category(category: &str) -> &'static str {
    match canonical(category).as_str() {
        "accessibility" => "accessibility",
        "account" => "user",
        "animals" => "cat",
        "arrows" => "arrow-right",
        "brands" => "box",
        "buildings" => "building",
        "charts" => "chart-line",
        "communication" => "message-square",
        "connectivity" => "wifi",
        "cursors" => "mouse-pointer",
        "design" => "palette",
        "development" => "code",
        "devices" => "smartphone",
        "emoji" => "smile",
        "files" => "file",
        "finance" => "dollar-sign",
        "food-beverage" => "cooking-pot",
        "gaming" => "gamepad",
        "home" => "house",
        "layout" => "layout",
        "mail" => "mail",
        "math" => "calculator",
        "medical" => "heart-pulse",
        "multimedia" => "music",
        "nature" => "tree-pine",
        "navigation" => "map-pin",
        "notifications" => "bell",
        "people" => "users",
        "photography" => "camera",
        "science" => "microscope",
        "seasons" => "sun",
        "security" => "shield",
        "shapes" => "circle",
        "shopping" => "shopping-cart",
        "social" => "share-2",
        "sports" => "trophy",
        "sustainability" => "leaf",
        "text" => "type",
        "time" => "clock",
        "tools" => "wrench",
        "transportation" => "car",
        "travel" => "plane",
        "weather" => "cloud",
        _ => "circle-dot",
    }
}

/// The icon `name` in the text's colour, or None for an empty name.
pub(super) fn glyph(name: &str, size: f32) -> Option<El> {
    thread_local! {
        // An icon's identity is its handle, so each name keeps one.
        static DRAWN: RefCell<HashMap<&'static str, OwnedIcon>> = RefCell::default();
    }
    if name.trim().is_empty() {
        return None;
    }
    let body = |name: &str| SHAPES.get_key_value(name);
    let (name, body) = body(name).or_else(|| body(&canonical(name))).or_else(|| body(UNKNOWN))?;
    let owned = DRAWN.with_borrow_mut(|drawn| {
        if let Some(icon) = drawn.get(name) {
            return Some(icon.clone());
        }
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
        );
        let icon = OwnedIcon::from_restricted_svg(*name, &svg).ok()?;
        drawn.insert(name, icon.clone());
        Some(icon)
    })?;
    Some(icon(owned, size))
}

#[cfg(test)]
#[path = "glyph_tests.rs"]
mod tests;
