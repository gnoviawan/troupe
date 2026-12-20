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
