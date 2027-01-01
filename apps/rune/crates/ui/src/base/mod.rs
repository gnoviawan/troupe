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
pub mod emoji;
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
#[cfg(test)]
mod scroll_area_tests;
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
pub use kbd::{Kbd, KbdKey, KbdSize, KbdSurface, kbd};
pub use label::{label, label_for};
pub use marker::{Marker, MarkerVariant};
pub use marquee_text::{marquee_text, marquee_text_paused};
pub use mention_chip::{MentionChip, mention_pill};
pub use message::{Message, MessageAlign};
pub(crate) use panel_styles::field_edge;
pub use panel_styles::{
    Segmented, panel_field, panel_field_disabled, panel_field_state, panel_header, panel_icon_button, panel_icon_button_press,
    panel_icon_toggle, panel_icon_toggle_press, pressed_toggle, quiet_icon_button, quiet_icon_button_press,
    quiet_icon_button_press_reach,
};
pub use resizable::{ResizableDirection, resizable_handle, resizable_handle_keys, resizable_handle_with};
pub use scroll_area::{ThinBar, scroll_area, scroll_area_xy};
pub use separator::{Orientation, separator};
pub use shimmer_text::shimmer_text;
pub use skeleton::skeleton;
pub use spinner::Spinner;
pub use switch::{Switch, SwitchPin, SwitchSize};
pub use textarea::Textarea;
pub use toggle::{Toggle, ToggleSize, ToggleVariant};
pub use write_gate::{READ_ONLY_SERVER_REASON, write_gate, write_gate_with};
