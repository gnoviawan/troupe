//! A group's mark: its first two faces overlapped, the lead in front of the line.

use model::crew_groups::CrewGroupView;
use rune::{Color, El, el, icon, row};

use crate::State;

/// The space around the front face, so the two read apart.
const RING: f32 = 1.5;

/// `side` is the whole mark, and each of its two circles takes two thirds of it. A group always has
/// two, so it never looks like one person: a grey one with "+" stands where a member is missing.
/// `ground` is what it sits on.
/// Decorative: the caller names it.
pub(super) fn faces(s: &State, group: &CrewGroupView, side: f32, ground: Color) -> El {
    let c = &s.tokens().colors;
    let members: Vec<_> = group.lead_first().filter_map(|id| s.crew.members.iter().find(|m| m.id == id)).take(2).collect();
    let face = side * 2.0 / 3.0;
    let mut out = el().size(side, side).shrink_by(0.0).a11y_hidden();
    for n in 0..2 {
        let at = if n == 0 { 0.0 } else { side - face };
        if n > 0 {
            let plate = face + 2.0 * RING;
            out = out.child(el().key("ring").absolute(at - RING, at - RING).size(plate, plate).radius(plate / 2.0).fill(ground));
        }
        let Some(member) = members.get(n) else {
            let place = row().key(format!("place{n}")).absolute(at, at).size(face, face).radius(face / 2.0).center();
            let plus = (n > 0).then(|| icon(&theme::icons::PLUS, face * 0.6).color(c.muted_foreground));
            out = out.child(place.fill(c.foreground.alpha(0.10)).children(plus));
            continue;
        };
        out = out.child(
            el().key(format!("face{n}"))
                .absolute(at, at)
                .size(face, face)
                .child(super::member_view::avatar(s, member, face, ui::crew_face::Motion::Still)),
        );
    }
    out
}
