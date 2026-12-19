//! Property tests for the picks a launched chat starts with, from 4862955d0 (#2331)
//! (#3012, P1.2f).

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Value, json};

use super::super::switch::LauncherPicks;
use super::launch_picks;

const MODELS: [&str; 3] = ["m-fast", "m-deep", "m-old"];
const MODES: [&str; 3] = ["ask", "code", "gone"];

/// The session lists some models and modes; the saved record and the launcher may name any.
fn case() -> impl Strategy<
    Value = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Vec<&'static str>,
        Vec<&'static str>,
    ),
> {
    (
        proptest::option::of(select(&MODELS[..]).prop_map(str::to_string)),
        proptest::option::of(select(&MODES[..]).prop_map(str::to_string)),
        proptest::option::of(select(&MODELS[..]).prop_map(str::to_string)),
        proptest::option::of(select(&MODES[..]).prop_map(str::to_string)),
        proptest::sample::subsequence(&MODELS[..], 0..=3),
        proptest::sample::subsequence(&MODES[..], 0..=3),
    )
}

proptest! {
    /// From 4862955d0 (#2331): the launcher shows the agent's saved model, but a chat
    /// launched with no pick of its own started on the agent's default. The launcher's own
    /// picks always win. Without one, the saved model and mode apply exactly when the new
    /// session lists them.
    #[test]
    fn a_launched_chat_starts_on_the_pick_the_launcher_shows(
        (picked_model, picked_mode, saved_model, saved_mode, listed_models, listed_modes) in case(),
    ) {
        let pending = (picked_model.is_some() || picked_mode.is_some()).then(|| LauncherPicks {
            model_id: picked_model.clone(),
            mode_id: picked_mode.clone(),
            config_values: None,
        });
        let mut saved = serde_json::Map::new();
        if let Some(model) = &saved_model {
            saved.insert("modelId".into(), json!(model));
        }
        if let Some(mode) = &saved_mode {
            saved.insert("modeId".into(), json!(mode));
        }
        let saved = Value::Object(saved);
        let models = json!({
            "availableModels": listed_models.iter().map(|id| json!({ "modelId": id })).collect::<Vec<_>>(),
        });
        let modes = json!({
            "availableModes": listed_modes.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>(),
        });
        let picks = launch_picks(pending, Some(&saved), Some(&models), Some(&modes), &[]).unwrap_or_default();

        let want_model = picked_model.clone().or_else(|| saved_model.clone().filter(|m| listed_models.contains(&m.as_str())));
        let want_mode = picked_mode.clone().or_else(|| saved_mode.clone().filter(|m| listed_modes.contains(&m.as_str())));
        prop_assert_eq!(picks.model_id, want_model);
        prop_assert_eq!(picks.mode_id, want_mode);
    }
}
