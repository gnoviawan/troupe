//! The lines between commands in the scrollback (`command-separators.ts`): Troupe's prompt
//! mark (`OSC 133;A;termul`) gets a line along its row's top when the host's spacer left a
//! blank row above it and output sits further up. Plain `133;A` marks, marks on the alternate
//! screen and a second mark on a marked row draw nothing. `ED 0` on the normal screen drops the
//! lines at and below the cursor row, as React disposes their markers.
//!
//! The mark is not authenticated; any output can forge one, so the line is only drawn.

use crate::term::Emu;

impl Emu {
    /// Troupe's prompt mark landed on line `anchor` of the normal buffer.
    pub(crate) fn mark_separator(&mut self, anchor: usize) {
        let lines = &mut self.normal.lines;
        let Some(above) = anchor.checked_sub(1) else { return };
        if lines.get(above).is_some_and(|l| !l.is_blank()) {
            return;
        }
        if !lines.range(..anchor.min(lines.len())).any(|l| !l.is_blank()) {
            return;
        }
        let Some(line) = lines.get_mut(anchor) else { return };
        if !line.separator {
            line.separator = true;
            line.touch();
        }
    }

    /// `ED 0` from screen row `y`: the normal screen's lines at and below it lose their lines.
    pub(crate) fn drop_separators_below(&mut self, y: usize) {
        if self.alt_active {
            return;
        }
        let b = &mut self.normal;
        let from = b.base(self.rows) + y;
        for line in b.lines.range_mut(from..) {
            if line.separator {
                line.separator = false;
                line.touch();
            }
        }
    }
}
