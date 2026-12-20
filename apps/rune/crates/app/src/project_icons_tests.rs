use model::projects::Project;
use serde_json::{Value, json};

use super::{Attempts, STALE_MS, data_uri, due, image_backing, stored};
use crate::project_custom_icons::CustomIcons;
use crate::tests::loaded;

fn project(id: &str, path: Option<&str>, icon: Option<Value>) -> Project {
    let mut value = json!({ "id": id, "name": id, "color": "blue" });
    if let Some(path) = path {
        value["path"] = json!(path);
    }
    if let Some(icon) = icon {
        value["icon"] = icon;
    }
    serde_json::from_value(value).expect("a project")
}

fn ids(due: &[(String, String)]) -> Vec<&str> {
    due.iter().map(|(id, _)| id.as_str()).collect()
}

#[test]
fn only_projects_with_a_folder_and_no_fresh_icon_are_resolved() {
    let now = 10.0 * STALE_MS;
    let projects = [
        project("bare", Some("/w/bare"), None),
        project("no-folder", None, None),
        project("fresh", Some("/w/fresh"), Some(json!({ "dataUri": "data:image/png;base64,AA", "fetchedAt": now - 1.0 }))),
        project("stale", Some("/w/stale"), Some(json!({ "dataUri": "data:image/png;base64,AA", "fetchedAt": now - STALE_MS - 1.0 }))),
    ];
    let mut attempts = Attempts::default();
    assert_eq!(ids(&due(&projects, &mut attempts, &CustomIcons::default(), now)), ["bare", "stale"]);
}

#[test]
fn a_tried_project_waits_a_day_unless_its_folder_moves() {
    let mut attempts = Attempts::default();
    let at = 5.0 * STALE_MS;
    assert_eq!(ids(&due(&[project("p", Some("/w/a"), None)], &mut attempts, &CustomIcons::default(), at)), ["p"]);
    assert!(due(&[project("p", Some("/w/a"), None)], &mut attempts, &CustomIcons::default(), at + 1.0).is_empty(), "a miss does not loop");
    assert_eq!(ids(&due(&[project("p", Some("/w/b"), None)], &mut attempts, &CustomIcons::default(), at + 2.0)), ["p"], "a moved folder resolves again");
    assert_eq!(ids(&due(&[project("p", Some("/w/b"), None)], &mut attempts, &CustomIcons::default(), at + 3.0 + STALE_MS)), ["p"], "a day later it tries again");
}

#[test]
fn a_reply_stores_the_payload_with_its_stamp_and_a_miss_stores_null() {
    let hit = json!({ "dataUri": "data:image/png;base64,AA", "mime": "image/png", "source": "file" });
    assert_eq!(
        stored(&hit, 42.0),
        Some(json!({ "dataUri": "data:image/png;base64,AA", "mime": "image/png", "source": "file", "fetchedAt": 42.0 }))
    );
    assert_eq!(stored(&Value::Null, 42.0), Some(Value::Null));
    assert_eq!(stored(&json!({ "mime": "image/png" }), 42.0), None, "no data URI keeps the stored icon");
}

#[test]
fn a_resolved_icon_lands_on_its_project_and_a_moved_project_ignores_it() {
    let mut s = loaded();
    let hit = json!({ "dataUri": "data:image/png;base64,AA", "mime": "image/png", "source": "remote" });
    s.project_icon_fetched("p-b".to_owned(), "/w/elsewhere".to_owned(), Ok(hit.clone()));
    let beta = |s: &crate::State| s.session.projects.store.projects.iter().find(|p| p.id == "p-b").cloned().expect("beta");
    assert_eq!(data_uri(&beta(&s)), None, "a reply for an old path is dropped");

    s.project_icon_fetched("p-b".to_owned(), "/w/beta".to_owned(), Ok(hit));
    assert_eq!(data_uri(&beta(&s)), Some("data:image/png;base64,AA"));

    s.project_icon_fetched("p-b".to_owned(), "/w/beta".to_owned(), Ok(Value::Null));
    assert_eq!(data_uri(&beta(&s)), None, "a resolved miss clears it back to the letter badge");
}

#[test]
fn a_custom_icon_is_never_resolved_even_when_stale() {
    let now = 10.0 * STALE_MS;
    let custom = json!({ "dataUri": "data:image/png;base64,AA", "mime": "image/png", "source": "custom" });
    let projects = [project("custom", Some("/w/custom"), Some(custom)), project("plain", Some("/w/plain"), None)];
    let mut attempts = Attempts::default();
    assert_eq!(ids(&due(&projects, &mut attempts, &CustomIcons::default(), now)), ["plain"]);
}

#[test]
fn a_forgotten_attempt_is_resolved_again_at_once() {
    let mut attempts = Attempts::default();
    let at = 5.0 * STALE_MS;
    let plain = [project("p", Some("/w/a"), None)];
    assert_eq!(ids(&due(&plain, &mut attempts, &CustomIcons::default(), at)), ["p"]);
    assert!(due(&plain, &mut attempts, &CustomIcons::default(), at + 1.0).is_empty());
    attempts.forget("p");
    assert_eq!(ids(&due(&plain, &mut attempts, &CustomIcons::default(), at + 2.0)), ["p"], "Reset to default resolves now");
}

#[test]
fn a_resolve_landing_after_a_custom_icon_is_dropped() {
    let mut s = loaded();
    let custom = json!({ "dataUri": "data:image/png;base64,Q1VTVE9N", "mime": "image/png", "source": "custom" });
    let client = model::prefs::ClientFields { icon: Some(custom), ..Default::default() };
    s.projects_step(model::projects::Event::UpdateProject("p-b".into(), model::projects::ProjectUpdates { client, ..Default::default() }));
    let hit = json!({ "dataUri": "data:image/png;base64,AA", "mime": "image/png", "source": "remote" });
    s.project_icon_fetched("p-b".to_owned(), "/w/beta".to_owned(), Ok(hit));
    let beta = s.session.projects.store.projects.iter().find(|p| p.id == "p-b").cloned().expect("beta");
    assert_eq!(data_uri(&beta), Some("data:image/png;base64,Q1VTVE9N"));
}

#[test]
fn an_icon_sits_on_the_neutral_muted_surface_never_the_project_colour() {
    for (theme, dark) in [("termul", true), ("termul-light", false), ("nord", true), ("github-light", false)] {
        let t = theme::tokens(theme, dark);
        assert_eq!(image_backing(t), t.colors.muted, "{theme}: `.project-avatar-media::before` is `--muted`");
        for color in ["blue", "cyan", "green", "orange", "pink", "purple", "red", "yellow", "gray"] {
            let (fill, _) = ui::shell::project_avatar_colors(t, color);
            assert_ne!(image_backing(t), fill, "{theme}/{color}: transparent pixels never show the project fill");
        }
    }
}
