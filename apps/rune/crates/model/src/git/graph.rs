//! `lib/git-graph-layout.ts` (`computeGraphLayout`): lanes and parent edges for a
//! newest-first commit list, which the Git History tab draws as its lane graph, plus the
//! geometry of `history/lane-graph.tsx` that turns them into points.
//!
//! One pass, newest to oldest. Each active lane holds the hash it waits to draw next, or
//! nothing when free. A commit takes the first lane waiting for it (a tip takes the first
//! free lane, or a new one), then hands that lane to its first parent; further parents (a
//! merge) reuse a lane already waiting for them or claim a free one. A parent outside the
//! window never draws, so its lane is released once every parent of the commit is placed.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

/// One edge from a commit down to the lane a parent is drawn in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub parent_hash: String,
    pub to_lane: usize,
}

/// A commit placed on the graph: its row (its index in the input) and lane.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRow {
    pub hash: String,
    pub row: usize,
    pub lane: usize,
    pub parent_edges: Vec<GraphEdge>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphLayout {
    pub rows: Vec<GraphRow>,
    /// Lanes used; drives the graph column's width.
    pub lane_count: usize,
}

fn index_of(active: &[Option<&str>], hash: &str) -> Option<usize> {
    active.iter().position(|slot| *slot == Some(hash))
}

fn widen(lane: usize, max: &mut Option<usize>) {
    *max = Some(max.map_or(lane, |m| m.max(lane)));
}

fn first_free_lane(active: &mut Vec<Option<&str>>) -> usize {
    if let Some(index) = active.iter().position(Option::is_none) {
        return index;
    }
    active.push(None);
    active.len() - 1
}

/// `computeGraphLayout` over `(hash, parents)` pairs, newest first.
#[must_use]
pub fn compute_layout<'a>(commits: &[(&'a str, &'a [String])]) -> GraphLayout {
    let mut active: Vec<Option<&'a str>> = Vec::new();
    let known: HashSet<&str> = commits.iter().map(|(hash, _)| *hash).collect();
    let mut rows = Vec::with_capacity(commits.len());
    let mut max_lane: Option<usize> = None;

    for (row, (hash, parents)) in commits.iter().enumerate() {
        let lane = match index_of(&active, hash) {
            // A tip: no child in view reserved a lane.
            None => first_free_lane(&mut active),
            Some(lane) => {
                // Two children waiting for the same parent collapse into one node.
                for slot in active.iter_mut().filter(|slot| **slot == Some(*hash)) {
                    *slot = None;
                }
                lane
            }
        };
        let mut edges = Vec::with_capacity(parents.len());
        let mut release = Vec::new();
        for (index, parent) in parents.iter().enumerate() {
            let parent_lane = if let Some(existing) = index_of(&active, parent) {
                existing
            } else if index == 0 {
                active[lane] = Some(parent.as_str());
                lane
            } else {
                let free = first_free_lane(&mut active);
                active[free] = Some(parent.as_str());
                free
            };
            edges.push(GraphEdge { parent_hash: parent.clone(), to_lane: parent_lane });
            widen(parent_lane, &mut max_lane);
            if !known.contains(parent.as_str()) {
                release.push(parent_lane);
            }
        }
        for lane in release {
            active[lane] = None;
        }
        if parents.is_empty() {
            active[lane] = None;
        }
        rows.push(GraphRow { hash: (*hash).to_owned(), row, lane, parent_edges: edges });
        widen(lane, &mut max_lane);
    }
    GraphLayout { rows, lane_count: max_lane.map_or(0, |m| m + 1) }
}

/// `GraphGeometry`: one pitch feeds the rows and the graph, so they never drift apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub row_height: f32,
    pub lane_width: f32,
    pub padding: f32,
    pub node_radius: f32,
}

/// `DESKTOP_GRAPH_GEOMETRY`: the Git History tab's table rows.
pub const DESKTOP_GEOMETRY: Geometry = Geometry { row_height: 36.0, lane_width: 16.0, padding: 12.0, node_radius: 4.0 };
/// `MOBILE_GRAPH_GEOMETRY`: two-line rows at the 44 px touch floor, narrower lanes.
pub const MOBILE_GEOMETRY: Geometry = Geometry { row_height: 44.0, lane_width: 12.0, padding: 8.0, node_radius: 4.0 };

impl Geometry {
    #[must_use]
    pub fn lane_x(&self, lane: usize) -> f32 {
        self.padding + lane as f32 * self.lane_width
    }

    #[must_use]
    pub fn row_y(&self, row: usize) -> f32 {
        row as f32 * self.row_height + self.row_height / 2.0
    }

    /// `graphColumnWidth`.
    #[must_use]
    pub fn column_width(&self, lane_count: usize) -> f32 {
        self.padding * 2.0 + lane_count.max(1) as f32 * self.lane_width
    }

    /// `graphColumnHeight`.
    #[must_use]
    pub fn column_height(&self, layout: &GraphLayout) -> f32 {
        layout.rows.len().max(1) as f32 * self.row_height
    }
}

/// One drawn edge: a straight segment in one lane, or a bend between two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub from: [f32; 2],
    pub to: [f32; 2],
    /// The lane whose color the edge takes: its own when straight, the parent's on a bend.
    pub color_lane: usize,
}

impl Segment {
    #[must_use]
    pub fn straight(&self) -> bool {
        self.from[0] == self.to[0]
    }

    /// The bend's control points (`C x1 mid, x2 mid`).
    #[must_use]
    pub fn controls(&self) -> ([f32; 2], [f32; 2]) {
        let mid = (self.from[1] + self.to[1]) / 2.0;
        ([self.from[0], mid], [self.to[0], mid])
    }
}

/// The `LaneGraph` paths: every parent edge, run to the bottom edge when the parent lies
/// outside the window.
#[must_use]
pub fn segments(layout: &GraphLayout, geometry: &Geometry) -> Vec<Segment> {
    let row_of: HashMap<&str, usize> = layout.rows.iter().map(|r| (r.hash.as_str(), r.row)).collect();
    let height = geometry.column_height(layout);
    let mut out = Vec::new();
    for row in &layout.rows {
        let from = [geometry.lane_x(row.lane), geometry.row_y(row.row)];
        for edge in &row.parent_edges {
            let x = geometry.lane_x(edge.to_lane);
            let y = row_of.get(edge.parent_hash.as_str()).map_or(height, |r| geometry.row_y(*r));
            let color_lane = if from[0] == x { row.lane } else { edge.to_lane };
            out.push(Segment { from, to: [x, y], color_lane });
        }
    }
    out
}

#[cfg(test)]
#[path = "graph_tests.rs"]
mod tests;
