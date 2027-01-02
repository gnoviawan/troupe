//! Grok's permission modes as ACP session modes.
//!
//! Grok has plan mode per session (`session/set_mode`) and one permission
//! level for the whole process (`x.ai/yolo_mode_changed`). It lists neither.

use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::{json, Value};

use super::{note, object, text, Out};

pub(super) const ASK: &str = "default";
pub(super) const PLAN: &str = "plan";
pub(super) const AUTO: &str = "auto";
pub(super) const ALWAYS: &str = "bypassPermissions";

const MODES: [(&str, &str, &str); 4] = [
    (ASK, "Ask first", "Ask before edits and commands"),
    (PLAN, "Plan", "Explore and write a plan before any change"),
    (
        AUTO,
        "Auto",
        "Grok checks each action and asks about risky ones",
    ),
    (ALWAYS, "Always approve", "Run every action without asking"),
];

pub(super) struct Modes {
    home: Option<PathBuf>,
    /// The permission level outside plan mode.
    level: &'static str,
    planning: HashSet<String>,
    /// Grok lists modes itself.
    native: bool,
    switched: Option<std::time::Instant>,
}

fn level_of(name: &str) -> &'static str {
    match name {
        "always-approve" | "bypassPermissions" => ALWAYS,
        "auto" => AUTO,
        _ => ASK,
    }
}

/// The level `[ui]` of Grok's `config.toml` sets.
pub(super) fn configured(config: &str) -> Option<&'static str> {
    let mut in_ui = false;
    let (mut mode, mut legacy, mut yolo) = (None, None, None);
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_ui = line.split('#').next().unwrap_or_default().trim() == "[ui]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_ui) else {
            continue;
        };
        let value = value
            .split('#')
            .next()
            .unwrap_or_default()
            .trim()
            .trim_matches(['"', '\'']);
        match key.trim() {
            "permission_mode" => mode = Some(level_of(value)),
            "approval_mode" => {
                legacy = Some(if value == "always-approve" {
                    ALWAYS
                } else {
                    ASK
                })
            }
            "yolo" => yolo = Some(if value == "true" { ALWAYS } else { ASK }),
            _ => {}
        }
    }
    mode.or(legacy).or(yolo)
}

fn launched(args: &[String]) -> Option<&'static str> {
    if args
        .iter()
        .any(|a| a == "--always-approve" || a == "--yolo")
    {
        return Some(ALWAYS);
    }
    args.iter().enumerate().find_map(|(at, arg)| {
        let value = match arg.strip_prefix("--permission-mode")? {
            "" => args.get(at + 1)?.as_str(),
            rest => rest.strip_prefix('=')?,
        };
        Some(level_of(value))
    })
}

impl Modes {
    pub(super) fn new(home: Option<PathBuf>, args: &[String], headless: bool) -> Self {
        let config = || {
            let file = home.as_ref()?.join("config.toml");
            configured(&std::fs::read_to_string(file).ok()?)
        };
        // The host answers for a headless session, so Grok has to ask it.
        let level = if headless {
            ASK
        } else {
            launched(args).or_else(config).unwrap_or(ASK)
        };
        Self {
            home,
            level,
            planning: HashSet::new(),
            native: false,
            switched: None,
        }
    }

