//! `Badge` (`components/ui/badge.tsx`): a 12 px semibold pill in five variants.

use rune::{Color, El, row, text};
use theme::Tokens;

use crate::paint::{PILL, pad};
use crate::type_::sans;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeVariant {
    #[default]
    Default,
    Secondary,
    Destructive,
    Outline,
    /// A quiet state beside a row's name, on any ground: a muted fill and the row's own weight.
    Neutral,
}

impl BadgeVariant {
    pub const ALL: [BadgeVariant; 5] = [
        BadgeVariant::Default,
        BadgeVariant::Secondary,
        BadgeVariant::Outline,
        BadgeVariant::Destructive,
        BadgeVariant::Neutral,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BadgeVariant::Default => "default",
            BadgeVariant::Secondary => "secondary",
            BadgeVariant::Destructive => "destructive",
            BadgeVariant::Outline => "outline",
            BadgeVariant::Neutral => "neutral",
        }
    }
}

pub struct Badge {
    label: String,
    variant: BadgeVariant,
}

impl Badge {
    pub fn new(label: impl Into<String>) -> Badge {
        Badge {
            label: label.into(),
            variant: BadgeVariant::Default,
        }
    }

    pub fn variant(mut self, v: BadgeVariant) -> Self {
        self.variant = v;
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let c = &t.colors;
        let (fill, ink, edge) = match self.variant {
            BadgeVariant::Default => (Some(c.primary_fill), c.primary_foreground, Color::TRANSPARENT),
            BadgeVariant::Secondary => (Some(c.secondary), c.secondary_foreground, Color::TRANSPARENT),
            BadgeVariant::Destructive => {
                (Some(c.destructive_fill), c.destructive_foreground, Color::TRANSPARENT)
            }
            BadgeVariant::Outline => (None, c.foreground, c.border),
            BadgeVariant::Neutral => (Some(c.muted), c.muted_foreground, Color::TRANSPARENT),
        };
        let (px, weight) = if self.variant == BadgeVariant::Neutral { (8.0, 400.0) } else { (11.0, 600.0) };
        // The 1 px border takes layout space in CSS and none in Rune: it joins the padding.
        let mut e = pad(row(), [3.0, px, 3.0, px])
            .radius(PILL)
            .border(1.0, edge)
            .child(text(self.label).font(sans(12.0, weight, 16.0)).color(ink));
        if let Some(f) = fill {
            e = e.fill(f);
        }
        e
    }
}
