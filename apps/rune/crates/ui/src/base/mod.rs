//! One module per base component of `src/renderer/components/ui/`.

pub mod accordion;
#[cfg(test)]
mod accordion_tests;
pub mod avatar;
#[cfg(test)]
mod avatar_tests;
pub mod badge;
pub mod bubble;
pub mod button;
pub mod collapsible;
pub mod content_tabs;
#[cfg(test)]
mod content_tabs_tests;
pub mod count_badge;
pub mod diff_stat_counts;
pub mod icon_action_button;
pub mod icon_swap;
pub mod input;
pub mod kbd;
pub mod label;
pub mod marker;
pub mod marquee_text;
pub mod mention_chip;
pub mod message;
pub mod panel_styles;
pub mod resizable;
pub mod scroll_area;
pub mod separator;
pub mod shimmer_text;
#[cfg(test)]
mod shimmer_text_tests;
pub mod skeleton;
pub mod spinner;
pub mod switch;
pub mod textarea;
pub mod toggle;
pub mod write_gate;

pub use accordion::{Accordion, AccordionItem};
pub use avatar::{Avatar, AvatarSize, AvatarStatus};
pub use badge::{Badge, BadgeVariant};
pub use bubble::{
    bubble_group, bubble_reactions, Bubble, BubbleAlign, BubbleChip, BubbleLink, BubbleVariant,
    ChipGlyph, ChipLink, ChipPaint,
};
pub use button::{Button, ButtonPin, ButtonSize, ButtonVariant};
pub use collapsible::Collapsible;
pub use content_tabs::{ContentTab, ContentTabs};
pub use count_badge::CountBadge;
pub use diff_stat_counts::diff_stat_counts;
pub use icon_action_button::{icon_action_group, IconActionButton, IconActionSize};
pub use icon_swap::{icon_swap, icon_swap_hover};
pub use input::Input;
pub use kbd::kbd;
pub use label::label;
pub use marker::{Marker, MarkerVariant};
pub use marquee_text::marquee_text;
pub use mention_chip::MentionChip;
pub use message::{Message, MessageAlign};
pub use panel_styles::{
    panel_field, panel_header, panel_icon_button, panel_icon_toggle, pressed_toggle,
    quiet_icon_button, Segmented,
};
pub use resizable::{resizable_handle, ResizableDirection};
pub use scroll_area::scroll_area;
pub use separator::{separator, Orientation};
pub use shimmer_text::shimmer_text;
pub use skeleton::skeleton;
pub use spinner::Spinner;
pub use switch::{Switch, SwitchPin, SwitchSize};
pub use textarea::Textarea;
pub use toggle::{Toggle, ToggleSize, ToggleVariant};
pub use write_gate::{write_gate, READ_ONLY_SERVER_REASON};
