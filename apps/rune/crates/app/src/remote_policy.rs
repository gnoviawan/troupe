//! Administrator policy gates shared by server settings and setup.

use crate::State;

impl State {
    pub(crate) fn remote_controls_allowed(&self) -> bool {
        matches!(
            self.first_run.remote_policy.as_deref(),
            Some("unrestricted" | "view-only")
        )
    }

    pub(crate) fn remote_writes_allowed(&self) -> bool {
        self.first_run.remote_policy.as_deref() == Some("unrestricted")
    }

    pub(crate) fn remote_policy_message(&self) -> &'static str {
        match self.first_run.remote_policy.as_deref() {
            Some("off") => "Turned off by your administrator",
            Some("view-only") => "Limited to view-only by your administrator",
            _ => "",
        }
    }
}
