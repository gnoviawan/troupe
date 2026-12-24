use super::*;
#[derive(Default)]
struct Vault(parking_lot::Mutex<std::collections::BTreeMap<String, String>>);
impl secrets::SecretVault for Vault {
    fn read(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().get(account).cloned())
    }
    fn write(&self, account: &str, value: &str) -> Result<(), String> {
        self.0.lock().insert(account.into(), value.into());
        Ok(())
    }
}
#[test]
fn answers_store_only_on_host_and_send_status_only() {
    let server = HostPlanServer::start(vec![], None);
    let (sender, mut receiver) = tokio::sync::oneshot::channel();
    server.pending_secrets.lock().insert(
        "secret:FOO:id".into(),
        PendingSecret {
            session: "agent-session".into(),
            card_session: "chat".into(),
            scope: "project".into(),
            name: "FOO".into(),
            answering: false,
            sender,
        },
    );
    let vault = Vault::default();
    assert!(server
        .answer_secret_with_vault("secret:FOO:id", "other", Some("secret-value"), &vault)
        .is_err());
    assert!(receiver.try_recv().is_err());
    server
        .answer_secret_with_vault("secret:FOO:id", "chat", Some("secret-value"), &vault)
        .unwrap();
    assert_eq!(receiver.try_recv().unwrap(), "stored FOO");
    assert!(server
        .answer_secret_with_vault("secret:FOO:id", "chat", Some("secret-value"), &vault)
        .is_err());
    assert_eq!(
        vault.0.lock().get("agent-secret:project:FOO").unwrap(),
        "secret-value"
    );
}
#[test]
fn cancel_never_opens_the_vault() {
    let server = HostPlanServer::start(vec![], None);
    let (sender, mut receiver) = tokio::sync::oneshot::channel();
    server.pending_secrets.lock().insert(
        "id".into(),
        PendingSecret {
            session: "chat".into(),
            card_session: "chat".into(),
            scope: "global".into(),
            name: "FOO".into(),
            answering: false,
            sender,
        },
    );
    let vault = Vault::default();
    server
        .answer_secret_with_vault("id", "chat", None, &vault)
        .unwrap();
    assert_eq!(receiver.try_recv().unwrap(), "cancelled");
    assert!(vault.0.lock().is_empty());
}
/// Runs a hook in the middle of a write, then succeeds or fails.
struct DuringWrite<F: Fn() + Send + Sync>(F, bool);
impl<F: Fn() + Send + Sync> secrets::SecretVault for DuringWrite<F> {
    fn read(&self, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn write(&self, _: &str, _: &str) -> Result<(), String> {
        (self.0)();
        if self.1 {
            Ok(())
        } else {
            Err("OS keychain write failed".into())
        }
    }
}
fn park(server: &HostPlanServer) -> tokio::sync::oneshot::Receiver<String> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    server.pending_secrets.lock().insert(
        "id".into(),
        PendingSecret {
            session: "agent-session".into(),
            card_session: "chat".into(),
            scope: "project".into(),
            name: "FOO".into(),
            answering: false,
            sender,
        },
    );
    receiver
}
#[test]
fn storage_runs_unlocked_and_an_answer_is_single_use() {
    let server = HostPlanServer::start(vec![], None);
    let mut receiver = park(&server);
    let vault = DuringWrite(
        || {
            assert!(server.pending_secrets.try_lock().is_some());
            let second = server.answer_secret_with_vault("id", "chat", None, &Vault::default());
            assert!(second.unwrap_err().contains("already being answered"));
        },
        true,
    );
    server
        .answer_secret_with_vault("id", "chat", Some("secret-value"), &vault)
        .unwrap();
    assert_eq!(receiver.try_recv().unwrap(), "stored FOO");
}
#[test]
fn a_failed_write_reopens_the_request_unless_it_was_cancelled() {
    let server = HostPlanServer::start(vec![], None);
    let mut receiver = park(&server);
    let answer = |vault: &dyn secrets::SecretVault| {
        server.answer_secret_with_vault("id", "chat", Some("secret-value"), vault)
    };
    assert!(answer(&DuringWrite(|| {}, false)).is_err());
    answer(&Vault::default()).unwrap();
    assert_eq!(receiver.try_recv().unwrap(), "stored FOO");

    let mut receiver = park(&server);
    let cancelling = DuringWrite(|| server.cancel_secrets("agent-session"), false);
    assert!(answer(&cancelling).is_err());
    assert!(server.pending_secrets.lock().is_empty());
    assert!(receiver.try_recv().is_err());
}
