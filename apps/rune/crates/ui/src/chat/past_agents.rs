//! The subagents of past turns in the transcript. The agents tray lists the current turn's
//! subagents and the older ones that still run; once it drops a turn's, one line folded into that
//! turn ("Ran 3 agents") keeps them within reach: each row opens the subagent's detail.
//!
//! - The line takes the place of the turn's group of dispatches and is the tool groups' own line
//!   (`rows::fold`).
//! - A subagent shows in one place only: not here while the tray lists it, nor when a sub-agent
//!   update in the chat already opens it.
//! - Neither the detail nor any other row reaches a subagent another one started, so those are
//!   rows too, one level in, and count in the line.

use std::collections::{HashMap, HashSet};

use model::acp;
use model::acp::types::Object;
use rune::{El, row, text};

use super::agents_tray::{self, Nest, TrayRow, nest};
use super::agents_tray_parts::{ROW_HOVER, ROW_PRESS, glyph, named, nest_words};
use super::agents_tray_view::status_word;
use super::rows::{Fold, fold, is_dispatch};
use super::subagents::{ParentTurn, Status, duration_ms, now_ms, parent_id, status, title, tool_id};
use super::subagent_update::opens;
use super::tool_results::subagent_dispatch_id;
use super::{Ctx, background, tool_call};
use crate::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS, TEXT_XS_MEDIUM};

/// How far one level of nesting steps in.
const INDENT: f32 = 16.0;

/// The subagents only the transcript can open, as indices into the session's tool calls: under
/// each dispatch the chat itself made, that one and all those started below it.
#[derive(Debug, Default)]
pub(crate) struct Past(HashMap<usize, Vec<usize>>);

impl Past {
    pub(super) fn of(state: &acp::State, session: &str) -> Past {
        let tools = state.tool_calls.get(session).map_or(&[][..], Vec::as_slice);
        let mut out = Past::default();
        if !(0..tools.len()).any(|n| is_dispatch(tools, n)) {
            return out;
        }
        let messages = state.messages.get(session).map_or(&[][..], Vec::as_slice);
        let updates = messages.iter().filter_map(|m| acp::subagent_update::parse(&m.blocks)).flat_map(|u| u.items);
        let elsewhere: HashSet<String> =
            agents_tray::tray(state, session).rows.iter().map(|r| tool_id(r.tool)).chain(updates.map(|item| subagent_dispatch_id(&item.run_id))).collect();
        let ids: HashMap<String, usize> = tools.iter().enumerate().map(|(n, t)| (tool_id(t), n)).collect();
        let up = |n: &usize| parent_id(&tools[*n]).and_then(|id| ids.get(id)).copied();
        for n in (0..tools.len()).filter(|n| is_dispatch(tools, *n) && !elsewhere.contains(&tool_id(&tools[*n]))) {
            // Calls that name each other as parents have no top.
            if let Some(top) = std::iter::successors(Some(n), up).take(tools.len()).find(|n| up(n).is_none()) {
                out.0.entry(top).or_default().push(n);
            }
        }
        out
    }

    /// Whether the group of the dispatches `calls` has a row here.
    pub(super) fn lists(&self, calls: &[usize]) -> bool {
        calls.iter().any(|n| self.0.contains_key(n))
    }

    fn rows<'a>(&self, tools: &'a [Object], calls: &[usize], parent: ParentTurn, agent_live: bool) -> Vec<TrayRow<'a>> {
        let listed = calls.iter().filter_map(|n| self.0.get(n)).flatten().filter_map(|n| tools.get(*n));
        nest(listed.map(|tool| TrayRow { tool, parent, status: status(tool, parent, agent_live), nest: Nest::default() }).collect())
    }
}

/// The line of the group of dispatches `calls`, whose first is `id`, in a turn that stands at
/// `parent`.
pub(super) fn group<S: 'static>(ctx: &Ctx<S>, s: &S, id: &str, calls: &[usize], parent: ParentTurn) -> El {
    let c = &ctx.t.colors;
    let agent_live = (ctx.lenses.acp)(s).session_agent_live(&ctx.session);
    let agents = ctx.past(s).rows(ctx.tools(s), calls, parent, agent_live);
    let tools: Vec<&Object> = agents.iter().map(|r| r.tool).collect();
    let (label, added, removed) = tool_call::summarize(&tools, 0, |_| false).unwrap_or_default();
    let failed = agents.iter().any(|r| r.status == Status::Failed);
    let key = &format!("agents-{id}");
    let line = Fold {
        key,
        label,
        ink: if failed { c.destructive } else { c.muted_foreground },
        open: (ctx.lenses.reader)(s).is_tool_open(key),
        live: false,
        stat: (added, removed),
        touch: ctx.phone,
    };
    fold(ctx, line, || {
        let runs: Vec<String> = agents.iter().map(|r| tool_id(r.tool)).collect();
        agents.iter().map(|agent| agent_row(ctx, s, agent, &runs)).collect()
    })
}

/// One subagent: its agent's glyph, its title, "Failed" or "Stopped", and its elapsed time.
fn agent_row<S: 'static>(ctx: &Ctx<S>, s: &S, agent: &TrayRow<'_>, runs: &[String]) -> El {
    let t = ctx.t;
    let c = &t.colors;
    let (id, name) = (tool_id(agent.tool), title(agent.tool));
    let (height, font, strong) = if ctx.phone { (44.0, TEXT_TOUCH, TEXT_TOUCH_MEDIUM) } else { (28.0, TEXT_XS, TEXT_XS_MEDIUM) };
    let key = format!("past-agent-{id}");
    let mut line = row()
        .key(key.clone())
        .role("button")
        .label(named(&name, agent.status, false, false))
        .append_control_description(nest_words(&agent.nest))
        .focusable(true)
        .press_on_return()
        .w_full()
        .min_w(0.0)
        .min_h(height)
        .pl(4.0 + INDENT * agent.nest.depth as f32)
        .pr(4.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .hover(c.foreground.alpha(ROW_HOVER))
        .press(c.foreground.alpha(ROW_PRESS))
        .child(glyph(t, s, &ctx.session, agent.tool, ctx.lenses, 14.0).a11y_hidden())
        .child(text(name).font(strong).color(c.foreground).single_line().truncate().min_w(0.0).grow(1.0));
    if let Some((word, ink)) = status_word(t, agent.status, false, false) {
        line = line.child(text(word).font(strong).color(ink).single_line());
    }
    if let Some(ms) = duration_ms(agent.tool, agent.status, now_ms()) {
        line = line.child(text(background::elapsed(ms)).key(format!("{key}-elapsed")).font(font).color(c.muted_foreground).single_line().min_w(28.0).align(rune::Align::End));
    }
    opens(ctx, line, id, runs, key)
}
