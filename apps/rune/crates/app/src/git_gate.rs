//! The read-only server gate on Git and GitHub writes (`WriteGate` +
//! `useServerAdmitsRemoteWrites`, `components/ui/write-gate.tsx`).
//!
//! React disables each write control and wraps it so the reason shows on hover and focus
//! (`BranchSection.tsx`, `CommitComposer.tsx`, `GitChangeList.tsx`/`rows.tsx`,
//! `GitDiffView.tsx` `HunkActionBar`, `GitPanelHeader.tsx`/`StashMenu.tsx`,
//! `GithubCommentComposer.tsx`, `GithubMergeControls.tsx`, ...). A disabled button cannot be
//! pressed there; Rune has keyboard paths past the buttons (the summary field's Enter, the
//! comment box's Cmd+Enter), so every write handler asks [`State::write_refused`] first and
//! does nothing on a read-only server. The host keeps refusing the write itself either way.

use rune::El;
use theme::Tokens;
use ui::base::{READ_ONLY_SERVER_REASON, write_gate};
use ui::overlay::MenuItem;

use crate::State;

impl State {
    /// True, with a log line, when the connected server refuses writes from this client: the
    /// caller then does nothing, as a disabled button does in React.
    pub(crate) fn write_refused(&self, write: &str) -> bool {
        if self.writes_admitted() {
            return false;
        }
        log::warn!("[write-gate] {write} refused: the server is read-only for remote clients");
        true
    }
}

/// `WriteGate` over `control`, gated when the server refuses writes. The control itself must
/// already be drawn disabled; this adds the reason on hover and focus.
pub(crate) fn gated(s: &State, t: &Tokens, control: El) -> El {
    write_gate(t, !s.writes_admitted(), control)
}

/// [`gated`] for views that carry the admission as a plain flag.
pub(crate) fn gated_if(refused: bool, t: &Tokens, control: El) -> El {
    write_gate(t, refused, control)
}

/// A menu row that says why it is off on a read-only server (`WriteGate focusable={false}`
/// with `WriteGateReason`). The row's own `disabled` state is set by the caller.
pub(crate) fn menu_gated(s: &State, item: MenuItem) -> MenuItem {
    if s.writes_admitted() { item } else { item.disabled(true).help(READ_ONLY_SERVER_REASON) }
}
