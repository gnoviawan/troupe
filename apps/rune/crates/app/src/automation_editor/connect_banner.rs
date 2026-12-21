//! The connect banner (`ConnectBanner.tsx`) over the editor's canvas while an edge is drawn:
//! where it starts, and that dimmed steps cannot take it. The desktop banner is centred under
//! the top edge; the phone's spans it and asks for a drop (or, for a tap-started connection, a
//! tap) with Cancel.

use model::automations::ops::refuse_connect;
use model::automations::{Edge, Graph, Port};
use rune::{El, row, text};
use theme::Tokens;
use ui::automations::port_look;
use ui::type_::{TEXT_SM, TEXT_SM_MEDIUM, TEXT_XS};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

/// `Connecting from`.
pub const CONNECTING: &str = "Connecting from";
pub const DIMMED: &str = "Dimmed steps cannot take this edge.";
pub const TAP_PHONE: &str = "Tap a node to connect";
pub const DROP_PHONE: &str = "Drop on a node to connect";

/// Whether the step `to` cannot take an edge drawn from `from` at `port`: the card dims
/// (`canTake` in `AutomationFlow`). The step the edge starts at never dims.
pub fn cannot_take(graph: &Graph, from: &str, port: &str, to: &str) -> bool {
    if from == to {
        return false;
    }
    serde_json::from_value::<Port>(serde_json::Value::String(port.to_owned())).is_ok_and(|port| {
        let edge = Edge { from: from.to_owned(), port, to: to.to_owned() };
        refuse_connect(graph, &edge).is_some()
    })
}

/// The step's label, then ` · port` unless the port is the plain `out` (`source`).
fn source(t: &Tokens, from: &str, port: &str, ink: rune::Color) -> Vec<El> {
    let c = &t.colors;
    let mut parts = vec![text(from.to_owned()).font(TEXT_SM_MEDIUM).color(c.foreground)];
    if port != "out" {
        let tone = serde_json::from_value::<Port>(serde_json::Value::String(port.to_owned())).map_or(c.muted_foreground, |p| port_look(t, p).0);
        parts.push(text(" \u{b7} ".to_owned()).font(TEXT_SM).color(ink));
        parts.push(text(port.to_owned()).font(TEXT_SM).color(tone));
    }
    parts
}

/// The banner for an edge drawn from `from` (a step's label) at `port`; `tap` is a connection
/// started with a tap, which waits for a tap and can be cancelled.
pub fn banner(t: &'static Tokens, from: &str, port: &str, tap: bool, phone: bool) -> El {
    let c = &t.colors;
    let mut shell = row()
        .key("automation-connect-banner")
        .role("status")
        .gap(12.0)
        .px(16.0)
        .py(8.0)
        .items_center()
        .radius(12.0)
        .border(1.0, c.border)
        .fill(c.popover);
    if phone {
        let ask = if tap { TAP_PHONE } else { DROP_PHONE };
        let mut line = row().min_w(0.0).items_center().child(text("from ".to_owned()).font(TEXT_SM).color(c.muted_foreground));
        line = line.children(source(t, from, port, c.muted_foreground));
        shell = shell.w_full().child(
            rune::col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(ask.to_owned()).font(TEXT_SM).color(c.foreground))
                .child(line),
        );
    } else {
        let mut line = row().items_center().child(text(format!("{CONNECTING} ")).font(TEXT_SM).color(c.foreground));
        line = line.children(source(t, from, port, c.foreground));
        shell = shell.child(line).child(
            row()
                .pl(12.0)
                .border_sides([0.0, 0.0, 0.0, 1.0], c.border)
                .child(text(DIMMED.to_owned()).font(TEXT_XS).color(c.muted_foreground)),
        );
    }
    if tap {
        let cancel = if phone {
            Button::new("Cancel").variant(ButtonVariant::Outline).size(ButtonSize::Touch)
        } else {
            Button::new("Esc to cancel").variant(ButtonVariant::Ghost).size(ButtonSize::Xs)
        };
        shell = shell.child(cancel.build(t).key("automation-connect-cancel").on_press(|s: &mut State| s.automation_cancel_connect()));
    }
    let shell = ui::paint::shadows(shell, &t.shadows.elevation_lg);
    if phone {
        row().pin(Some(12.0), Some(12.0), Some(12.0), None).child(shell)
    } else {
        row().pin(Some(0.0), Some(12.0), Some(0.0), None).justify_center().child(shell)
    }
}

#[cfg(test)]
#[path = "connect_banner_tests.rs"]
mod tests;
