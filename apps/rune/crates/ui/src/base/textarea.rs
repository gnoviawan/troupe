//! `Textarea` (`components/ui/textarea.tsx`): the `Input` surface over several lines, 80 px
//! tall at least and growing with its text, with the Input's 8 px radius. A caller that wants a
//! ceiling caps it (`.max_h(..)`) on the returned element.

use rune::{El, TextEdit};
use theme::Tokens;

use super::input::field;
use crate::pointer;

/// `min-h-[80px]`.
pub const MIN_HEIGHT: f32 = 80.0;

pub struct Textarea<'a> {
    edit: &'a TextEdit,
    placeholder: String,
    rows: u32,
    disabled: bool,
    coarse: bool,
    label: Option<String>,
}

impl<'a> Textarea<'a> {
    pub fn new(edit: &'a TextEdit) -> Textarea<'a> {
        Textarea {
            edit,
            placeholder: String::new(),
            rows: 2,
            disabled: false,
            coarse: false,
            label: None,
        }
    }
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = p.into();
        self
    }
    /// The fewest visible lines (`rows`); the box never drops below 80 px and grows past
    /// `rows` with its text.
    pub fn rows(mut self, rows: u32) -> Self {
        self.rows = rows;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    /// 16 px text for a touch screen; a coarse window pointer ([`pointer::coarse`]) turns it on
    /// as well.
    pub fn coarse(mut self, c: bool) -> Self {
        self.coarse = c;
        self
    }
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let coarse = self.coarse || pointer::coarse();
        let line = if coarse { 24.0 } else { 20.0 };
        let floor = (self.rows as f32 * line + 18.0).max(MIN_HEIGHT);
        field(t, self.edit, &self.placeholder, self.disabled, coarse, self.label, false)
            // A long link breaks instead of running out of the field's edge.
            .wrap_anywhere()
            .min_h(floor)
            .radius(8.0)
    }
}
