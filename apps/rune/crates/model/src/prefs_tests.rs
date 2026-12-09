use super::{ClientFields, EnvVar, REDACTED, Record, State};
use crate::projects::{Group, Project};

fn project(id: &str, name: &str) -> Project {
    Project {
        id: id.to_owned(),
        name: name.to_owned(),
        color: "blue".to_owned(),
        path: None,
        is_active: None,
        is_default: None,
        is_archived: None,
        client: Default::default(),
    }
}

fn group(id: &str) -> Group {
    Group {
        id: id.to_owned(),
        name: id.to_owned(),
        project_ids: Vec::new(),
        is_collapsed: None,
        color: None,
    }
}

#[test]
fn a_failed_write_is_written_again() {
    let mut prefs = State::default();
    let projects = [project("a", "A")];
    let written = prefs.persist(&projects, &[]).expect("first write");
    assert!(prefs.persist(&projects, &[]).is_none());
    prefs.write_failed(&written.signature);
    let written = prefs.persist(&projects, &[]).expect("retried write");
    assert_eq!(written.record.order, ["a"]);
}

#[test]
fn an_older_failure_keeps_a_newer_claim() {
    let mut prefs = State::default();
    let projects = [project("a", "A")];
    let old = prefs.persist(&projects, &[]).expect("first write");
    prefs
        .persist(&projects, &[group("g")])
        .expect("newer write");
    prefs.write_failed(&old.signature);
    assert!(prefs.persist(&projects, &[group("g")]).is_none());
}

#[test]
fn a_load_keeps_env_vars_and_the_host_record_redacts_secrets() {
    let mut prefs = State::default();
    let mut record = Record::default();
    record.projects.insert(
        "a".into(),
        ClientFields {
            env_vars: Some(vec![
                EnvVar {
                    key: "PATH".into(),
                    value: "/opt/bin".into(),
                    is_secret: None,
                },
                EnvVar {
                    key: "TOKEN".into(),
                    value: REDACTED.into(),
                    is_secret: Some(true),
                },
            ]),
            ..ClientFields::default()
        },
    );
    prefs.load(Some(record));
    let loaded = prefs.get("a").expect("loaded");
    assert_eq!(loaded.env_vars.as_ref().map(|v| v.len()), Some(2));

    let mut projects = [project("a", "A")];
    projects[0].client = loaded.clone();
    projects[0].client.env_vars.as_mut().unwrap()[1].value = "raw-secret".into();
    let written = prefs.persist(&projects, &[]).expect("write");
    assert!(
        written.record.projects["a"].env_vars.is_none(),
        "the recorded effect still omits env vars"
    );
    let mut host = written.record.clone();
    let puts = host.apply_env(&prefs.known);
    assert_eq!(
        host.projects["a"].env_vars.as_ref().unwrap()[0].value,
        "/opt/bin"
    );
    assert_eq!(
        host.projects["a"].env_vars.as_ref().unwrap()[1].value,
        REDACTED
    );
    assert_eq!(puts.len(), 1);
    assert_eq!(puts[0].key, "TOKEN");
    assert_eq!(puts[0].value, "raw-secret");
}

#[test]
fn removing_a_secret_names_it_for_deletion() {
    let mut prefs = State::default();
    let mut projects = [project("a", "A")];
    projects[0].client.env_vars = Some(vec![EnvVar {
        key: "TOKEN".into(),
        value: "raw".into(),
        is_secret: Some(true),
    }]);
    prefs.persist(&projects, &[]).expect("first");
    projects[0].client.env_vars = Some(vec![]);
    let written = prefs.persist(&projects, &[]).expect("removed");
    assert_eq!(written.drop_secrets.len(), 1);
    assert_eq!(written.drop_secrets[0].key, "TOKEN");
}
