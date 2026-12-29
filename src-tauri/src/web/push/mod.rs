//! Host-side Web Push delivery.
pub mod answer_api;
pub mod answer_token;
pub mod events;
pub mod payload;
pub mod dispatcher;
pub mod lifecycle;
pub(crate) mod phones;
pub mod crypto;
pub mod sender;
pub mod vapid;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

#[cfg(test)]
mod events_tests;
#[cfg(test)]
mod payload_tests;
#[cfg(test)]
mod dispatcher_tests;
#[cfg(test)]
pub(crate) mod test_phone;
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod sender_tests;
#[cfg(test)]
mod crypto_tests;
#[cfg(test)]
mod answer_api_tests;
#[cfg(test)]
mod answer_token_tests;
#[cfg(test)]
mod vapid_tests;

pub mod subscriptions;
#[cfg(test)]
mod subscriptions_tests;
