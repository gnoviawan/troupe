//! Handler coverage: every id the keyboard can fire and every row the command palette can show
//! reaches a real action. An id with no handler only logs a warning and reports `Unhandled`; it
//! never puts a placeholder toast on screen, and the old placeholder copy cannot come back.

use model::shortcuts;
use rune::Tx;

use crate::keys::{self, Dispatch};
use crate::tests::loaded;

/// The ids a dispatch left unhandled, sorted.
fn dispatch_unhandled(ids: &[String], mut run: impl FnMut(&str) -> Dispatch) -> Vec<String> {
    let mut unhandled: Vec<String> = ids.iter().filter(|id| run(id) == Dispatch::Unhandled).cloned().collect();
    unhandled.sort_unstable();
    unhandled
}

/// Every binding in the keymap, desktop and web (`shortcuts::defaults`).
#[test]
fn every_shortcut_id_has_a_handler() {
    let ids: Vec<String> = shortcuts::defaults(keys::platform())
        .0
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert!(
        ids.iter().any(|id| id == "settings") && ids.iter().any(|id| id == "zoomIn"),
        "the keymap was walked: {ids:?}"
    );
    let unhandled = dispatch_unhandled(&ids, |id| {
        let mut state = loaded();
        state.fire(id, &mut Tx::default())
    });
    assert_eq!(unhandled, Vec::<String>::new(), "shortcut ids without a handler");
}

/// Every row the palette builds for the desktop shell and for the phone shell.
#[test]
fn every_palette_row_id_has_a_handler() {
    let mut ids = Vec::new();
    for phone in [false, true] {
        let state = loaded();
        for row in crate::palette::rows(&state, phone) {
            if !ids.contains(&row.id) {
                ids.push(row.id);
            }
        }
    }
    assert!(
        ids.iter().any(|id| id == "new-terminal") && ids.iter().any(|id| id == "new-project"),
        "both shells' rows were walked"
    );
    let unhandled = dispatch_unhandled(&ids, |id| {
        let mut state = loaded();
        state.run_command(id)
    });
    assert_eq!(unhandled, Vec::<String>::new(), "palette row ids without a handler");
}

/// An unknown shortcut id falls through quietly: `Unhandled`, and no toast.
#[test]
fn an_unknown_shortcut_is_unhandled_without_a_toast() {
    let mut state = loaded();
    let before = state.toasts.visible().len();
    assert_eq!(state.fire("noSuchShortcut", &mut Tx::default()), Dispatch::Unhandled);
    assert_eq!(state.toasts.visible().len(), before, "no toast for an unhandled shortcut");
}

/// An unknown palette command falls through quietly: `Unhandled`, and no toast.
#[test]
fn an_unknown_palette_command_is_unhandled_without_a_toast() {
    let mut state = loaded();
    let before = state.toasts.visible().len();
    assert_eq!(state.run_command("no-such-command"), Dispatch::Unhandled);
    assert_eq!(state.toasts.visible().len(), before, "no toast for an unhandled command");
}

/// Every `.rs` file under `dir`, recursively.
fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// The placeholder copy is gone from every Rune crate's sources and must not come back: a
/// missing action gets a handler, not a "not yet" toast or page.
#[test]
fn no_rune_source_says_not_in_the_rune_client_yet() {
    // Built from parts so this file does not match itself.
    let needle = ["not in the rune", " client yet"].concat();
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    rust_files(&crates, &mut files);
    assert!(
        files.iter().any(|f| f.ends_with("app/src/keys.rs")),
        "the walk reached the app crate's sources"
    );
    let hits: Vec<String> = files
        .iter()
        .filter(|f| !f.components().any(|c| c.as_os_str() == "target"))
        .filter(|f| std::fs::read_to_string(f).is_ok_and(|text| text.to_lowercase().contains(&needle)))
        .map(|f| f.display().to_string())
        .collect();
    assert_eq!(hits, Vec::<String>::new(), "placeholder copy came back");
}
