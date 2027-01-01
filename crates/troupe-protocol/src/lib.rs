//! The wire contracts of Troupe's two sockets, `/ws` and `/terminal/ws`.
//!
//! Every type serializes to the exact JSON the host and the React client
//! exchange today. Fields the hand-written TypeScript contract leaves open
//! (`unknown`) stay `serde_json::Value`. `schema::protocol_schema` exports the
//! JSON Schema that `scripts/protocol/gen-ts.mjs` turns into TypeScript.

#[macro_use]
mod literal;

pub mod schema;
pub mod terminal;
pub mod version;
pub mod ws;

pub use literal::{False, True};

/// The HTTP header carrying the host-local credential (`<state>/host-local.token`)
/// on the desktop app's own HTTP calls. Never log its value.
pub const HOST_LOCAL_HEADER: &str = "x-troupe-host-local";

/// How the host ends an `app_items_invalid` message about an app that answered with too many
/// items. The code also stands for paths that do not fit, and the way out differs, so a client
/// tells the two apart by these words.
pub const ASK_FOR_FEWER: &str = "ask it for fewer";

#[cfg(test)]
mod fixtures_tests;
#[cfg(test)]
mod literal_tests;
#[cfg(test)]
mod schema_tests;
#[cfg(test)]
mod wire_names_tests;
