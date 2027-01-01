//! Troupe's client transport, shared by the Rune desktop app, the Rune web
//! client and `troupe-probe`.
//!
//! Each socket is a pure state machine: [`ws::WsClient`] for `/ws` (sessions,
//! watches, ledgered commands) and [`terminal::TerminalClient`] for
//! `/terminal/ws` (attach, replay, claims). Both share [`link::Link`], the
//! connect, `authenticate`, heartbeat and backoff lifecycle. A machine takes an
//! [`Event`] and returns [`Effect`]s; it never touches a socket or a clock. A
//! backend carries the effects out: [`native`] on desktop (blocking sockets on
//! threads) and [`web`] in the browser (`web-sys` WebSocket and fetch). [`http`]
//! holds the HTTP routes' body contract with a backend per target.

pub mod cursor;
pub mod device;
pub mod device_trust;
pub mod e2ee;
pub mod host_pin;
pub mod http;
pub mod ledger;
pub mod link;
pub mod machine;
pub mod raced_ws;
pub mod relay_bearer;
pub mod route_probe;
pub mod session;
pub mod terminal;
pub mod ws;

#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod browser_device;
#[cfg(target_arch = "wasm32")]
pub mod report_target;
#[cfg(target_arch = "wasm32")]
pub mod web;

pub use device::DeviceAuth;
pub use machine::{
    take_host_local_token, CallId, Config, Effect, Event, HostLocalCredential, HostLocalFragment,
    Machine, SocketEvent,
};
pub use rune_core::machine::{Attempt, Effects};

#[cfg(test)]
mod machine_tests;
#[cfg(test)]
mod host_pin_tests;
#[cfg(test)]
mod host_pin_props_tests;
#[cfg(test)]
mod lapse_tests;
#[cfg(test)]
mod ledger_tests;
#[cfg(test)]
mod ledger_props_tests;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod link_props_tests;
#[cfg(test)]
mod reconnect_tests;
#[cfg(test)]
mod refusal_tests;
#[cfg(test)]
mod reply_props_tests;
#[cfg(test)]
mod terminal_tests;
#[cfg(test)]
mod terminal_props_tests;
#[cfg(test)]
mod ws_device_tests;
#[cfg(test)]
mod ws_background_props_tests;
#[cfg(test)]
mod ws_batch_props_tests;
#[cfg(test)]
mod ws_watch_props_tests;

#[cfg(windows)]
mod device_windows;
