//! An OpenCode the user installed outside Troupe, in Settings, the launcher and onboarding.

use model::settings::agents::{CheckReason, Origin};
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::composer::Host;
use crate::tests::{present, runtime_with};

const ID: &str = "acp-registry:opencode";
const OWN: &str = "/home/u/.opencode/bin/opencode";
const MANAGED: &str = "/data/acp-registry-binaries/opencode/opencode";

fn distribution() -> Value {
    json!({ "binary": { "linux-x86_64": { "cmd": "./opencode", "archive": "https://example.com/o.tar.gz", "args": ["acp"] } } })
}

fn catalog(installed: Value) -> Value {
    json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [
        { "id": "opencode", "name": "OpenCode", "version": "2.6.0", "description": "The open source coding agent", "status": "ready",
          "distribution": distribution(), "installed": installed }
    ] })
}

fn external() -> Value {
    catalog(json!({ "command": OWN, "args": ["acp"], "external": true, "externalVersion": "2.7.0" }))
}

fn managed() -> Value {
    catalog(json!({ "command": MANAGED, "args": ["acp"], "version": "2.6.0" }))
}

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    for _ in 0..4 {
        let now = rt.state.now + 0.5;
        rt.frame(now);
    }
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Settings → Agents after a check found OpenCode 2.8.0 in the registry.
fn settings(catalog: Value, command: &str) -> Runtime<State> {
    let mut s = crate::tests::loaded();
    s.agents_loaded(Some(json!([{ "id": ID, "configId": ID, "name": "OpenCode", "command": command, "args": ["acp"], "env": {} }])));
    s.acp_catalog_fetched(Ok(catalog.clone()));
    let mut rt = runtime_with(s, (1280.0, 900.0));
    edit(&mut rt, |s| s.open_settings(Some(model::settings::agents::PAGE)));
    edit(&mut rt, |s| {
        s.acp_catalog_fetched(Ok(catalog));
        let snapshot = json!({ "source": "network", "agents": [{ "id": "opencode", "name": "OpenCode", "version": "2.8.0", "distribution": distribution() }] });
        s.agents_ui.registry.on_snapshot(CheckReason::Background, &snapshot);
        s.session.composer.picked = Some(ID.into());
    });
    rt
}

fn launcher_offers(rt: &Runtime<State>) -> bool {
    let t = theme::tokens(theme::DEFAULT_FAMILY, false);
    rt.state.launcher_update_cta(t, &Host::Launcher("p-a".into()), false).is_some()
}

fn onboarding(catalog: Value) -> Runtime<State> {
    let mut s = crate::tests::connected();
    s.first_run.latched = Some(model::setup::Decision::Show);
    s.onboarding_step(1);
    s.first_run.agents_step.checking = true;
    s.acp_catalog_fetched(Ok(catalog));
    let mut rt = runtime_with(s, (1280.0, 900.0));
    edit(&mut rt, |_| {});
    rt
}

#[test]
fn an_external_opencode_shows_its_version_and_offers_no_update() {
    let mut rt = settings(external(), OWN);
    assert!(present(&rt, "agent-row-opencode"));
    assert!(shows(&rt, "v2.7.0"));
    assert!(!shows(&rt, "v2.6.0"));
    for key in ["update", "drift", "latest"] {
        assert!(!present(&rt, key), "{key} is not shown");
    }
    assert!(!launcher_offers(&rt));
    edit(&mut rt, |s| s.agents_update(ID, Origin::Launcher));
    assert!(!rt.state.agents_ui.updates.running(ID));

    let rt = onboarding(external());
    assert!(shows(&rt, "v2.7.0 · Found on this computer"));
    assert!(!shows(&rt, "Install"));
}

#[test]
fn a_managed_opencode_still_offers_its_update() {
    let rt = settings(managed(), MANAGED);
    assert!(present(&rt, "update"));
    assert!(launcher_offers(&rt));
}

/// Not a check: renders both screens to `opencode-*.png` in the temp dir.
/// `cargo test -p troupe-app opencode_install_png -- --ignored --nocapture`
#[test]
#[ignore]
fn opencode_install_png() {
    for (mut rt, key, name) in [(settings(external(), OWN), "settings-available-agents", "settings"), (onboarding(external()), "onboarding-agents", "onboarding")] {
        let px = rt.capture_subtree_pixels(key).unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("opencode-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
}
