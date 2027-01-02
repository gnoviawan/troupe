//! The chat composer (`components/chat/ChatInputBar.tsx`, `AgentLauncher`, `lib/composer/`):
//! its document of text and pills, and what Send makes of it. The display string and the
//! prompt equal the web client's byte for byte; `serialize_tests` replays the vectors
//! recorded from `lib/composer/` (`tools/parity/vectors/composer.ts`).

pub mod account_chip;
mod actions;
pub mod agent_menu;
pub mod attach;
pub mod attach_claude;
pub mod attachments;
pub mod connectors;
pub mod controls;
mod stale_usage;
pub mod field;
pub mod limit_dock;
mod foot;
mod foot_fit;
pub(crate) mod dock;
pub(crate) mod glyphs;
mod input;
pub mod menu;
mod menu_view;
mod mode_menu;
pub mod mentions;
pub mod opencode_modes;
pub mod opencode_slash;
pub mod attach_opencode;
pub mod queue;
pub mod selector;
pub mod send;
pub mod skills;
pub mod talk;
pub mod typed_skill;
pub mod view;
pub mod viewer;

pub use model::composer::{doc, wire};
use model::composer::uri;

#[cfg(test)]
mod dock_tests;
#[cfg(test)]
mod attach_tests;
#[cfg(test)]
mod attach_claude_tests;
#[cfg(test)]
mod connectors_tests;
#[cfg(test)]
mod field_tests;
#[cfg(test)]
mod foot_tests;
#[cfg(test)]
mod foot_fit_tests;
#[cfg(test)]
mod mentions_tests;
#[cfg(test)]
mod menu_place_tests;
#[cfg(test)]
mod menu_tests;
#[cfg(test)]
mod menu_view_tests;
#[cfg(test)]
mod mode_menu_tests;
#[cfg(test)]
mod queue_tests;
#[cfg(test)]
mod serialize_tests;
#[cfg(test)]
mod typed_skill_tests;
#[cfg(test)]
mod view_tests;

pub use doc::{Doc, Part, Pill, context_preview, conversation_title_text, is_js_space, js_trim, parse_display};
pub use send::{Attachment, ChatContexts, MissingSkillPath, Send, compose, file_url, guess_mime_type, has_pill_tokens, retry_skills, retry_wire_blocks, retry_wire_blocks_with_notes, CanvasRetry};
pub use uri::{base64, base64_decode, encode_uri_component as encode_query};
pub use wire::{Context, Gap, create_context};
