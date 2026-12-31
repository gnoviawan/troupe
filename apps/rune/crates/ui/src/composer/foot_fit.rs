//! How the row under the card shares its width. What went wrong and what still has to happen (a
//! detached HEAD, a repository to download) always shows. The effort goes before any name is cut, a
//! cut name keeps a readable start, the status shortens before a name goes, and a chip without room
//! for one shows its icon alone. A
//! row too narrow even for that puts the working copy on a line of its own.

use rune::TextStyle;

/// The least of a name worth showing: "Current…".
const READABLE: f32 = 56.0;
/// A chip's sides, icon, chevron and the gaps between them, with a name and without one.
const BESIDE: f32 = 52.0;
const ALONE: f32 = 46.0;

pub(super) fn text_width(words: &str, font: TextStyle) -> f32 {
    rune::text::advance(words, font).ceil()
}

/// A chip or a label with a name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Name {
    width: f32,
    /// The rest of the chip beside its name, and the whole chip without it.
    beside: f32,
    alone: f32,
}

impl Name {
    /// A chip with a menu, `more` wider than its icon, name and chevron, whose name takes `most`.
    pub(super) fn chip(words: &str, font: TextStyle, most: f32, more: f32) -> Self {
        Name { width: text_width(words, font).min(most), beside: BESIDE + more, alone: ALONE + more }
    }

    /// A label: an icon and its words.
    pub(super) fn label(words: &str, font: TextStyle) -> Self {
        Name { width: text_width(words, font), beside: 32.0, alone: 26.0 }
    }

    /// The least width the chip draws at.
    pub(super) fn least(&self, named: bool) -> f32 {
        if named { self.beside + self.width.min(READABLE) } else { self.alone }
    }
}

/// A status, whole and in short.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Status {
    pub whole: f32,
    pub short: f32,
}

/// What one line of the row holds: its names, the first to give up its own first, and the chips
/// without one with every gap.
#[derive(Clone, Debug, Default)]
pub(super) struct Line {
    pub names: Vec<Name>,
    pub fixed: f32,
}

impl Line {
    fn full(&self) -> f32 {
        self.fixed + self.names.iter().map(|n| n.beside + n.width).sum::<f32>()
    }

    pub(super) fn least(&self, named: &[bool]) -> f32 {
        self.fixed + self.names.iter().zip(named).map(|(n, &named)| n.least(named)).sum::<f32>()
    }

    /// Which names show in `width` beside the status, and whether that is short: it shortens before
    /// a name goes. None when not even the icons fit.
    fn share(&self, width: f32, status: Status) -> Option<(Vec<bool>, bool)> {
        let len = self.names.len();
        (0..=len).map(|gone| (0..len).map(|n| n >= gone).collect::<Vec<_>>()).find_map(|named| {
            let room = width - self.least(&named);
            [(status.whole, false), (status.short, true)].into_iter().find(|(status, _)| *status <= room).map(|(_, short)| (named, short))
        })
    }
}

/// What the row holds.
#[derive(Clone, Debug, Default)]
pub(super) struct Row {
    pub place: Line,
    pub status: Status,
    pub chips: Line,
    pub effort: f32,
    /// The row's own sides, and the least between the working copy and the chips.
    pub sides: f32,
    pub gap: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lines {
    One,
    /// The working copy has a line of its own.
    Two,
    /// Not even its icons fit one line, so it wraps.
    Wrapped,
}

/// How the row draws: which names show, and in how many lines.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Fit {
    pub place: Vec<bool>,
    pub chips: Vec<bool>,
    pub effort: bool,
    pub short_status: bool,
    pub lines: Lines,
}

impl Row {
    /// The row `width` wide; none before the first layout, when everything shows.
    pub(super) fn fit(&self, width: Option<f32>) -> Fit {
        let shown = |named: Vec<bool>, effort, short_status, lines| {
            let (place, chips) = named.split_at(self.place.names.len());
            Fit { place: place.to_vec(), chips: chips.to_vec(), effort, short_status, lines }
        };
        let all = Line {
            names: [&self.place.names[..], &self.chips.names].concat(),
            fixed: self.place.fixed + self.chips.fixed + self.gap,
        };
        let width = width.map_or(f32::INFINITY, |w| w - self.sides);
        if all.full() + self.status.whole + self.effort <= width {
            return shown(vec![true; all.names.len()], true, false, Lines::One);
        }
        if let Some((named, short)) = all.share(width, self.status) {
            return shown(named, false, short, Lines::One);
        }
        let place = self.place.share(width, self.status);
        let lines = if place.is_some() { Lines::Two } else { Lines::Wrapped };
        let (place, short) = place.unwrap_or_else(|| (vec![false; self.place.names.len()], true));
        let chips = self.chips.share(width, Status::default()).map_or_else(|| vec![false; self.chips.names.len()], |(named, _)| named);
        shown([place, chips].concat(), self.chips.full() + self.effort <= width, short, lines)
    }
}
