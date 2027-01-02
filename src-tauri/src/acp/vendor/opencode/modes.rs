//! Keeps the two views of the mode in step.
//!
//! OpenCode shows one setting twice: as the legacy `modes` and as the `mode`
//! config option. It sends no update after a switch the client asked for, so
//! the host would learn of it in the view that was used only. This stage adds
//! the update the other view misses. OpenCode before 2.7 has the option alone:
//! the stage gives the host the legacy view too.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::{is_open, list, text, Asked, Ctx, Out, Stage};

const MODE: &str = "mode";

#[derive(Default)]
pub(super) struct Modes {
    chats: HashMap<String, Views>,
}

/// What the host knows of one session's mode.
struct Views {
    options: Vec<Value>,
    /// The mode the legacy view shows.
    shown: String,
    /// The legacy view is this stage's: OpenCode sent none.
    made: bool,
}

fn mode_option(options: &[Value]) -> Option<&Value> {
    options.iter().find(|o| text(o, "id") == Some(MODE))
}

fn mode_of(options: &[Value]) -> Option<String> {
    text(mode_option(options)?, "currentValue").map(str::to_string)
}

fn options_in(value: &Value) -> Option<Vec<Value>> {
    value.get("configOptions")?.as_array().cloned()
}

fn mode_update(mode: &str) -> Value {
    json!({ "sessionUpdate": "current_mode_update", "currentModeId": mode })
}

fn options_update(options: &[Value]) -> Value {
    json!({ "sessionUpdate": "config_option_update", "configOptions": options })
}

/// The legacy view of a `mode` option.
fn legacy(option: &Value) -> Option<Value> {
    let current = text(option, "currentValue")?;
    let modes: Vec<Value> = list(option, "options")
        .iter()
        .filter_map(|choice| {
            let id = text(choice, "value")?;
            let mut mode = json!({ "id": id, "name": text(choice, "name").unwrap_or(id) });
            if let Some(about) = text(choice, "description") {
                mode["description"] = json!(about);
            }
            Some(mode)
        })
        .collect();
    (!modes.is_empty()).then(|| json!({ "currentModeId": current, "availableModes": modes }))
}

impl Views {
    /// Put `mode` in the option view. `true` when that changed it.
    fn set(&mut self, mode: &str) -> bool {
        match self.options.iter_mut().find(|o| text(o, "id") == Some(MODE)) {
            Some(option) if text(option, "currentValue") != Some(mode) => {
                option["currentValue"] = json!(mode);
                true
            }
            _ => false,
        }
    }

    /// Take `options`. Returns the mode the legacy view must move to.
    fn take(&mut self, options: Vec<Value>) -> Option<String> {
        let mode = mode_of(&options);
        self.options = options;
        let mode = mode.filter(|mode| *mode != self.shown)?;
        self.shown.clone_from(&mode);
        Some(mode)
    }
}

impl Modes {
    fn opened(&mut self, asked: &Asked, result: &mut Value) {
        let session = text(result, "sessionId").unwrap_or(&asked.session).to_string();
        let Some(options) = options_in(result) else {
            self.chats.remove(&session);
            return;
        };
        let Some(shown) = mode_of(&options) else {
            self.chats.remove(&session);
            return;
        };
        let made = !result.get("modes").is_some_and(Value::is_object);
        if made {
            match mode_option(&options).and_then(legacy) {
                Some(modes) => result["modes"] = modes,
                None => {
                    self.chats.remove(&session);
                    return;
                }
            }
            log::debug!("[acp-opencode] added the legacy modes view");
        }
        let shown = text(&result["modes"], "currentModeId").map_or(shown, str::to_string);
        self.chats.insert(session, Views { options, shown, made });
    }
}

impl Stage for Modes {
    fn host(&mut self, _ctx: &mut Ctx, _out: &mut Out, method: &str, mut frame: Value) -> Option<Value> {
        let session = text(&frame["params"], "sessionId").unwrap_or_default().to_string();
        match method {
            "session/close" => {
                self.chats.remove(&session);
            }
            "session/set_mode" if self.chats.get(&session).is_some_and(|v| v.made) => {
                let mode = frame["params"]["modeId"].clone();
                frame["method"] = json!("session/set_config_option");
                frame["params"] = json!({ "sessionId": session, "configId": MODE, "value": mode });
            }
            _ => {}
        }
        Some(frame)
    }

    fn replied(&mut self, ctx: &mut Ctx, out: &mut Out, asked: &Asked, mut frame: Value) -> Option<Value> {
        let session = asked.session.as_str();
        let Some(result) = frame.get_mut("result").filter(|r| r.is_object()) else {
            return Some(frame);
        };
        match asked.method.as_str() {
            m if is_open(m) || m == "session/fork" => self.opened(asked, result),
            "session/set_mode" => {
                let (Some(views), Some(mode)) = (self.chats.get_mut(session), text(&asked.params, "modeId")) else {
                    return Some(frame);
                };
                let now = match options_in(result) {
                    Some(options) => {
                        let now = mode_of(&options).unwrap_or_else(|| mode.to_string());
                        views.options = options;
                        *result = json!({});
                        out.update(session, options_update(&views.options));
                        now
                    }
                    None => {
                        if views.set(mode) {
                            out.update(session, options_update(&views.options));
                        }
                        mode.to_string()
                    }
                };
                log::debug!("[acp-opencode] the mode option follows a mode switch");
                views.shown.clone_from(&now);
                if let Some(chat) = ctx.chats.get_mut(session) {
                    chat.mode = now;
                }
            }
            "session/set_config_option" => {
                if let (Some(views), Some(options)) = (self.chats.get_mut(session), options_in(result)) {
                    if let Some(mode) = views.take(options) {
                        log::debug!("[acp-opencode] the mode follows the mode option");
                        out.update(session, mode_update(&mode));
                    }
                }
            }
            _ => {}
        }
        Some(frame)
    }

    fn update(&mut self, _ctx: &mut Ctx, out: &mut Out, session: &str, frame: Value) -> Option<Value> {
        let update = &frame["params"]["update"];
        let Some(views) = self.chats.get_mut(session) else {
            return Some(frame);
        };
        match text(update, "sessionUpdate") {
            Some("config_option_update") => {
                if let Some(mode) = options_in(update).and_then(|options| views.take(options)) {
                    // After the options, as OpenCode orders the two.
                    out.host.push(frame);
                    out.update(session, mode_update(&mode));
                    return None;
                }
            }
            Some("current_mode_update") => {
                let mode = text(update, "currentModeId").unwrap_or_default();
                if mode.is_empty() {
                    return Some(frame);
                }
                if views.shown == mode && mode_of(&views.options).as_deref() == Some(mode) {
                    // Told already, with the options that came before.
                    return None;
                }
                views.shown = mode.to_string();
                if views.set(mode) {
                    out.update(session, options_update(&views.options));
                }
            }
            _ => {}
        }
        Some(frame)
    }
}

#[cfg(test)]
#[path = "modes_tests.rs"]
mod tests;
