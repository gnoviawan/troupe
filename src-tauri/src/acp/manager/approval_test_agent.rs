//! A driver fixture that records approval responses and following prompts in order.
use super::*;

impl AcpManager {
    /// An agent that owns `session` and ends its prompts as `turns` says.
    /// Answers the content of every prompt it got, in order.
    pub(crate) fn install_scripted_agent(
        &self,
        agent: AgentId,
        session: &str,
        turns: Vec<FakeTurn>,
    ) -> Arc<Mutex<Vec<Vec<ContentBlock>>>> {
        self.install_scripted_agent_with_chats(agent, vec![session.to_string()], turns)
    }

    /// [`Self::install_scripted_agent`] with several chats. They share `turns`:
    /// each prompt takes the next one, in whichever chat it comes.
    pub(crate) fn install_scripted_agent_with_chats(
        &self,
        agent: AgentId,
        chats: Vec<String>,
        turns: Vec<FakeTurn>,
    ) -> Arc<Mutex<Vec<Vec<ContentBlock>>>> {
        let capture = Arc::new(Mutex::new(Vec::new()));
        let driver = FakeDriver::new(self.sinks.clone(), agent.clone(), turns, false);
        let sessions = chats.into_iter().collect();
        self.install_fake_driver_agent(agent, sessions, driver, Some(Arc::clone(&capture)));
        capture
    }

    /// `agent` says from here on that it takes pictures.
    pub(crate) fn let_agent_take_pictures(&self, agent: &AgentId) {
        let mut agents = self.agents.lock();
        agents.get_mut(agent).unwrap().capabilities.prompt_capabilities.image = true;
    }

    /// `agent` says from here on that it takes input while it works.
    pub(crate) fn let_agent_be_steered(&self, agent: &AgentId) {
        let mut agents = self.agents.lock();
        let capabilities = &mut agents.get_mut(agent).unwrap().capabilities;
        let says = serde_json::json!({ "steering": { "supported": true } });
        capabilities.meta = says.as_object().cloned();
    }

