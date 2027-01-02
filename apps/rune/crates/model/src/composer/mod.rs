//! The composer's display string and what reads it (`lib/composer/`, `lib/skill-tokens.ts`):
//! the pill tokens, the prompt the agent receives, and the plain text a copy, a queue row or a
//! chat title shows. Plain text in, plain text out, so the model and the UI share one reader.

pub mod doc;
pub mod uri;
pub mod wire;
pub mod opencode;
