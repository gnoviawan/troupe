//! Host-only credential answers shared by the server carriers.
use super::AcpManager;
impl AcpManager {
    /// Stores an answer on the host. The value never enters an agent command.
    pub fn answer_secret(&self, id: &str, session: &str, value: Option<&str>) -> Result<(), String> {
        self.host_plan_server.answer_secret(id, session, value)
    }
}
