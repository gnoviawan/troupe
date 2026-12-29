//! The measures of a transcript that another page takes over so that its talk looks like this one:
//! a group's in Code.

use rune::TextStyle;

use crate::IconActionSize;
use crate::type_::sans;

/// What the transcript keeps free at each side of its column.
pub const SIDE: f32 = 20.0;
/// What a row keeps free over and under itself. The line with who speaks has it over itself too.
pub const ROW: f32 = 8.0;
/// Between what somebody wrote and the actions under it.
pub const OVER_ACTIONS: f32 = 4.0;
/// How high the actions under a message are where a pointer shows them.
pub const ACTIONS: f32 = IconActionSize::Sm.side();
/// The widest a person's message goes, of the column.
pub const WIDEST: f32 = 0.85;
/// The face of who speaks, in the line over the words. The line is as high.
pub const FACE: f32 = 20.0;
/// Between the face, the name and the time.
pub const BESIDE_FACE: f32 = 8.0;

/// The letters of that line: the name, and lighter the time.
pub const fn speaker(phone: bool, weight: f32) -> TextStyle {
    sans(if phone { 15.0 } else { 12.0 }, weight, FACE)
}
