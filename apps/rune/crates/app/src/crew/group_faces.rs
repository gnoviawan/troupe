//! A group's mark: its first two faces overlapped, the lead in front of the line.

use model::crew_groups::CrewGroupView;
use rune::{Color, El, el};

use crate::State;

/// The space around the front face, so the two read apart.
const RING: f32 = 1.5;

/// `side` is the whole mark; each face takes two thirds of it. `ground` is what it sits on.
/// Decorative: the caller names it.
pub(super) fn faces(s: &State, group: &CrewGroupView, side: f32, ground: Color) -> El {
    let face = side * 2.0 / 3.0;
    let members = group.lead_first().filter_map(|id| s.crew.members.iter().find(|m| m.id == id));
    let mut out = el().size(side, side).a11y_hidden();
    for (n, member) in members.take(2).enumerate() {
        let at = if n == 0 { 0.0 } else { side - face };
        if n > 0 {
            let plate = face + 2.0 * RING;
            out = out.child(el().key("ring").absolute(at - RING, at - RING).size(plate, plate).radius(plate / 2.0).fill(ground));
        }
        out = out.child(
            el().key(format!("face{n}"))
                .absolute(at, at)
                .size(face, face)
                .child(super::member_view::avatar(s, member, face, ui::crew_face::Motion::Still)),
        );
    }
    out
}
