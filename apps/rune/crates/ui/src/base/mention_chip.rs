//! An inline @mention chip: a small circular portrait and the member's emphasized name on a
//! neutral foreground tint. It deliberately does not use the primary/blue token: a mention is
//! content, not a link or action.

use rune::{row, text, El, Image, PillStyle};
use theme::Tokens;

use crate::type_::sans;
use crate::Avatar;

/// The chip inside running text: a pill in a paragraph, a message field or a member's Markdown,
/// with the portrait as its image. It breaks over lines with the words around it. Its ground is
/// tight, or "Leo's" and a full stop after a name stand apart from it.
#[must_use]
pub fn mention_pill(t: &Tokens) -> PillStyle {
    PillStyle::new()
        .bg(t.colors.foreground.alpha(0.11))
        .fg(t.colors.foreground)
        .radius(6.0)
        .pad_x(2.0)
        .margin_x(0.0)
}

/// A mention chip sized in `em`s from its surrounding text. The default 14 pt text matches
/// field/body copy; chat prose can pass 16 pt with [`MentionChip::text_size`].
pub struct MentionChip {
    name: String,
    image: Option<Image>,
    text_size: f32,
}

impl MentionChip {
    pub fn new(name: impl Into<String>) -> MentionChip {
        MentionChip {
            name: name.into(),
            image: None,
            text_size: 14.0,
        }
    }

    /// An already-loaded portrait handle. As with [`Avatar`], the chip never starts IO.
    pub fn image(mut self, image: Image) -> Self {
        self.image = Some(image);
        self
    }

    /// The surrounding text size in points. Chip height is `1.4em` and the portrait `1.05em`.
    #[must_use]
    pub fn text_size(mut self, size: f32) -> Self {
        self.text_size = size.max(1.0);
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let size = self.text_size;
        let mut avatar = Avatar::inline(self.name.clone(), size);
        if let Some(image) = self.image {
            avatar = avatar.image(image);
        }
        row()
            .h(size * 1.4)
            .mx(1.0)
            .pl(2.0)
            .pr(6.0)
            .center()
            .gap(4.0)
            .radius(6.0)
            .fill(t.colors.foreground.alpha(0.11))
            .child(avatar.build(t).a11y_hidden())
            .child(
                text(self.name)
                    .font(sans(size, 600.0, size))
                    .color(t.colors.foreground)
                    .single_line(),
            )
    }
}
