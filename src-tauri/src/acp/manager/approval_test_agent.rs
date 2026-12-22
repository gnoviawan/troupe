//! A driver fixture that records approval responses and following prompts in order.
use super::*;

impl AcpManager {
    pub(crate) fn install_approval_test_agent(&self, agent: AgentId, session: &str) -> Arc<Mutex<Vec<serde_json::Value>>> {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_driver = Arc::clone(&captured);
        let session = session.to_string();
        let driver = FakeDriver::new(self.sinks.clone(), agent.clone(), Vec::new(), false);
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::OwnsSession { session_id, reply } => { let _ = reply.send(Ok(session_id.0 == session)); }
                    AcpCommand::IsEphemeralSession { reply, .. } => { let _ = reply.send(Ok(false)); }
                    AcpCommand::RespondPermission { outcome, reply, .. } => {
                        captured_driver.lock().push(serde_json::json!({"permission": outcome}));
                        let _ = reply.send(Ok(()));
                    }
                    AcpCommand::SendPrompt { session_id, content, turn_id, on_accept, accepted, reply } => {
                        captured_driver.lock().push(serde_json::json!({"prompt":content}));
                        driver.send_prompt(session_id, turn_id, on_accept, accepted, reply);
                    }
                    _ => {}
                }
            }
        });
        self.agents.lock().insert(agent, AgentEntry {
            command_tx, capabilities: AgentCapabilities::default(), stable_namespace: None,
            name: "approval-test".into(), config_id: None, join_handle: None,
            exit: Default::default(), stamp: SpawnStamp::default(),
        });
        captured
    }
}
