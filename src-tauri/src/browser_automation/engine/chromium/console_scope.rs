//! Which console events belong to a tab's own page. Chromium reports
//! `Runtime.consoleAPICalled` for every frame in the target, child iframes
//! included; the preview console, like React's frame-scoped console bridge,
//! shows only the top frame's page. The tab tracks the execution contexts of
//! its main frame's default world and drops events from any other context.

use std::collections::HashSet;

use serde_json::Value;

#[derive(Debug, Default)]
pub(super) struct ConsoleScope {
    contexts: HashSet<i64>,
}

impl ConsoleScope {
    /// Apply a `Runtime.executionContext*` event. `main_frame` is the tab's
    /// top frame id. Returns false for other methods.
    pub(super) fn track(&mut self, main_frame: &str, method: &str, params: &Value) -> bool {
        match method {
            "Runtime.executionContextCreated" => {
                let context = &params["context"];
                let frame = context.pointer("/auxData/frameId").and_then(Value::as_str);
                // An isolated world (automation helpers) is not the page.
                let default_world = context
                    .pointer("/auxData/isDefault")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                if let (Some(id), Some(frame)) = (context["id"].as_i64(), frame) {
                    if frame == main_frame && default_world {
                        self.contexts.insert(id);
                    }
                }
                true
            }
            "Runtime.executionContextDestroyed" => {
                if let Some(id) = params["executionContextId"].as_i64() {
                    self.contexts.remove(&id);
                }
                true
            }
            "Runtime.executionContextsCleared" => {
                self.contexts.clear();
                true
            }
            _ => false,
        }
    }

    /// True when a console event came from the main frame's page.
    pub(super) fn admits(&self, method: &str, params: &Value) -> bool {
        let context = match method {
            "Runtime.consoleAPICalled" => params["executionContextId"].as_i64(),
            "Runtime.exceptionThrown" => params
                .pointer("/exceptionDetails/executionContextId")
                .and_then(Value::as_i64),
            // `Log` is not enabled on preview tabs; keep its browser-level
            // entries if it ever is.
            _ => return true,
        };
        context.is_some_and(|id| self.contexts.contains(&id))
    }
}

#[cfg(test)]
#[path = "console_scope_tests.rs"]
mod tests;
