use super::secrets::*;
use std::collections::BTreeMap;
use std::sync::Arc;
#[derive(Default)]
struct Vault(parking_lot::Mutex<BTreeMap<String, String>>);
impl SecretVault for Vault {
    fn read(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().get(account).cloned())
    }
    fn write(&self, account: &str, value: &str) -> Result<(), String> {
        self.0.lock().insert(account.into(), value.into());
        Ok(())
    }
}
#[test]
fn masks_raw_base64_url_hex() {
    let secrets = vec![("FOO".into(), "ab+/ xyz".into())];
    assert_eq!(
        mask(
            "ab+/ xyz YWIrLyB4eXo= ab%2B%2F%20xyz 61622b2f2078797a",
            &secrets
        ),
        "[secret:FOO] [secret:FOO] [secret:FOO] [secret:FOO]"
    );
    assert_eq!(mask("nothing sensitive", &secrets), "nothing sensitive");
}
#[test]
fn store_result_and_scope() {
    let vault = Vault::default();
    assert_eq!(
        store(&vault, "project", "FOO", "secret-value").unwrap(),
        "stored FOO"
    );
    assert_eq!(
        list(&vault, "project")
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        ["FOO"]
    );
    assert!(list(&vault, "other").unwrap().is_empty());
    assert!(store(&vault, "project", "FOO", "abc").is_err());
    for name in ["", "a-b", "a b", "é", "1FOO"] {
        assert!(validate_name(name).is_err());
    }
    for name in ["FOO1", "_1"] {
        assert!(validate_name(name).is_ok());
    }
}
#[tokio::test]
async fn exec_injects_and_masks() {
    let vault = Arc::new(Vault::default());
    store(&*vault, "project", "FOO", "secret-value").unwrap();
    let run = |command: &str| ExecInput {
        command: command.into(),
        secrets: vec!["FOO".into()],
        cwd: None,
        timeout_secs: None,
    };
    assert_eq!(
        exec(
            vault.clone(),
            "project",
            "/tmp",
            run(r#"test -n "$FOO" && echo ok"#)
        )
        .await
        .unwrap()["output"],
        "ok\n"
    );
    assert_eq!(
        exec(vault.clone(), "project", "/tmp", run("echo $FOO"))
            .await
            .unwrap()["output"],
        "[secret:FOO]\n"
    );
    assert_eq!(
        exec(vault.clone(), "other", "/tmp", run("echo ok"))
            .await
            .unwrap_err(),
        "secret_missing:FOO"
    );
}

struct Unavailable;
impl SecretVault for Unavailable {
    fn read(&self, _: &str) -> Result<Option<String>, String> {
        Err("OS keychain unavailable".into())
    }
    fn write(&self, _: &str, _: &str) -> Result<(), String> {
        panic!("must fail before writing")
    }
}
#[test]
fn keychain_failure_is_closed() {
    assert_eq!(
        store(&Unavailable, "p", "FOO", "secret-value").unwrap_err(),
        "OS keychain unavailable"
    );
    assert!(list(&Unavailable, "p").is_err());
}
#[tokio::test]
async fn exec_masks_stderr_encodings_and_caps_output() {
    let vault = Arc::new(Vault::default());
    store(&*vault, "p", "FOO", "ab+/ xyz").unwrap();
    let input = ExecInput { command: "printf '%s' \"$FOO\" >&2; printf ' YWIrLyB4eXo= ab%%2B%%2F%%20xyz 61622b2f2078797a'; exit 7".into(), secrets: vec!["FOO".into()], cwd: None, timeout_secs: None };
    let result = exec(vault.clone(), "p", "/tmp", input).await.unwrap();
    assert_eq!(result["exit_code"], 7);
    assert!(!result["output"].as_str().unwrap().contains("ab+/ xyz"));
    assert_eq!(
        result["output"]
            .as_str()
            .unwrap()
            .matches("[secret:FOO]")
            .count(),
        4
    );
    let input = ExecInput {
        command: "yes x | head -c 50000".into(),
        secrets: vec![],
        cwd: None,
        timeout_secs: None,
    };
    assert_eq!(
        exec(vault.clone(), "p", "/tmp", input).await.unwrap()["output"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        30000
    );
}
#[tokio::test]
async fn timeout_is_bounded() {
    let input = ExecInput {
        command: "sleep 5".into(),
        secrets: vec![],
        cwd: None,
        timeout_secs: Some(1),
    };
    assert_eq!(
        exec(Arc::new(Vault::default()), "p", "/tmp", input)
            .await
            .unwrap_err(),
        "secret_exec timed out"
    );
}
#[cfg(unix)]
#[tokio::test]
async fn background_children_do_not_hold_the_result() {
    let input = ExecInput {
        command: "sleep 30 & printf ok; printf err >&2".into(),
        secrets: vec![],
        cwd: None,
        timeout_secs: Some(10),
    };
    let result = exec(Arc::new(Vault::default()), "p", "/tmp", input)
        .await
        .unwrap();
    assert_eq!(result["exit_code"], 0);
    assert_eq!(result["output"], "okerr");
}
/// Holds every read until the test lets it go, like a keychain prompt.
struct Prompting(parking_lot::Mutex<std::sync::mpsc::Receiver<()>>);
impl SecretVault for Prompting {
    fn read(&self, _: &str) -> Result<Option<String>, String> {
        let _ = self.0.lock().recv();
        Ok(Some("secret-value".into()))
    }
    fn write(&self, _: &str, _: &str) -> Result<(), String> {
        unreachable!()
    }
}
#[tokio::test]
async fn a_waiting_keychain_leaves_the_runtime_free() {
    let (answer, prompt) = std::sync::mpsc::channel();
    let input = ExecInput {
        command: "echo ok".into(),
        secrets: vec!["FOO".into()],
        cwd: None,
        timeout_secs: None,
    };
    let vault = Arc::new(Prompting(parking_lot::Mutex::new(prompt)));
    // This runtime has one thread: the second branch runs only if the read is off it.
    let (result, ()) = tokio::join!(exec(vault, "p", "/tmp", input), async move {
        answer.send(()).unwrap();
    });
    assert_eq!(result.unwrap()["output"], "ok\n");
}
