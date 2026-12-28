//! The automation graph on a `troupe-flow` canvas (`flow-graph.ts` `toFlow`, `NodeCard.tsx`,
//! `PortEdgeView.tsx`): a card per step plus the trigger card, an edge per drawable edge in its
//! port's colour, and on a run each card's status and how each edge took part.

use std::collections::HashMap;

use model::automations::format::{
    self, format_date_time, format_duration, node_key_detail, trigger_label,
};
use model::automations::layout::{
    INPUT_PORT_Y, drawable_edges, has_slots, output_port_y, place_nodes,
};
use model::automations::ops::output_ports;
use model::automations::run::{EdgeRun, Overlay};
use model::automations::{
    Graph, Issue, Layout, NodeSpec, Port, RunTrigger, TRIGGER, Trigger, kinds,
};
use rune::{El, text};
use theme::Tokens;
use troupe_flow::canvas::{Card, Look, OutPort, Selection, Wire};
use ui::automations::{CARD_H, CARD_W, Face, card, glyph, kind_icon, port_look};
use ui::type_::TEXT_XS;

use crate::State;

/// What the canvas draws beside the graph.
pub struct Marks<'a> {
    pub issues: &'a [Issue],
    pub run: Option<&'a Overlay>,
    pub selection: Option<&'a Selection>,
    /// A step's card that cannot take the edge being drawn.
    pub dimmed: &'a dyn Fn(&str) -> bool,
    pub now_ms: f64,
    pub offset_min: i64,
    /// The editor's canvas: open outputs and hovered or selected edges offer a "+".
    pub editing: bool,
    /// Touch-sized "+" buttons (`pointer-coarse`).
    pub phone: bool,
}

/// The "+" on an open output (`CardNodeView`): 18 px, 28 on a touch screen.
const PORT_PLUS: [f32; 2] = [18.0, 28.0];
/// The "+" on an edge (`PortEdgeView`): 20 px, 32 on a touch screen.
const EDGE_PLUS: [f32; 2] = [20.0, 32.0];
/// The port "+" sits this far right of the card: 5 px, then a 12 px stub.
const PLUS_REACH: f32 = 5.0 + 12.0;

/// The editor camera's view point over the canvas point `p`, where a menu opens.
fn view_point(s: &State, p: [f32; 2]) -> [f32; 2] {
    s.session.automations
        .editor
        .as_ref()
        .map_or(p, |e| e.flow.camera.to_view(p))
}

/// A round "+" (`Plus` 12) on a card fill with a field border: a ghost circle whose ink lights
/// under the pointer (`text-muted-foreground hover:text-foreground`). `icon-sm` is never wrapped
/// in a hit box, so the built element is exactly `size` square and the border lands on it.
fn plus(t: &Tokens, size: f32, label: String, key: String) -> El {
    let c = &t.colors;
    ui::Button::icon_only(glyph("Plus"), label, ui::ButtonSize::IconSm)
        .variant(ui::ButtonVariant::Ghost)
        .side(size)
        .round()
        .glyph(12.0)
        .fill(c.card)
        .rest_ink(c.muted_foreground)
        .build(t)
        .border(1.0, c.field_border)
        .key(key)
}

pub fn look(t: &Tokens) -> Look {
    let c = &t.colors;
    Look {
        background: c.background,
        handle: c.card,
        handle_border: c.muted_foreground,
        preview: c.primary,
        stub: c.field_border,
    }
}

