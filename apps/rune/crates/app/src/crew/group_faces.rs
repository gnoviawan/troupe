//! A group's mark: its first two faces overlapped, the lead in front of the line.

use model::crew_groups::CrewGroupView;
use rune::{El, el};

use crate::State;

/// `side` is the whole mark; each face takes two thirds of it. Decorative: the caller names it.
pub(super) fn faces(s: &State, group: &CrewGroupView, side: f32) -> El {
    let face = side * 2.0 / 3.0;
    let members = group.lead_first().filter_map(|id| s.crew.members.iter().find(|m| m.id == id));
    let mut out = el().size(side, side).a11y_hidden();
    for (n, member) in members.take(2).enumerate() {
        let at = if n == 0 { 0.0 } else { side - face };
        out = out.child(
            el().key(format!("face{n}"))
                .absolute(at, at)
                .size(face, face)
                .child(super::member_view::avatar(s, member, face, ui::crew_face::Motion::Still)),
        );
    }
    out
}
