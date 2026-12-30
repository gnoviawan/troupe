//! What a press and a drag select, as CodeMirror's `basicMouseSelection`: by character, by word
//! after two clicks, by line after three, and on from the selection with Shift.

use std::ops::Range;

use crate::motion::group;
use crate::{Editor, Selection, clusters, line_len};

/// Where the pointer is: the closest place between two characters, and whether it is after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    pub at: usize,
    pub after: bool,
}

/// A press that a drag can go on from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pressed {
    spot: Spot,
    clicks: u32,
    /// The selection that Shift goes on from.
    extends: Option<Selection>,
}

impl Editor {
    pub(crate) fn press(&mut self, spot: Spot, clicks: u32, shift: bool) {
        let spot = self.on_a_character(spot);
        self.go_on(Pressed { spot, clicks, extends: shift.then_some(self.sel) }, spot);
    }

    pub(crate) fn drag(&mut self, spot: Spot) {
        // The text can have changed since the press, or been loaded again without one.
        let anchor = Spot { at: self.sel.anchor, after: false };
        let pressed = self.pressed.unwrap_or(Pressed { spot: anchor, clicks: 1, extends: None });
        let start = self.on_a_character(pressed.spot);
        let extends = pressed.extends.map(|sel| Selection { anchor: self.whole_character(sel.anchor), ..sel });
        self.go_on(Pressed { spot: start, extends, ..pressed }, self.on_a_character(spot));
    }

    fn go_on(&mut self, pressed: Pressed, spot: Spot) {
        self.pressed = Some(pressed);
        self.sel = self.pointed(pressed, spot);
        let whole = pressed.extends.is_none() && spot.at == pressed.spot.at;
        self.undirected = whole.then_some(self.sel);
    }

    fn on_a_character(&self, spot: Spot) -> Spot {
        Spot { at: self.whole_character(spot.at), ..spot }
    }

    fn pointed(&self, pressed: Pressed, spot: Spot) -> Selection {
        let Pressed { spot: start, clicks, extends } = pressed;
        let Range { start: from, end: to } = self.clicked(spot, clicks);
        if let Some(Selection { anchor, .. }) = extends {
            if from <= anchor && to >= anchor {
                return Selection { anchor: from, head: to };
            }
            return Selection { anchor, head: if from < anchor { from } else { to } };
        }
        if spot.at == start.at {
            return Selection { anchor: from, head: to };
        }
        let first = self.clicked(start, clicks);
        if first.start < from {
            Selection { anchor: first.start, head: to.max(first.end) }
        } else {
            Selection { anchor: to.max(first.end), head: from }
        }
    }

    /// `rangeForClick`: what this many clicks at `spot` select.
    fn clicked(&self, spot: Spot, clicks: u32) -> Range<usize> {
        let line = self.text.char_to_line(spot.at);
        let start = self.text.line_to_char(line);
        let end = start + line_len(&self.text, line);
        match clicks {
            0 | 1 => spot.at..spot.at,
            2 if start == end => start..start,
            2 => {
                // The run of one group with the character that the pointer is on (`groupAt`).
                let stops: Vec<usize> = clusters::starts(&self.text, start, end).chain([end]).collect();
                let i = stops.partition_point(|stop| *stop < spot.at);
                let first = if i > 0 && (!spot.after || i + 1 == stops.len()) { i - 1 } else { i };
                let kind = |i: usize| group(self.words, &self.text, stops[i], stops[i + 1]);
                let wanted = kind(first);
                let same = |i: &usize| kind(*i) == wanted;
                let from = (0..first).rev().take_while(same).last().unwrap_or(first);
                let to = (first..stops.len() - 1).take_while(same).last().unwrap_or(first);
                stops[from]..stops[to + 1]
            }
            _ => start..(end + 1).min(self.text.len_chars()),
        }
    }
}