/// The short detail a 192 px card has room for (`cardDetail`).
fn card_detail(spec: &NodeSpec) -> String {
    match spec {
        NodeSpec::Http { .. } => node_key_detail(spec),
        NodeSpec::Agent { agent_id, .. } => agent_id.clone(),
        NodeSpec::Transform { fields } => {
            if fields.len() == 1 {
                "1 field".to_owned()
            } else {
                format!("{} fields", fields.len())
            }
        }
        NodeSpec::Condition { op, right, .. } => {
            [op.as_str(), right.as_deref().unwrap_or_default()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        }
        NodeSpec::Fail { message } => message.clone(),
        NodeSpec::ForEach { max_iterations, .. } => format!("max {max_iterations}"),
        NodeSpec::Merge { mode } => match mode {
            model::automations::MergeMode::All => "every branch".to_owned(),
            model::automations::MergeMode::Any => "any branch".to_owned(),
        },
        NodeSpec::Wait { duration_ms } => format_duration(*duration_ms as f64),
        NodeSpec::Approval { timeout_ms, .. } => {
            format!("times out after {}", format_duration(*timeout_ms as f64))
        }
        NodeSpec::McpTool { server_id, .. } => server_id.clone(),
    }
}

fn slots(spec: &NodeSpec) -> Vec<(&'static str, String)> {
    match spec {
        NodeSpec::Agent { model, tools, .. } => vec![
            (
                "Model",
                model
                    .clone()
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| "Default".to_owned()),
            ),
            (
                "Tools",
                if tools.is_empty() {
                    "None".to_owned()
                } else {
                    tools
                        .iter()
                        .map(|t| {
                            serde_json::to_value(t)
                                .ok()
                                .and_then(|v| v.as_str().map(str::to_owned))
                                .unwrap_or_default()
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                },
            ),
        ],
        NodeSpec::McpTool {
            server_id, tool, ..
        } => vec![("Server", server_id.clone()), ("Tool", tool.clone())],
        _ => Vec::new(),
    }
}

/// Issues a card names in place of its detail (`CARD_PROBLEMS`).
fn problem(code: &str) -> Option<&'static str> {
    match code {
        "unknown_mcp_server" => Some("Server not configured"),
        "mcp_servers_without_other" => Some("MCP servers need MCP tools"),
        "unknown_mcp_tool" => Some("Tool not found"),
        "agent_subagents_unsupported" => Some("Sub-agents need Claude"),
        _ => None,
    }
}

pub fn cards_and_wires(
    s: &State,
    t: &'static Tokens,
    graph: &Graph,
    trigger: &Trigger,
    layout: &Layout,
    marks: &Marks,
) -> (Vec<Card>, Vec<Wire>) {
    let c = &t.colors;
    let places = place_nodes(graph, layout);
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut problems: HashMap<&str, &str> = HashMap::new();
    for issue in marks.issues {
        let id = issue.node_id.as_deref().unwrap_or(TRIGGER);
        *counts.entry(id).or_default() += 1;
        if let (Some(node), Some(p)) = (issue.node_id.as_deref(), problem(&issue.code)) {
            problems.entry(node).or_insert(p);
        }
    }
    let selected = |id: &str| marks.selection.is_some_and(|sel| sel.has_card(id));
    // Outputs with nothing behind them get a "+" while editing; `error` is optional.
    let open = |id: &str, port: Port| {
        marks.editing
            && port != Port::Error
            && !graph.edges.iter().any(|e| e.from == id && e.port == port)
    };
    let status = |id: &str| marks.run.and_then(|o| o.cards.get(id));
    let at = |id: &str| {
        places
            .get(id)
            .map_or([0.0, 0.0], |p| [p.x as f32, p.y as f32])
    };
    let size = PORT_PLUS[usize::from(marks.phone)];
    let ports = |id: &str, name: &str, kind| {
        let list = output_ports(kind);
        let card_at = at(id);
        list.iter()
            .enumerate()
            .map(|(i, port)| {
                let (color, _) = port_look(t, *port);
                let y = output_port_y(i, list.len()) as f32;
                let add = open(id, *port).then(|| {
                    let (from, port) = (id.to_owned(), *port);
                    let corner = [
                        card_at[0] + CARD_W + PLUS_REACH + size,
                        card_at[1] + y - size / 2.0,
                    ];
                    let phone = marks.phone;
                    let suffix = if port == Port::Out {
                        String::new()
                    } else {
                        format!(" ({})", port.as_str())
                    };
                    plus(
                        t,
                        size,
                        format!("Add a step after {name}{suffix}"),
                        format!("automation-add-after-{id}-{}", port.as_str()),
                    )
                    .on_press(move |s: &mut State| {
                        let anchor = view_point(s, corner);
                        s.automation_request_add_after(&from, port, anchor);
                        s.automation_add_on_phone(phone);
                    })
                });
                OutPort {
                    key: port.as_str().to_owned(),
                    y,
                    color,
                    add,
                    label: (*port == Port::Error).then(|| {
                        text("error")
                            .font(TEXT_XS)
                            .color(c.destructive)
                            .a11y_hidden()
                    }),
                }
            })
            .collect::<Vec<_>>()
    };

    let (icon, title, subtitle) = match marks.run {
        Some(run) if run.fired.by == RunTrigger::Manual => (
            glyph("Zap"),
            "Manual".to_owned(),
            "Started by hand".to_owned(),
        ),
        Some(run) => (
            glyph("Clock"),
            trigger_label(run.fired.by).to_owned(),
            format!(
                "Due {}",
                format_date_time(run.fired.at, marks.now_ms, marks.offset_min)
            ),
        ),
        None => {
            let manual = matches!(trigger, Trigger::Manual);
            (
                glyph(if manual { "Zap" } else { "Clock" }),
                if manual { "Manual" } else { "Schedule" }.to_owned(),
                format::trigger_summary(trigger, marks.now_ms, marks.offset_min),
            )
        }
    };
    let face = Face {
        icon,
        visual: None,
        title,
        subtitle,
        problem: false,
        issues: counts.get(TRIGGER).copied().unwrap_or(0),
        status: status(TRIGGER).map(|r| r.status),
        selected: selected(TRIGGER),
        loop_: None,
        slots: Vec::new(),
        dimmed: (marks.dimmed)(TRIGGER),
    };
    let mut cards = vec![Card {
        id: TRIGGER.to_owned(),
        at: at(TRIGGER),
        size: [CARD_W, CARD_H],
        body: card(t, face),
        input_y: None,
        outputs: ports(TRIGGER, "the trigger", None),
    }];
    for node in &graph.nodes {
        let kind = node.spec.kind();
        let issue = problems.get(node.id.as_str()).copied();
        let run = status(&node.id);
        let face = Face {
            icon: kind_icon(kind),
            visual: match &node.spec {
                model::automations::NodeSpec::Agent { agent_id, .. } => {
                    let data = crate::agent_icons::agent_ref_data(s, agent_id, None);
                    Some(crate::agent_icons::view(s, t, &data, 16.0))
                }
                _ => None,
            },
            title: node.label.clone(),
            subtitle: issue.map_or_else(
                || format!("{} · {}", kinds::label(kind), card_detail(&node.spec)),
                str::to_owned,
            ),
            problem: issue.is_some(),
            issues: counts.get(node.id.as_str()).copied().unwrap_or(0),
            status: run.map(|r| r.status),
            selected: selected(&node.id),
            loop_: run.and_then(|r| r.loop_),
            slots: slots(&node.spec),
            dimmed: (marks.dimmed)(&node.id),
        };
        let height = CARD_H
            + if has_slots(&node.spec) {
                ui::automations::SLOT_DEPTH
            } else {
                0.0
            };
        cards.push(Card {
            id: node.id.clone(),
            at: at(&node.id),
            size: [CARD_W, height.max(CARD_H)],
            body: card(t, face),
            input_y: Some(INPUT_PORT_Y as f32),
            outputs: ports(&node.id, &node.label, Some(kind)),
        });
    }

    let wires = drawable_edges(graph)
        .into_iter()
        .map(|edge| {
            let (mut color, dashed) = port_look(t, edge.port);
            let key = edge.key();
            let run = marks.run.and_then(|o| o.edges.get(&key)).copied();
            let mut width = 1.5;
            let mut dash = dashed.then_some([5.0, 4.0]);
            match run {
                Some(EdgeRun::Taken) => width = 2.25,
                Some(EdgeRun::Live) => {
                    color = c.primary;
                    width = 2.25;
                    dash = Some([6.0, 5.0]);
                }
                Some(EdgeRun::NotTaken) => color = color.alpha(0.3),
                None => {}
            }
            let labelled = matches!(edge.port, Port::True | Port::False | Port::Item);
            let label = labelled.then(|| {
                let (tone, _) = port_look(t, edge.port);
                rune::row().px(4.0).radius(4.0).fill(c.background).child(
                    text(edge.port.as_str())
                        .font(TEXT_XS)
                        .color(if run == Some(EdgeRun::NotTaken) {
                            tone.alpha(0.3)
                        } else {
                            tone
                        }),
                )
            });
            let edge_size = EDGE_PLUS[usize::from(marks.phone)];
            let phone = marks.phone;
            let split = key.clone();
            let insert: Option<Box<dyn FnOnce([f32; 2]) -> El>> = marks.editing.then(|| {
                Box::new(move |mid: [f32; 2]| {
                    ui::paint::shadows(
                        plus(
                            t,
                            edge_size,
                            "Insert a step here".to_owned(),
                            format!("automation-insert-{split}"),
                        ),
                        &t.shadows.elevation_xs,
                    )
                    .on_press(move |s: &mut State| {
                        let corner = [mid[0] + edge_size / 2.0, mid[1] - edge_size / 2.0];
                        let anchor = view_point(s, corner);
                        s.automation_request_insert(&split, mid, anchor);
                        s.automation_add_on_phone(phone);
                    })
                }) as Box<dyn FnOnce([f32; 2]) -> El>
            });
            Wire {
                insert,
                key,
                from: edge.from.clone(),
                port: edge.port.as_str().to_owned(),
                to: edge.to.clone(),
                color,
                width,
                dash,
                label,
            }
        })
        .collect();
    (cards, wires)
}
