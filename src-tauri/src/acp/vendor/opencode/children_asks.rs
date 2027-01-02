//! Requests of children. OpenCode sends them on the chat's session. They go
//! to the driver under the child's, so they outlive the chat's turn.

use serde_json::{json, Value};

use super::{Tracker, META};
use crate::acp::vendor::opencode::{text, Ctx, Out};

impl Tracker {
    pub(super) fn request(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        method: &str,
        mut frame: Value,
    ) -> Value {
        let params = &mut frame["params"];
        let root = text(params, "sessionId").unwrap_or_default().to_string();
        let child = match method {
            "session/request_permission" if params["toolCall"].is_object() => {
                let call = &mut params["toolCall"];
                let child = text(&call["_meta"][META], "id")
                    .filter(|c| *c != root)
                    .map(str::to_string);
                if let Some(child) = &child {
                    ctx.adopt(child, &root);
                }
                let session = child.as_deref().unwrap_or(&root);
                let id = text(call, "toolCallId").unwrap_or_default();
                if let Some(input) = self.held_input(session, id) {
                    if call["rawInput"].is_null() {
                        call["rawInput"] = input.clone();
                    }
                }
                child
            }
            "elicitation/create" => self.form_owner(&root, params),
            _ => None,
        };
        let Some(child) = child.filter(|_| self.shown) else {
            return frame;
        };
        let Some(kid) = self
            .kids
            .get_mut(&child)
            .filter(|kid| kid.open && kid.root == root)
        else {
            return frame;
        };
        kid.asks += 1;
        let (under, wire) = (kid.under.clone(), kid.wire.clone());
        params["sessionId"] = json!(wire);
        self.asks.insert(frame["id"].to_string(), child);
        self.show(out, &under, &wire, json!({ "state": "requires_action" }));
        log::info!(
            "[acp-opencode] a request of child {} waits",
            super::short(&wire)
        );
        frame
    }

    /// The child a form comes from. OpenCode names it only in the form's
    /// title, `<child title>: <form title>`.
    fn form_owner(&self, root: &str, params: &Value) -> Option<String> {
        let open = || {
            self.kids
                .iter()
                .filter(|(_, kid)| kid.root == root && kid.open)
        };
        if let Some(call) = text(params, "toolCallId") {
            return open()
                .find(|(id, _)| call.starts_with(&format!("{id}:")))
                .map(|(id, _)| id.clone());
        }
        let message = text(params, "message")?;
        let mut owners = open().filter(|(_, kid)| {
            !kid.title.is_empty()
                && message
                    .strip_prefix(kid.title.as_str())
                    .is_some_and(|rest| rest.starts_with(": "))
        });
        let (id, _) = owners.next()?;
        owners.next().is_none().then(|| id.clone())
    }

    pub(super) fn answered(&mut self, out: &mut Out, id: &Value) {
        let Some(child) = self.asks.remove(&id.to_string()) else {
            return;
        };
        let Some(kid) = self.kids.get_mut(&child).filter(|kid| kid.open) else {
            return;
        };
        kid.asks = kid.asks.saturating_sub(1);
        if kid.asks == 0 {
            let (under, wire) = (kid.under.clone(), kid.wire.clone());
            self.show(out, &under, &wire, json!({ "state": "running" }));
        }
    }
}