    fn current(&self, session: &str) -> &'static str {
        if self.planning.contains(session) {
            PLAN
        } else {
            self.level
        }
    }

    /// Open the session at the level the chat shows.
    pub(super) fn pin(&self, params: &mut Value) {
        let meta = object(params, "_meta");
        meta.insert("yoloMode".into(), json!(self.level == ALWAYS));
        meta.insert("autoMode".into(), json!(self.level == AUTO));
    }

    /// Add the modes to the reply that opened `session`.
    pub(super) fn opened(&mut self, session: &str, reopened: bool, result: &mut Value) {
        if result.get("modes").is_some_and(Value::is_object) {
            self.native = true;
            return;
        }
        if reopened && self.was_planning(session) {
            self.planning.insert(session.to_string());
        }
        let modes: Vec<Value> = MODES
            .iter()
            .map(|(id, name, about)| json!({ "id": id, "name": name, "description": about }))
            .collect();
        result["modes"] =
            json!({ "currentModeId": self.current(session), "availableModes": modes });
    }

    /// Grok keeps plan mode across restarts and does not report it.
    fn was_planning(&self, session: &str) -> bool {
        let safe = !session.is_empty()
            && session
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-');
        let Some(home) = self.home.as_ref().filter(|_| safe) else {
            return false;
        };
        let Ok(folders) = std::fs::read_dir(home.join("sessions")) else {
            return false;
        };
        folders.flatten().any(|folder| {
            let file = folder.path().join(session).join("plan_mode.json");
            std::fs::read_to_string(file)
                .ok()
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .is_some_and(|saved| matches!(text(&saved, "state"), Some("Pending" | "Active")))
        })
    }

    fn set_level(&mut self, out: &mut Out, level: &'static str, by: &str, sessions: &[String]) {
        out.agent.push(note(
            "_x.ai/yolo_mode_changed",
            json!({ "yolo_mode": level == ALWAYS, "auto_mode": level == AUTO }),
        ));
        self.switched = Some(std::time::Instant::now());
        self.follow(out, level, by, sessions);
    }

    fn follow(&mut self, out: &mut Out, level: &'static str, by: &str, sessions: &[String]) {
        if self.level == level {
            return;
        }
        self.level = level;
        for other in sessions {
            if other != by && !self.planning.contains(other) {
                out.update(other, mode_update(level));
            }
        }
    }

    /// `session/set_mode` from the host. False when Grok handles it alone.
    pub(super) fn switch(&mut self, out: &mut Out, frame: &mut Value, sessions: &[String]) -> bool {
        if self.native {
            return false;
        }
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        let Some((mode, ..)) = MODES
            .iter()
            .find(|(id, ..)| Some(*id) == text(&frame["params"], "modeId"))
        else {
            return false;
        };
        log::info!("[acp-vendor] grok mode set to {mode}");
        // Plan mode asks, whatever level came before.
        let level = if *mode == PLAN { ASK } else { mode };
        self.set_level(out, level, &session, sessions);
        if *mode == PLAN {
            self.planning.insert(session);
        } else {
            self.planning.remove(&session);
            frame["params"]["modeId"] = json!(ASK);
        }
        true
    }

    /// Grok's `current_mode_update`.
    pub(super) fn reported(&mut self, session: &str, update: &mut Value) {
        if self.native {
            return;
        }
        if text(update, "currentModeId") == Some(PLAN) {
            self.planning.insert(session.to_string());
        } else {
            self.planning.remove(session);
        }
        update["currentModeId"] = json!(self.current(session));
    }

    /// `x.ai/sessions/changed` says whether Grok approves everything, as after
    /// its `/always-approve` command.
    pub(super) fn observed(&mut self, out: &mut Out, params: &Value, sessions: &[String]) {
        // A report sent before the last switch arrived is stale.
        if self.switched.is_some_and(|at| at.elapsed().as_secs() < 2) {
            return;
        }
        for entry in super::list(params, "upserted") {
            let Some(session) =
                text(entry, "sessionId").filter(|s| sessions.iter().any(|o| o == s))
            else {
                continue;
            };
            match (entry["yolo"].as_bool(), self.level) {
                (Some(true), ASK | AUTO) => self.follow(out, ALWAYS, "", sessions),
                (Some(false), ALWAYS) => self.follow(out, ASK, "", sessions),
                _ => continue,
            }
            log::info!(
                "[acp-vendor] grok changed its own mode to {} ({})",
                self.level,
                crate::logging::redact_session_id(session)
            );
        }
    }
}

fn mode_update(mode: &str) -> Value {
    json!({ "sessionUpdate": "current_mode_update", "currentModeId": mode })
}
