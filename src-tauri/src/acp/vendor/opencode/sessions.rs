//! Session lifecycle and errors.

use super::Stage;

#[derive(Default)]
pub(super) struct Sessions;

impl Stage for Sessions {}
