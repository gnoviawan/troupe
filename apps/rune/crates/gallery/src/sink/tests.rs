//! The kitchen sink stays complete: every name `ui::base` and `ui::overlay` export for use is drawn
//! by the sink or by a scene it frames, and the page builds in both appearances.

use std::collections::BTreeSet;

use rune::{Env, Runtime};

use crate::{State, view};

/// Exports that are plumbing, not something drawn: state containers, history, sizes and flags a
/// drawn component already takes, and helpers the components share.
const NOT_DRAWN: &[&str] = &[
    "HistorySentinels",
    "HistoryStep",
    "Overlays",
    "SheetDrag",
    "SheetRelease",
    "Toasts",
    "Hold",
    "Minute",
    "Placement",
    "at_anchor",
    "at_point",
    "MenuEntry",
    "KbdKey",
    "READ_ONLY_SERVER_REASON",
    "ChipGlyph",
    "ChipLink",
    "ChipPaint",
    "BubbleChip",
    "BubbleLink",
    // The keys half of `resizable_handle_with`, for a caller whose drag is already wired.
    "resizable_handle_keys",
    // The trait behind the bar the ScrollArea cell shows.
    "ThinBar",
];

/// The names a module's `pub use` statements export, one statement at a time so a list rustfmt
/// wrapped over several lines counts too.
fn exports(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for stmt in src.split(';').map(str::trim).filter_map(|s| s.lines().map(str::trim).find(|l| l.starts_with("pub use ")).map(|_| s)) {
        let stmt = &stmt[stmt.find("pub use ").unwrap_or(0)..];
        let list = stmt.split_once("::").map_or("", |(_, rest)| rest);
        let names = if let Some((_, inner)) = list.split_once('{') { inner.trim_end_matches('}') } else { list.rsplit("::").next().unwrap_or(list) };
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            out.insert(name.to_owned());
        }
    }
    out
}

#[test]
fn draws_every_primitive() {
    let mut wanted = exports(include_str!("../../../ui/src/base/mod.rs"));
    wanted.extend(exports(include_str!("../../../ui/src/overlay/mod.rs")));
    let drawn = [
        include_str!("mod.rs"),
        include_str!("color.rs"),
        include_str!("type_.rs"),
        include_str!("shape.rs"),
        include_str!("motion.rs"),
        include_str!("components.rs"),
        include_str!("together.rs"),
        // The registry scenes the components section frames.
        include_str!("../components.rs"),
        include_str!("../overlays.rs"),
        include_str!("../kbd.rs"),
    ]
    .concat();
    let missing: Vec<&String> = wanted
        .iter()
        .filter(|name| !NOT_DRAWN.contains(&name.as_str()))
        .filter(|name| !drawn.contains(name.as_str()))
        .collect();
    assert!(missing.is_empty(), "the kitchen sink draws no {missing:?}: add a cell for each");
}

/// The agents tray's cells draw the same nested runs on the desktop and on the phone.
#[test]
fn draws_the_nested_agents_tray_and_its_sheet() {
    let mut rt = Runtime::new(State::default(), view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let left = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect[0]);
    let steps = |of: &dyn Fn(&str) -> String| ["audit", "parity", "diff", "fonts"].map(|run| left(&of(run)).unwrap_or_else(|| panic!("no {run}")));
    let words = steps(&|run| format!("subagent-termul-subagent:{run}-detail"));
    assert!(words.windows(2).all(|w| w[1] > w[0]), "each level steps in on the desktop: {words:?}");
    let words = steps(&|run| format!("agents-sheet-termul-subagent:{run}-detail"));
    assert!(words.windows(2).all(|w| w[1] > w[0]), "and on the phone: {words:?}");
    assert!(left("subagent-update-wake-0-open").is_some(), "an update opens a run the chat holds");
    assert!(left("subagent-update-wake-1").is_some() && left("subagent-update-wake-1-open").is_none(), "and one it dropped is plain");
}

/// A past turn's subagents: the desktop and the phone cell show the open line and the folded one.
#[test]
fn draws_the_subagents_of_past_turns() {
    let mut rt = Runtime::new(State::default(), view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let labels: Vec<String> = rt.elements().into_iter().filter_map(|e| e.label).collect();
    let count = |label: &str| labels.iter().filter(|l| *l == label).count();
    for label in ["Ran 4 agents", "Ran 1 agent", "Check parity snapshots, Done", "Review composer copy, Failed", "Find flaky composer tests, Stopped"] {
        assert!(count(label) >= 2, "{label}: {labels:?}");
    }
}

#[test]
fn builds_in_both_appearances() {
    for light in [false, true] {
        let state = State { light, ..State::default() };
        let mut rt = Runtime::new(state, view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("sink")), "light {light}");
    }
}

/// Every listed sample draws its menu, and a press opens each of the menus that take the keyboard.
#[test]
fn draws_every_composer_menu() {
    let mut rt = Runtime::new(State::default(), view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let drawn = |rt: &Runtime<State>, key: &str| rt.elements().iter().any(|e| e.key.as_deref() == Some(key));
    for (name, over) in super::menus::STATES {
        let key = format!("sink-menu-{}-menu", name.replace(' ', "-"));
        assert_eq!(drawn(&rt, &key), *over > 0.0, "{key}");
    }
    for part in ["add", "mode", "connectors"] {
        rt.update_if(|s, _| {
            s.overlays.open(super::menus::open_key(part, part));
            true
        });
        rt.frame(0.1);
        let surface = if part == "add" { "add-menu-menu".to_owned() } else { format!("{part}-menu") };
        assert!(drawn(&rt, &format!("sink-menu-{part}-{surface}")), "{part}");
        rt.update_if(|s, _| s.overlays.pop().is_some());
        rt.frame(0.1);
    }
}
