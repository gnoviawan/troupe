//! Launch configuration and folder trust.

use agent_client_protocol::v1::schema::McpServerStdio;

use super::{Env, Launch, Stage};

#[derive(Default)]
pub(super) struct Prepared;

pub(super) fn prepare(_launch: &Launch, _env: &Env, _stdio: &mut McpServerStdio) -> Prepared {
    Prepared
}

pub(super) struct Gate;

impl Gate {
    pub(super) fn new(_prepared: Prepared) -> Self {
        Self
    }
}

impl Stage for Gate {}
