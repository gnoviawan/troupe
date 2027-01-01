//! Chat-authored automations: a validated node graph run by the host on a
//! schedule or on demand. This module holds the model, the pure rules,
//! the SQLite store, the run engine and the host service the transports
//! call. A crew member's routines are automations in the member's scope
//! ([`scope`], [`routines`]), and so are its looks ([`initiative`], [`looks`]).

pub mod agents;
pub mod app_checks;
pub mod app_sample;
pub mod engine;
pub mod events;
pub mod graph;
pub mod initiative;
pub mod looks;
pub mod mcp;
pub mod model;
pub mod page;
pub mod policy;
pub mod routine_events;
pub mod routines;
pub mod schedule;
pub mod schema;
pub mod scope;
pub mod secrets;
pub mod service;
pub mod store;
pub mod suggest;
pub mod template;

#[cfg(test)]
mod agents_tests;
#[cfg(test)]
mod app_checks_tests;
#[cfg(test)]
mod app_sample_tests;
#[cfg(test)]
mod events_tests;
#[cfg(test)]
mod graph_fixture_tests;
#[cfg(test)]
mod graph_tests;
#[cfg(test)]
mod group_routines_tests;
#[cfg(test)]
mod looks_act_tests;
#[cfg(test)]
mod looks_safety_tests;
#[cfg(test)]
mod looks_tests;
#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod routines_tests;
#[cfg(test)]
mod schedule_tests;
#[cfg(test)]
mod schema_tests;
#[cfg(test)]
mod secrets_tests;
#[cfg(test)]
mod service_layout_tests;
#[cfg(test)]
mod service_mcp_tests;
#[cfg(test)]
mod service_tests;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod template_tests;
#[cfg(test)]
pub(crate) mod test_support;
