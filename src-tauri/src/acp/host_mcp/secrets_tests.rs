use super::secrets::*;
use std::collections::BTreeMap;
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
    for name in ["", "a-b", "a b", "é"] {
        assert!(validate_name(name).is_err());
    }
}
#[tokio::test]
async fn exec_injects_and_masks() {
    let vault = Vault::default();
    store(&vault, "project", "FOO", "secret-value").unwrap();
    let run = |command: &str| ExecInput {
        command: command.into(),
        secrets: vec!["FOO".into()],
        cwd: None,
        timeout_secs: None,
    };
    assert_eq!(
        exec(
            &vault,
            "project",
            "/tmp",
            run(r#"test -n "$FOO" && echo ok"#)
        )
        .await
        .unwrap()["output"],
        "ok\n"
    );
    assert_eq!(
        exec(&vault, "project", "/tmp", run("echo $FOO"))
            .await
            .unwrap()["output"],
        "[secret:FOO]\n"
    );
    assert_eq!(
        exec(&vault, "other", "/tmp", run("echo ok"))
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
    let vault = Vault::default();
    store(&vault, "p", "FOO", "ab+/ xyz").unwrap();
    let input = ExecInput { command: "printf '%s' \"$FOO\" >&2; printf ' YWIrLyB4eXo= ab%%2B%%2F%%20xyz 61622b2f2078797a'; exit 7".into(), secrets: vec!["FOO".into()], cwd: None, timeout_secs: None };
    let result = exec(&vault, "p", "/tmp", input).await.unwrap();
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
        exec(&vault, "p", "/tmp", input).await.unwrap()["output"]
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
        exec(&Vault::default(), "p", "/tmp", input)
            .await
            .unwrap_err(),
        "secret_exec timed out"
    );
}
