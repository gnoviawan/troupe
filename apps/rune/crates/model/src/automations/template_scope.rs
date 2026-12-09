//! What a `{{ }}` hole may name (`template-scope.ts`). The dry run stays the authority.

use super::kinds;
use super::layout::step_order;
use super::types::{Graph, NodeSpec, Port};

/// One offer in the autocomplete list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The reference inside the braces, such as `nodes.fetch.output`.
    pub path: String,
    pub label: String,
    pub detail: String,
}

const SEGMENT: fn(char) -> bool = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';

fn segment_ok(part: &str) -> bool {
    !part.is_empty() && part.chars().all(SEGMENT)
}

/// Nodes with a path to `id` (`graph::ancestors`). The trigger is not a node.
pub fn ancestors(graph: &Graph, id: &str) -> Vec<String> {
    let ids: std::collections::BTreeSet<&str> = graph.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut parents: std::collections::BTreeMap<&str, Vec<&str>> =
        std::collections::BTreeMap::new();
    for edge in &graph.edges {
        if ids.contains(edge.from.as_str()) && ids.contains(edge.to.as_str()) {
            parents
                .entry(edge.to.as_str())
                .or_default()
                .push(edge.from.as_str());
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut queue = vec![id];
    while let Some(current) = queue.pop() {
        for parent in parents.get(current).into_iter().flatten() {
            if seen.insert(*parent) {
                queue.push(parent);
            }
        }
    }
    seen.into_iter().map(str::to_owned).collect()
}

fn loop_body(graph: &Graph, loop_id: &str) -> std::collections::BTreeSet<String> {
    let ids: std::collections::BTreeSet<&str> = graph.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut next: std::collections::BTreeMap<&str, Vec<&str>> = std::collections::BTreeMap::new();
    for edge in &graph.edges {
        if ids.contains(edge.from.as_str()) && ids.contains(edge.to.as_str()) {
            next.entry(edge.from.as_str())
                .or_default()
                .push(edge.to.as_str());
        }
    }
    let entries: Vec<&str> = graph
        .edges
        .iter()
        .filter(|edge| {
            edge.from == loop_id && edge.port == Port::Item && ids.contains(edge.to.as_str())
        })
        .map(|edge| edge.to.as_str())
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut queue = entries;
    while let Some(current) = queue.pop() {
        if !seen.insert(current.to_owned()) {
            continue;
        }
        for child in next.get(current).into_iter().flatten() {
            queue.push(child);
        }
    }
    seen
}

/// The references `id` may use, in run order.
pub fn scope(graph: &Graph, id: &str) -> Vec<Suggestion> {
    let before = ancestors(graph, id);
    let mut out = vec![
        Suggestion {
            path: "trigger.kind".into(),
            label: "Trigger".into(),
            detail: "manual, scheduled or catch_up".into(),
        },
        Suggestion {
            path: "trigger.scheduled_for".into(),
            label: "Trigger".into(),
            detail: "when the run was due (ms)".into(),
        },
    ];
    for node in step_order(graph) {
        if node.id == id {
            continue;
        }
        let kind = kinds::label(node.spec.kind());
        if matches!(node.spec, NodeSpec::ForEach { .. }) && loop_body(graph, &node.id).contains(id)
        {
            out.push(Suggestion {
                path: format!("nodes.{}.item", node.id),
                label: node.label.clone(),
                detail: "the current item".into(),
            });
            out.push(Suggestion {
                path: format!("nodes.{}.index", node.id),
                label: node.label.clone(),
                detail: "the current index, from 0".into(),
            });
            continue;
        }
        if !before.iter().any(|name| name == &node.id) {
            continue;
        }
        out.push(Suggestion {
            path: format!("nodes.{}.output", node.id),
            label: node.label.clone(),
            detail: kind.to_owned(),
        });
        if let NodeSpec::Agent { output_schema, .. } = &node.spec
            && output_schema.get("type").and_then(|t| t.as_str()) == Some("object")
            && let Some(props) = output_schema.get("properties").and_then(|p| p.as_object())
        {
            for field in props.keys().filter(|name| segment_ok(name)) {
                out.push(Suggestion {
                    path: format!("nodes.{}.output.{field}", node.id),
                    label: node.label.clone(),
                    detail: format!("{kind} · {field}"),
                });
            }
        }
    }
    out
}

/// An unclosed `{{` before the caret.
pub fn open_hole(text: &str, caret: usize) -> Option<(usize, String)> {
    let caret = caret.min(text.len());
    let head = &text[..caret];
    let start = head.rfind("{{")?;
    let query = head[start + 2..].trim_start();
    query
        .chars()
        .all(|c| SEGMENT(c) || c == '.')
        .then(|| (start, query.to_owned()))
}

/// `text` with the hole at `start` filled by `path`.
pub fn fill_hole(text: &str, caret: usize, start: usize, path: &str) -> (String, usize) {
    let caret = caret.min(text.len());
    let rest = &text[caret..];
    let closing = rest
        .find("}}")
        .filter(|at| {
            rest[..*at]
                .chars()
                .all(|c| SEGMENT(c) || c == '.' || c.is_whitespace())
        })
        .map(|at| at + 2)
        .unwrap_or(0);
    let inserted = format!("{{{{ {path} }}}}");
    let mut next = String::new();
    next.push_str(&text[..start]);
    next.push_str(&inserted);
    next.push_str(&text[caret + closing..]);
    (next, start + inserted.len())
}

pub fn match_suggestions<'a>(scope: &'a [Suggestion], query: &str) -> Vec<&'a Suggestion> {
    let query = query.to_lowercase();
    scope
        .iter()
        .filter(|item| {
            item.path.to_lowercase().contains(&query) || item.label.to_lowercase().contains(&query)
        })
        .collect()
}

#[cfg(test)]
#[path = "template_scope_tests.rs"]
mod tests;