    /// An agent that holds `sessions` and takes no prompts. It can close one
    /// when `closes`. Answers the sessions it was told to cancel.
    pub(crate) fn install_agent_with_chats(
        &self,
        agent: AgentId,
        sessions: &[&str],
        closes: bool,
    ) -> Arc<Mutex<Vec<String>>> {
        let mut sessions: Vec<String> = sessions.iter().map(|chat| (*chat).to_string()).collect();
        let cancelled = Arc::new(Mutex::new(Vec::new()));
        let told = Arc::clone(&cancelled);
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::OwnsSession { session_id, reply } => { let _ = reply.send(Ok(sessions.contains(&session_id.0))); }
                    AcpCommand::SessionIds { reply } => { let _ = reply.send(Ok(sessions.clone())); }
                    AcpCommand::CloseSession { session_id, reply, .. } => {
                        sessions.retain(|held| *held != session_id.0);
                        let _ = reply.send(Ok(()));
                    }
                    AcpCommand::CancelPrompt { session_id, reply, .. } => {
                        told.lock().push(session_id.0);
                        let _ = reply.send(Ok(false));
                    }
                    _ => {}
                }
            }
        });
        let mut capabilities = AgentCapabilities::default();
        capabilities.session_capabilities.close = closes.then(Default::default);
        self.agents.lock().insert(agent, AgentEntry {
            command_tx, capabilities, stable_namespace: None,
            name: "holds-chats".into(), config_id: None, join_handle: None,
            exit: Default::default(), stamp: SpawnStamp::default(),
        });
        cancelled
    }

    /// An agent that owns `session` and never answers a mode switch. Answers
    /// each mode it is asked for, and the count of the prompts it got.
    pub(crate) fn install_agent_that_never_switches(
        &self,
        agent: AgentId,
        session: &str,
    ) -> (mpsc::UnboundedReceiver<String>, Arc<Mutex<usize>>) {
        let (session, prompts) = (session.to_string(), Arc::new(Mutex::new(0)));
        let (asked_tx, asked) = mpsc::unbounded_channel();
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        let got = Arc::clone(&prompts);
        tokio::spawn(async move {
            let mut unanswered = Vec::new();
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::OwnsSession { session_id, reply } => { let _ = reply.send(Ok(session_id.0 == session)); }
                    AcpCommand::IsEphemeralSession { reply, .. } => { let _ = reply.send(Ok(false)); }
                    AcpCommand::IsTurnActive { reply, .. } => { let _ = reply.send(Ok(false)); }
                    AcpCommand::SetMode { mode_id, reply, .. } => {
                        unanswered.push(reply);
                        let _ = asked_tx.send(mode_id);
                    }
                    AcpCommand::SendPrompt { .. } => *got.lock() += 1,
                    AcpCommand::CancelPrompt { reply, .. } => { let _ = reply.send(Ok(false)); }
                    _ => {}
                }
            }
        });
        self.agents.lock().insert(agent, AgentEntry {
            command_tx, capabilities: AgentCapabilities::default(), stable_namespace: None,
            name: "never-switches".into(), config_id: None, join_handle: None,
            exit: Default::default(), stamp: SpawnStamp::default(),
        });
        (asked, prompts)
    }

    /// An agent that owns `session` and refuses the first `refusals` switches
    /// of its mode. Answers the content of every prompt it got.
    pub(crate) fn install_agent_that_switches_late(
        &self,
        agent: AgentId,
        session: &str,
        mut refusals: usize,
    ) -> Arc<Mutex<Vec<Vec<ContentBlock>>>> {
        self.install_agent_that_tells_of_switches(agent, session, move || {
            let refuses = refusals > 0;
            refusals = refusals.saturating_sub(1);
            if refuses { Err("not now".to_string()) } else { Ok(Vec::new()) }
        })
    }

    /// An agent that owns `session` and answers each switch of its mode with
    /// what `on_switch` says. Answers the content of every prompt it got.
    pub(crate) fn install_agent_that_tells_of_switches(
        &self,
        agent: AgentId,
        session: &str,
        mut on_switch: impl FnMut() -> Result<Vec<String>, String> + Send + 'static,
    ) -> Arc<Mutex<Vec<Vec<ContentBlock>>>> {
        let (session, prompts) = (session.to_string(), Arc::new(Mutex::new(Vec::new())));
        let driver = FakeDriver::new(self.sinks.clone(), agent.clone(), Vec::new(), false);
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        let got = Arc::clone(&prompts);
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::OwnsSession { session_id, reply } => { let _ = reply.send(Ok(session_id.0 == session)); }
                    AcpCommand::IsEphemeralSession { reply, .. } => { let _ = reply.send(Ok(false)); }
                    AcpCommand::SetMode { reply, .. } => { let _ = reply.send(on_switch()); }
                    AcpCommand::SendPrompt { session_id, content, turn_id, on_accept, accepted, reply } => {
                        got.lock().push(content);
                        driver.send_prompt(session_id, turn_id, on_accept, accepted, reply);
                    }
                    AcpCommand::ReportedControls { reply, .. } => { let _ = reply.send(Ok(None)); }
                    _ => {}
                }
            }
        });
        self.agents.lock().insert(agent, AgentEntry {
            command_tx, capabilities: AgentCapabilities::default(), stable_namespace: None,
            name: "tells-of-switches".into(), config_id: None, join_handle: None,
            exit: Default::default(), stamp: SpawnStamp::default(),
        });
        prompts
    }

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
                    AcpCommand::SetMode { reply, .. } => { let _ = reply.send(Ok(Vec::new())); }
                    AcpCommand::RespondPermission { outcome, reply, .. } => {
                        captured_driver.lock().push(serde_json::json!({"permission": outcome}));
                        let _ = reply.send(Ok(()));
                    }
                    AcpCommand::AnswerQuestion { values, reply, .. } => {
                        captured_driver.lock().push(serde_json::json!({"answer": values}));
                        let _ = reply.send(Ok(()));
                    }
                    AcpCommand::SendPrompt { session_id, content, turn_id, on_accept, accepted, reply } => {
                        captured_driver.lock().push(serde_json::json!({"prompt":content}));
                        driver.send_prompt(session_id, turn_id, on_accept, accepted, reply);
                    }
                    AcpCommand::ReportedControls { reply, .. } => { let _ = reply.send(Ok(None)); }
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
