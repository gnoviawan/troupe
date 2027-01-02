//! The `/ws` contract: one multiplexed socket for requests, replies, session
//! log events and watches. Envelope fields are snake_case; payloads are
//! camelCase.

mod agents;
mod crew;
mod folders;
mod frames;
mod knows;
mod made;
mod messenger;
mod names;
mod pages;
mod payloads;
mod pictures;
mod remembered;
mod skills;
mod ssh;
mod watch;
mod works;
mod written_by;

pub use agents::*;
pub use crew::*;
pub use folders::*;
pub use frames::*;
pub use knows::*;
pub use made::*;
pub use messenger::*;
pub use names::*;
pub use pages::*;
pub use payloads::*;
pub use pictures::*;
pub use remembered::*;
pub use skills::*;
pub use ssh::*;
pub use watch::*;
pub use works::*;
pub use written_by::*;

#[cfg(test)]
mod made_tests;
mod push;
pub use push::*;
#[cfg(test)]
mod push_tests;

mod connect;
pub use connect::*;
#[cfg(test)]
mod compat_tests;
#[cfg(test)]
mod connect_tests;

mod http_bridge;
pub use http_bridge::*;
#[cfg(test)]
mod http_bridge_tests;

mod codex_reopen;
pub use codex_reopen::*;
