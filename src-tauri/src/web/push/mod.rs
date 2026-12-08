//! Host-side Web Push primitives. Event delivery is wired by a later unit.
pub mod crypto;
pub mod sender;
pub mod vapid;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

#[cfg(test)]
mod sender_tests;
#[cfg(test)]
mod crypto_tests;
#[cfg(test)]
mod vapid_tests;

pub mod subscriptions;
#[cfg(test)]
mod subscriptions_tests;
