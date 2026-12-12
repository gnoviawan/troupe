//! Handler coverage: every id the keyboard can fire and every row the command palette can show
//! must reach a real action instead of the "Not in the Rune client yet" placeholder toast. A new
//! id that falls through fails these tests until it gets a handler or an entry in `UNHANDLED`
//! with the React behavior it still needs. The L2 units empty that list; L4 deletes the toast.

use model::shortcuts;
use rune::Tx;

use crate::keys::{self, Dispatch};
use crate::tests::loaded;

/// Ids that still end in the placeholder toast, with the React behavior each must reach. Empty
/// today: #2553 gave every shortcut and palette row an action. Keep the list exact, so a stale
/// entry fails and a newly unhandled id has to be named here.
const UNHANDLED: &[(&str, &str)] = &[];

/// The ids a dispatch left unhandled, in discovery order.
fn dispatch_unhandled(ids: &[String], mut run: impl FnMut(&str) -> Dispatch) -> Vec<String> {
    let mut unhandled = Vec::new();
    for id in ids {
        if run(id) == Dispatch::Unhandled {
            unhandled.push(id.clone());
        }
    }
    unhandled
}

/// The allowlisted ids, sorted, with their reasons checked so an entry cannot be added silently.
fn allowed() -> Vec<String> {
    let mut ids = Vec::with_capacity(UNHANDLED.len());
    for (id, reason) in UNHANDLED {
        assert!(!reason.is_empty(), "{id} needs a one-line reason");
        ids.push((*id).to_owned());
    }
    ids.sort_unstable();
    ids
}

fn assert_all_handled(area: &str, ids: &[String], mut run: impl FnMut(&str) -> Dispatch) {
    let mut unhandled = dispatch_unhandled(ids, &mut run);
    unhandled.sort_unstable();
    assert_eq!(
        unhandled,
        allowed(),
        "{area}: these ids still fall through to the placeholder toast; give each a handler or \
         list it in UNHANDLED with the React action it needs"
    );
}

/// Every binding in the keymap, desktop and web (`shortcuts::defaults`).
#[test]
fn every_shortcut_id_has_a_handler() {
    let ids: Vec<String> = shortcuts::defaults(keys::platform())
        .0
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids.len(), 25, "the keymap's default shortcuts");
    assert_all_handled("shortcuts", &ids, |id| {
        let mut state = loaded();
        state.fire(id, &mut Tx::default())
    });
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
    assert_all_handled("palette", &ids, |id| {
        let mut state = loaded();
        state.run_command(id)
    });
}
