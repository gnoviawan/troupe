use model::prefs::EnvVar;
use model::projects::{Event as ProjectEvent, Project};

use super::*;

fn project_with(value: &str) -> Project {
    Project {
        id: "p-1".into(),
        name: "One".into(),
        color: "blue".into(),
        path: None,
        is_active: None,
        is_default: None,
        is_archived: None,
        client: ClientFields {
            env_vars: Some(vec![EnvVar {
                key: "TOKEN".into(),
                value: value.into(),
                is_secret: Some(true),
            }]),
            ..ClientFields::default()
        },
    }
}

fn held(s: &mut crate::State) {
    s.session.secrets.hold = true;
    s.session.projects.store.projects = vec![project_with(REDACTED)];
    s.project_secret_replied(
        SecretCall::Load {
            project_id: "p-1".into(),
            key: "TOKEN".into(),
        },
        Ok(json!("raw-secret")),
    );
    s.session.secrets.sent.clear();
}

fn put_calls(s: &crate::State) -> Vec<SecretCall> {
    s.session.secrets
        .sent
        .iter()
        .filter_map(|(call, _)| match call {
            SecretCall::Put { .. } => Some(call.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_prefs_write_does_not_store_a_secret_that_was_just_loaded() {
    let mut s = crate::State::default();
    held(&mut s);
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert!(
        put_calls(&s).is_empty(),
        "a layout write does not re-store a loaded secret"
    );
    s.session.projects.store.projects[0]
        .client
        .env_vars
        .as_mut()
        .unwrap()[0]
        .value = "next".into();
    s.session.secrets.sent.clear();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert_eq!(put_calls(&s).len(), 1, "an edited secret is stored");
}

#[test]
fn a_delete_names_the_secret_in_the_query() {
    let request = delete_request("p-1", "TOKEN");
    assert_eq!(request.method, Method::Delete);
    assert!(request.body.is_none(), "a DELETE body is never sent");
    assert_eq!(
        request.path,
        "/host/project-secrets?projectId=p-1&key=TOKEN"
    );
}

#[test]
fn a_second_save_waits_until_the_first_put_finishes() {
    let mut s = crate::State::default();
    s.session.secrets.hold = true;
    s.session.projects.store.projects = vec![project_with("one")];
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert_eq!(put_calls(&s).len(), 1, "the first value is stored");
    s.session.projects.store.projects[0]
        .client
        .env_vars
        .as_mut()
        .unwrap()[0]
        .value = "two".into();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert_eq!(put_calls(&s).len(), 1, "the second save waits");
    let call = put_calls(&s).remove(0);
    s.project_secret_replied(call, Ok(json!(null)));
    let body = s
        .session.secrets
        .sent
        .iter()
        .rev()
        .find_map(|(call, request)| match call {
            SecretCall::Put { .. } => request.body.as_ref(),
            _ => None,
        });
    assert_eq!(
        body.and_then(|body| body["value"].as_str()),
        Some("two"),
        "the later value is stored after the first put finishes"
    );
}

#[test]
fn a_failed_put_does_not_keep_a_stale_cached_value() {
    let mut s = crate::State::default();
    held(&mut s);
    s.session.projects.store.projects[0]
        .client
        .env_vars
        .as_mut()
        .unwrap()[0]
        .value = "next".into();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    let call = put_calls(&s).remove(0);
    s.project_secret_replied(
        call,
        Err(client::http::HttpError::Refused {
            status: 503,
            code: "KEYRING_ERROR".into(),
            message: "OS keychain unavailable".into(),
        }),
    );
    s.session.projects.store.projects[0]
        .client
        .env_vars
        .as_mut()
        .unwrap()[0]
        .value = "raw-secret".into();
    s.session.secrets.sent.clear();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert_eq!(
        put_calls(&s).len(),
        1,
        "the cached value was dropped, so the restored value is stored again"
    );
}

#[test]
fn an_edit_to_the_placeholder_text_is_stored() {
    let mut s = crate::State::default();
    held(&mut s);
    s.session.projects.store.projects[0]
        .client
        .env_vars
        .as_mut()
        .unwrap()[0]
        .value = REDACTED.into();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    let body = s
        .session.secrets
        .sent
        .iter()
        .find_map(|(call, request)| match call {
            SecretCall::Put { .. } => request.body.as_ref(),
            _ => None,
        });
    assert_eq!(
        body.and_then(|body| body["value"].as_str()),
        Some(REDACTED),
        "typing the placeholder stores that text"
    );
}

#[test]
fn a_queued_save_restores_a_value_the_older_put_replaced() {
    let mut s = crate::State::default();
    held(&mut s);
    s.session.projects.store.projects[0]
        .client
        .env_vars
        .as_mut()
        .unwrap()[0]
        .value = "B".into();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert_eq!(put_calls(&s).len(), 1, "the first value is stored");
    s.session.projects.store.projects[0]
        .client
        .env_vars
        .as_mut()
        .unwrap()[0]
        .value = "raw-secret".into();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert_eq!(put_calls(&s).len(), 1, "the second save waits");
    let call = put_calls(&s).remove(0);
    s.project_secret_replied(call, Ok(json!(null)));
    let body = s
        .session.secrets
        .sent
        .iter()
        .rev()
        .find_map(|(call, request)| match call {
            SecretCall::Put { .. } => request.body.as_ref(),
            _ => None,
        });
    assert_eq!(
        body.and_then(|body| body["value"].as_str()),
        Some("raw-secret"),
        "the queued save stores the value the older put replaced"
    );
}

#[test]
fn a_readded_secret_is_not_removed_by_a_failed_cleanup() {
    let mut s = crate::State::default();
    s.session.secrets.hold = true;
    s.session.projects.store.projects = vec![project_with("raw-secret")];
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    let call = put_calls(&s).remove(0);
    s.project_secret_replied(call, Ok(json!(null)));
    s.session.secrets.eager_drops.push(SecretName {
        project_id: "p-1".into(),
        key: "TOKEN".into(),
    });
    s.session.secrets.retry_eager = true;
    s.session.secrets.sent.clear();
    s.flush_secret_queue();
    assert!(
        s.session.secrets
            .sent
            .iter()
            .all(|(call, _)| !matches!(call, SecretCall::Drop { .. })),
        "a secret that is in the project again is not deleted"
    );
}

#[test]
fn a_failed_project_delete_is_retried_on_the_next_save() {
    let mut s = crate::State::default();
    s.session.secrets.hold = true;
    s.session.projects.store.projects = vec![project_with("raw-secret")];
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    let call = put_calls(&s).remove(0);
    s.project_secret_replied(call, Ok(json!(null)));
    s.session.secrets.sent.clear();
    s.forget_project_secrets("p-1");
    let call = s
        .session.secrets
        .sent
        .iter()
        .find_map(|(call, _)| match call {
            SecretCall::Drop { .. } => Some(call.clone()),
            _ => None,
        })
        .expect("the project delete removes its secret");
    s.project_secret_replied(
        call,
        Err(client::http::HttpError::Refused {
            status: 503,
            code: "KEYRING_ERROR".into(),
            message: "OS keychain unavailable".into(),
        }),
    );
    s.session.secrets.sent.clear();
    s.session.projects.store.projects.clear();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert!(
        s.session.secrets
            .sent
            .iter()
            .any(|(call, _)| matches!(call, SecretCall::Drop { .. })),
        "the next save retries the secret delete"
    );
}

#[test]
fn a_removed_secret_is_deleted_only_after_the_prefs_write_succeeds() {
    let mut s = crate::State::default();
    s.session.secrets.hold = true;
    s.session.projects.store.projects = vec![project_with("raw-secret")];
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    let call = put_calls(&s).remove(0);
    s.project_secret_replied(call, Ok(json!(null)));
    s.prefs_write_settled(Vec::new(), true, s.session.secrets.generation);
    s.session.projects.store.projects[0].client.env_vars = None;
    s.session.secrets.sent.clear();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert!(
        s.session.secrets
            .sent
            .iter()
            .all(|(call, _)| !matches!(call, SecretCall::Drop { .. })),
        "the delete waits for the prefs write"
    );
    let drops = s.session.secrets.pending_drops.clone();
    s.prefs_write_settled(drops, true, s.session.secrets.generation);
    assert!(
        s.session.secrets
            .sent
            .iter()
            .any(|(call, _)| matches!(call, SecretCall::Drop { .. })),
        "the delete runs after the prefs write succeeds"
    );
}

#[test]
fn a_failed_placeholder_edit_is_stored_again() {
    let mut s = crate::State::default();
    held(&mut s);
    s.session.projects.store.projects[0]
        .client
        .env_vars
        .as_mut()
        .unwrap()[0]
        .value = REDACTED.into();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    let call = put_calls(&s).remove(0);
    s.project_secret_replied(
        call,
        Err(client::http::HttpError::Refused {
            status: 503,
            code: "KEYRING_ERROR".into(),
            message: "OS keychain unavailable".into(),
        }),
    );
    s.session.secrets.sent.clear();
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    let body = s.session.secrets.sent.iter().find_map(|(call, request)| match call {
        SecretCall::Put { .. } => request.body.as_ref(),
        _ => None,
    });
    assert_eq!(
        body.and_then(|body| body["value"].as_str()),
        Some(REDACTED),
        "a failed store of the placeholder text is tried again"
    );
}

#[test]
fn an_older_prefs_ack_does_not_delete_a_secret_a_later_record_still_names() {
    let mut s = crate::State::default();
    s.session.secrets.hold = true;
    let mut record = Record::default();
    record.projects.insert(
        "p-1".into(),
        ClientFields {
            env_vars: Some(vec![EnvVar {
                key: "TOKEN".into(),
                value: REDACTED.into(),
                is_secret: Some(true),
            }]),
            ..ClientFields::default()
        },
    );
    s.session.secrets.unacked.push(SentPrefs {
        generation: 2,
        record,
    });
    s.prefs_write_settled(
        vec![SecretName {
            project_id: "p-1".into(),
            key: "TOKEN".into(),
        }],
        true,
        1,
    );
    assert!(
        s.session.secrets
            .sent
            .iter()
            .all(|(call, _)| !matches!(call, SecretCall::Drop { .. })),
        "a delete waits while a newer record write still names the secret"
    );
}

#[test]
fn an_older_prefs_ack_does_not_apply_a_newer_draft() {
    let mut s = crate::State::default();
    s.session.secrets.form = Some(FormHold {
        project_id: "p-1".into(),
        draft: Draft::default(),
        generation: 2,
    });
    s.prefs_write_settled(Vec::new(), true, 1);
    assert!(s.session.secrets.form.is_some(), "the newer draft stays dirty");
    s.prefs_write_settled(Vec::new(), true, 2);
    assert!(s.session.secrets.form.is_none(), "its own ack applies the draft");
}

/// The keychain refuses a secret: the project's record isn't written, neither with the secret
/// nor with a mark that has nothing behind it, and the user hears of it.
#[test]
fn a_refused_secret_writes_no_project_record() {
    let mut s = crate::State::default();
    held(&mut s);
    s.session.projects.store.projects[0].client.env_vars.as_mut().unwrap()[0].value = "next-secret".into();
    let sent = |s: &crate::State| s.session.sync.sent.iter().map(|c| format!("{c:?}")).filter(|c| c.contains("StoreWrite")).count();
    let before = sent(&s);
    s.projects_step(ProjectEvent::PersistProjectPrefs);
    assert_eq!(sent(&s), before, "the secret goes first");
    let call = put_calls(&s).remove(0);
    let refused = client::http::HttpError::Refused { status: 503, code: "KEYRING_ERROR".into(), message: "OS keychain unavailable".into() };
    s.project_secret_replied(call, Err(refused));
    assert_eq!(sent(&s), before);
    assert_eq!(s.toasts.visible().len(), 1);
}
