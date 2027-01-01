//! Crew member portraits: a circle with an image when one is already loaded, initials on a
//! stable neutral tint otherwise, and the small presence dot the crew surfaces share.
//!
//! The component never loads or decodes anything itself. Its caller owns the `ImageCache` and
//! passes the already-resolved `rune::Image`, as chat attachments do.

use rune::{el, row, text, Color, El, Image, SurfaceFit};
use theme::Tokens;

use crate::type_::sans;

/// The fixed portrait sizes the crew design uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvatarSize {
    Px14,
    Px16,
    Px20,
    Px24,
    Px32,
    Px48,
    Px72,
}

impl AvatarSize {
    pub const ALL: [AvatarSize; 7] = [
        AvatarSize::Px14,
        AvatarSize::Px16,
        AvatarSize::Px20,
        AvatarSize::Px24,
        AvatarSize::Px32,
        AvatarSize::Px48,
        AvatarSize::Px72,
    ];

    #[must_use]
    pub fn px(self) -> f32 {
        match self {
            Self::Px14 => 14.0,
            Self::Px16 => 16.0,
            Self::Px20 => 20.0,
            Self::Px24 => 24.0,
            Self::Px32 => 32.0,
            Self::Px48 => 48.0,
            Self::Px72 => 72.0,
        }
    }
}

impl Default for AvatarSize {
    fn default() -> Self {
        Self::Px24
    }
}

/// Crew presence and attention states. The colours are tokens, never hard-coded hues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvatarStatus {
    Online,
    Working,
    NeedsYou,
    Paused,
    Offline,
}

impl AvatarStatus {
    pub const ALL: [AvatarStatus; 5] = [
        AvatarStatus::Online,
        AvatarStatus::Working,
        AvatarStatus::NeedsYou,
        AvatarStatus::Paused,
        AvatarStatus::Offline,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Online => "Online",
            Self::Working => "Working",
            Self::NeedsYou => "Needs you",
            Self::Paused => "Paused",
            Self::Offline => "Offline",
        }
    }

    pub(crate) fn color(self, t: &Tokens) -> Color {
        let c = &t.colors;
        match self {
            Self::Online => c.connection,
            Self::Working => c.primary,
            Self::NeedsYou => c.warning,
            Self::Paused => c.muted_foreground,
            Self::Offline => c.disabled_foreground,
        }
    }
}

/// A circular crew portrait. It is inert chrome: callers that make it a button put the role,
/// key and press handler on the element `build` returns.
pub struct Avatar {
    name: String,
    image: Option<Image>,
    size: AvatarSize,
    inline_text: Option<f32>,
    status: Option<AvatarStatus>,
    paused: bool,
}

impl Avatar {
    /// A block portrait at the default 24 px size.
    pub fn new(name: impl Into<String>) -> Avatar {
        Avatar {
            name: name.into(),
            image: None,
            size: AvatarSize::default(),
            inline_text: None,
            status: None,
            paused: false,
        }
    }

    /// The inline portrait variant used inside a line of text: `1.05em` square, as in the
    /// mockup's mention chip. `text_size` is the surrounding font size in points.
    pub fn inline(name: impl Into<String>, text_size: f32) -> Avatar {
        let mut avatar = Self::new(name);
        avatar.inline_text = Some(text_size.max(1.0));
        avatar
    }

    /// An already-loaded image handle. No IO happens here; a pending or failed handle falls
    /// back to initials rather than starting work.
    pub fn image(mut self, image: Image) -> Self {
        self.image = Some(image);
        self
    }

    #[must_use]
    pub fn size(mut self, size: AvatarSize) -> Self {
        self.size = size;
        self
    }

    /// The bottom-right presence dot.
    #[must_use]
    pub fn status(mut self, status: AvatarStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// Dim the portrait itself for a paused member. The status dot keeps its full colour so a
    /// caller can still distinguish the state the member is in.
    #[must_use]
    pub fn paused(mut self, paused: bool) -> Self {
        self.paused = paused;
        self
    }

    /// The square side in points.
    pub fn side(&self) -> f32 {
        self.inline_text
            .map_or_else(|| self.size.px(), |text_size| text_size * 1.05)
    }

    pub fn build(self, t: &Tokens) -> El {
        let side = self.side();
        let mut face = match self.image {
            Some(image) if image.is_ready() && image.error().is_none() => el()
                .size(side, side)
                .radius(side / 2.0)
                .fill(fallback_fill(t, &self.name))
                .pixels_fit(image.pixels(), SurfaceFit::Fill),
            _ => initials_face(t, &self.name, side),
        };
        if self.paused {
            face = face.opacity(0.5).a11y_hidden();
        } else {
            face = face.a11y_hidden();
        }

        let mut spoken = self.name.clone();
        if let Some(status) = self.status {
            spoken.push_str(", ");
            spoken.push_str(status.label());
        }
        if self.paused && self.status != Some(AvatarStatus::Paused) {
            spoken.push_str(", Paused");
        }
        let mut out = row().size(side, side).role("img").label(spoken).child(face);
        if let Some(status) = self.status {
            out = out.child(status_dot(t, status, side).pin(None, None, Some(0.0), Some(0.0)));
        }
        out
    }
}

/// First letters of the first two whitespace-separated words, uppercased. Empty names get `?`.
pub(crate) fn initials(name: &str) -> String {
    let mut letters = name
        .split_whitespace()
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()))
        .take(2);
    let mut out = String::new();
    if let Some(first) = letters.next() {
        out.extend(first.to_uppercase());
    } else {
        out.push('?');
    }
    if let Some(second) = letters.next() {
        out.extend(second.to_uppercase());
    }
    out
}

fn initials_face(t: &Tokens, name: &str, side: f32) -> El {
    let letters = initials(name);
    let font_size = if letters.chars().count() > 1 {
        side * 0.38
    } else {
        side * 0.46
    };
    row()
        .size(side, side)
        .center()
        .radius(side / 2.0)
        .fill(fallback_fill(t, name))
        .child(
            text(letters)
                .font(sans(font_size.max(6.5), 600.0, side))
                .color(t.colors.foreground)
                .single_line(),
        )
}

/// A mostly-neutral fill with a slight project-token tint chosen by the full name. The muted
/// base keeps it inside the neutral surface language while the stable hash differentiates
/// same-screen initials without randomness.
pub(crate) fn fallback_fill(t: &Tokens, name: &str) -> Color {
    let c = &t.colors;
    let accents = [
        c.project_blue,
        c.project_cyan,
        c.project_gray,
        c.project_green,
        c.project_orange,
        c.project_pink,
        c.project_purple,
        c.project_red,
        c.project_yellow,
    ];
    let accent = accents[(stable_hash(name) as usize) % accents.len()];
    c.muted.mix(accent, 0.16)
}

fn stable_hash(name: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn status_dot(t: &Tokens, status: AvatarStatus, side: f32) -> El {
    let (dot, ring) = if side <= 14.0 {
        (5.0, 1.0)
    } else if side <= 16.0 {
        (6.0, 1.0)
    } else if side <= 20.0 {
        (6.0, 1.5)
    } else if side <= 24.0 {
        (7.0, 1.5)
    } else if side <= 32.0 {
        (8.0, 2.0)
    } else if side <= 48.0 {
        (10.0, 2.0)
    } else {
        (12.0, 2.0)
    };
    el().size(dot, dot)
        .radius(dot / 2.0)
        .fill(status.color(t))
        .border(ring, t.colors.background)
        .a11y_hidden()
}
