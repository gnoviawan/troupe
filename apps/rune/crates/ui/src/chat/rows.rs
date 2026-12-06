//! One transcript row: the user's message, a turn's activity disclosure, or a visible reply.

use rune::{El, col, el, icon, row, text};
use theme::icons as i;

use std::rc::Rc;

use super::timeline::{Activity, Item, Row, RowKind, message_text, tool_id};
use super::{Ctx, tool_call, turn};
use crate::markdown::{self, LinkChipView, classify};
use crate::type_::sans;
use crate::{BubbleAlign, BubbleLink, BubbleVariant, IconActionButton, IconActionSize};

fn scan_message<S>(ctx: &Ctx<S>, message: &model::acp::types::ChatMessage) {
    if let Some(scan) = &ctx.hooks.link_scan {
        scan(&ctx.session, message, false);
    }
}

pub(super) fn build<S: 'static>(ctx: &Ctx<S>, s: &S, r: &Row, n: usize) -> El {
    let messages = ctx.messages(s);
    let last = n + 1 == ctx.rows.len();
    let body = match &r.kind {
        RowKind::User(i) => messages.get(*i).map(|m| {
            scan_message(ctx, m);
            user(ctx, &message_text(m), last)
        }),
        RowKind::Reply { index, tail } => messages.get(*index).map(|m| {
            scan_message(ctx, m);
            let streaming = m.streaming && last;
            let retry = (ctx.lenses.can_retry)(s, &ctx.session);
            reply(ctx, &m.id, &message_text(m), streaming, *tail && !m.streaming, last, retry)
        }),
        RowKind::Activity(a) => Some(activity(ctx, s, &r.key, a)),
        RowKind::Switch(i) => ctx.switches(s).get(*i).map(|record| super::switch::separator(ctx, s, &r.key, record)),
        RowKind::Worktree => (ctx.lenses.worktree_card)(s, ctx.t, &ctx.session),
    };
    // Rows pad inside rather than gap: virtual rows measure each row's own box.
    let out = col().w_full().child(body.unwrap_or_else(el));
    let Some((flashed, color)) = (ctx.lenses.note_flash)(s, &ctx.session) else { return out };
    if flashed != r.key {
        return out;
    }
    let c = &ctx.t.colors;
    let ink = match color {
        model::notes::NoteColor::Amber => c.project_yellow,
        model::notes::NoteColor::Violet => c.project_purple,
        model::notes::NoteColor::Blue => c.project_blue,
        model::notes::NoteColor::Emerald => c.project_green,
        model::notes::NoteColor::Neutral => c.muted_foreground,
    };
    out.radius(6.0).fill(ink.alpha(0.10)).border_sides([0.0, 0.0, 0.0, 2.0], ink)
}

/// `formatTurnDuration`.
pub fn duration(ms: f64) -> String {
    let total = ((ms / 1000.0).round() as u64).max(1);
    let (h, m, s) = (total / 3600, total % 3600 / 60, total % 60);
    if h > 0 {
        format!("{h}h {m}m {s}s")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

/// What a message row's second action does.
enum Second {
    /// The user's message: Edit loads this text into the composer.
    Edit(String),
    /// A reply's tail: Retry sends the last user turn again.
    Retry,
    None,
}

/// `MessageActions`: Copy, then Edit (the user's) or Retry (a reply) when the chat offers it.
/// Hover reveals the row unless it is pinned (the last message).
fn actions<S: 'static>(ctx: &Ctx<S>, text: String, second: Second, pinned: bool) -> El {
    let t = ctx.t;
    let user = matches!(second, Second::Edit(_));
    let mut buttons = vec![
        IconActionButton::new(&i::COPY, "Copy")
            .size(IconActionSize::Sm)
            .build(t)
            .on_press_tx(markdown::copies::<S>(text)),
    ];
    let (lenses, session) = (ctx.lenses, ctx.session.clone());
    match second {
        Second::Edit(typed) => buttons.push(
            IconActionButton::new(&i::EDIT, "Edit")
                .size(IconActionSize::Sm)
                .build(t)
                .on_press_tx(move |s: &mut S, tx: &mut rune::Tx| (lenses.edit_message)(s, &session, typed.clone(), tx)),
        ),
        Second::Retry => buttons.push(
            IconActionButton::new(&i::ROTATE_CCW, "Retry")
                .size(IconActionSize::Sm)
                .build(t)
                .on_press(move |s: &mut S| (lenses.retry)(s, &session)),
        ),
        Second::None => {}
    }
    let mut bar = row().gap(10.0).items_center().children(buttons);
    if user {
        bar = bar.justify_end().mr(-4.0);
    } else {
        bar = bar.ml(-4.0);
    }
    if pinned { bar } else { bar.group_opacity(0.0, 1.0) }
}

/// The user's turn: a tinted bubble at the end of the row, `max-w-[85%]`, with its actions.
fn user<S: 'static>(ctx: &Ctx<S>, words: &str, last: bool) -> El {
    // Edit keeps the raw token text, so the composer re-seeds with its chips inline.
    let edit = if words.is_empty() { Second::None } else { Second::Edit(words.to_owned()) };
    let (shown, spans, links) = user_inline(ctx.t, words, &ctx.hooks);
    let bubble = crate::Bubble::new(shown).spans(spans).links(links).variant(BubbleVariant::Tinted).align(BubbleAlign::End).selectable(true);
    let on_link = ctx.hooks.on_link.clone();
    let bubble = bubble.build_with_links(ctx.t, move |s: &mut S, url: &str, tx: &mut rune::Tx| {
        if tx.button() != rune::PointerButton::Middle {
            on_link(s, classify(url), tx);
        }
    });
    col()
        .w_full()
        .py(8.0)
        .items_end()
        .hover_group()
        .child(col().w_frac(0.85).items_end().gap(4.0).child(bubble).child(actions(ctx, crate::composer::wire::copy_text(words), edit, last)))
}


/// React caps the chip label at about 48 columns; keep the same compact bubble.
fn chip_label(label: &str) -> String {
    const MAX: usize = 48;
    if label.chars().count() <= MAX {
        return label.to_owned();
    }
    let mut short: String = label.chars().take(MAX - 1).collect();
    short.push('…');
    short
}

/// A sent message's composer tokens and bare URLs as their chips (`UserMessageText`).
fn user_inline<S>(t: &theme::Tokens, display: &str, hooks: &crate::markdown::Hooks<S>) -> (String, Vec<rune::Span>, Vec<BubbleLink>) {
    let mut out = String::new();
    let mut spans = Vec::new();
    let mut links = Vec::new();
    for part in crate::composer::parse_display(display).parts {
        match part {
            crate::composer::Part::Pill(pill) => {
                let start = out.len();
                out.push_str(&pill.label());
                let ink = if matches!(pill, crate::composer::Pill::Skill { .. }) { t.colors.primary } else { t.colors.foreground };
                spans.push(rune::Span::new(start, out.len()).bg(t.colors.muted, 3.0).color(ink).weight(500.0));
            }
            crate::composer::Part::Text(text) => {
                for segment in model::link_previews::split_links(&text) {
                    match segment {
                        model::link_previews::LinkSegment::Text(text) => out.push_str(&text),
                        model::link_previews::LinkSegment::Link(url) => {
                            let chip = hooks.link_chips.as_ref().and_then(|chips| chips(&url, true));
                            if let Some(LinkChipView { label, icon }) = chip {
                                let label = chip_label(&label);
                                let start = out.len();
                                out.push_str(&label);
                                spans.push(rune::Span::new(start, out.len()).color(t.colors.primary).underline(t.colors.primary).weight(500.0));
                                links.push(BubbleLink { range: start..out.len(), url, icon });
                            } else {
                                out.push_str(&url);
                            }
                        }
                    }
                }
            }
        }
    }
    (out, spans, links)
}

/// A visible reply: its prose in a ghost bubble, then the turn's actions on its tail, shown
/// at rest only on the last row.
fn reply<S: 'static>(ctx: &Ctx<S>, id: &str, words: &str, streaming: bool, tail: bool, pinned: bool, retry: bool) -> El {
    let prose = markdown::prose(ctx.t, &format!("md-{id}"), words, streaming, &ctx.hooks);
    let mut content = col().w_full().min_w(0.0).gap(4.0).child(prose);
    if tail {
        let second = if retry { Second::Retry } else { Second::None };
        content = content.child(actions(ctx, words.to_owned(), second, pinned));
    }
    col().w_full().py(8.0).hover_group().child(content)
}

/// `TurnActivity`: the chevron and "Worked for 12s" (or "Working…", or the live compaction or
/// retry line), and when open, the turn's steps: thought groups and tool call cards, narration
/// as prose. The reader can fold it while it runs; a press glides it open or shut.
fn activity<S: 'static>(ctx: &Ctx<S>, s: &S, key: &str, a: &Activity) -> El {
    let t = ctx.t;
    let c = &t.colors;
    let reader = (ctx.lenses.reader)(s);
    let open = reader.is_open(key, a);
    let still = crate::base::shimmer_text::reduced_motion();
    let status_line = a
        .active
        .then(|| (ctx.lenses.acp)(s).sessions.get(&ctx.session).and_then(|session| session.opencode_notice.as_ref()))
        .flatten()
        .and_then(model::acp::types::OpencodeNotice::status_line);
    let label = match status_line {
        Some(line) => line,
        None if a.active => "Working…".to_owned(),
        None => a.duration_ms.map_or_else(|| "Worked".to_owned(), |ms| format!("Worked for {}", duration(ms))),
    };
    let ink = if a.attention && !a.active { c.destructive } else { c.muted_foreground };
    let mut header = row()
        .key(format!("activity-toggle-{key}"))
        .role("button")
        .label(label.clone())
        .w_full()
        .min_h(28.0)
        .gap(6.0)
        .items_center()
        .child(turn::chevron(open, 13.0, ink).key(format!("activity-chevron-{key}")))
        .child(super::thought::thinking_status(t, &label, a.active, sans(12.0, 500.0, 16.0), ink));
    let tools = ctx.tools(s);
    let calls: Vec<&model::acp::types::Object> = a.items.iter().filter_map(|i| if let Item::Tool(n) = i { tools.get(*n) } else { None }).collect();
    if let Some((_, added, removed)) = tool_call::summarize(&calls, 0).filter(|(_, a, r)| a + r > 0) {
        header = header.child(super::diff::stat(t, added, removed, false, sans(crate::type_::MICRO, 400.0, 18.0)));
    }
    if a.attention && !a.active {
        header = header.child(text("· needs attention").font(sans(12.0, 400.0, 16.0)).color(ink));
    }
    let (reader_mut, row_key, toggled) = (ctx.lenses.reader_mut, key.to_owned(), a.clone());
    let header = header.on_press_tx(move |s: &mut S, tx: &mut rune::Tx| {
        reader_mut(s).toggle(&row_key, &toggled);
        turn::glide(tx, crate::base::shimmer_text::reduced_motion());
    });
    let units = units(&a.items, |n| is_dispatch(tools, n));
    // Counted folded too, so steps that arrived while folded don't rise in when it opens.
    let seen = reader.note_steps(key, units.len());
    let mut frame = col().w_full().my(4.0).min_w(0.0).child(header);
    if open {
        let body = col()
            .key(format!("activity-body-{key}"))
            .w_full()
            .min_w(0.0)
            .pl(16.0)
            .pb(4.0)
            .gap(4.0)
            .transition(body_transition(still))
            .children(steps(ctx, s, key, a, units, seen, still));
        frame = frame.child(body);
    } else {
        // Subagents stay in the transcript when the turn folds: its groups, in launch order,
        // under its header.
        let groups: Vec<El> = layout(&a.items, |n| is_dispatch(tools, n))
            .into_iter()
            .filter_map(|slot| match slot {
                Slot::Group(group) => Some(subagent_group(ctx, s, a, &group)),
                _ => None,
            })
            .collect();
        if !groups.is_empty() {
            frame = frame.child(col().key(format!("turn-subagents-{key}")).w_full().min_w(0.0).pl(16.0).children(groups));
        }
    }
    frame
}

/// A folding body's presence (`CollapseExpandMotion motion="chat"`): no fade, its slot closing
/// as it leaves while the row's height moves on the press's 250 ms tween; none when `still`.
fn body_transition(still: bool) -> rune::Transition {
    if still {
        return rune::Transition::none();
    }
    let spring = rune::Spring::new(turn::FOLD_SECS, 0.0);
    rune::Transition::identity().hold_layout().springs(rune::SpringPair::new(spring, spring))
}

/// One place in a turn's steps (`layoutTurnSteps`).
#[derive(Debug, PartialEq)]
pub(super) enum Slot<'a> {
    /// A run of tool calls and thoughts, as one `WorkRunGroup`.
    Run(Vec<&'a Item>),
    /// Subagent dispatches launched between two narration messages, as one `SubagentGroup`.
    Group(Vec<usize>),
    /// Narration.
    Step(&'a Item),
}

pub(super) fn is_dispatch(tools: &[model::acp::types::Object], n: usize) -> bool {
    tools.get(n).is_some_and(|t| t.get("subagent").is_some_and(|v| !v.is_null()))
}

/// `layoutTurnSteps`: each contiguous run of thoughts and tool calls is one slot, so narration
/// between two runs keeps its seat. Subagents launched between two narration messages sit
/// outside the runs as one group at the first one's place; a tool call between them does not
/// split the group. `dispatch(n)` says whether tool `n` carries a subagent record.
pub(super) fn layout(items: &[Item], dispatch: impl Fn(usize) -> bool) -> Vec<Slot<'_>> {
    let mut out: Vec<Slot> = Vec::new();
    let (mut run, mut group): (Option<usize>, Option<usize>) = (None, None);
    for item in items {
        match item {
            Item::Tool(n) if dispatch(*n) => match group {
                Some(g) => {
                    if let Slot::Group(calls) = &mut out[g] {
                        calls.push(*n);
                    }
                }
                None => {
                    run = None;
                    group = Some(out.len());
                    out.push(Slot::Group(vec![*n]));
                }
            },
            Item::Tool(_) | Item::Thoughts(_) => match run {
                Some(r) => {
                    if let Slot::Run(members) = &mut out[r] {
                        members.push(item);
                    }
                }
                None => {
                    run = Some(out.len());
                    out.push(Slot::Run(vec![item]));
                }
            },
            Item::Message(_) | Item::Switch(_) => {
                (run, group) = (None, None);
                if matches!(item, Item::Message(_)) {
                    out.push(Slot::Step(item));
                }
            }
        }
    }
    out
}

fn subagent_group<S: 'static>(ctx: &Ctx<S>, s: &S, a: &Activity, calls: &[usize]) -> El {
    let tools = ctx.tools(s);
    let group: Vec<&model::acp::types::Object> = calls.iter().filter_map(|n| tools.get(*n)).collect();
    super::subagents::group(ctx.t, s, &ctx.session, &group, a.parent_turn, ctx.lenses)
}

/// The turn's steps as `TurnSteps` counts them: `layout`'s slots, with a run of thoughts alone
/// (which draws bare) split into its thoughts.
pub(super) fn units(items: &[Item], dispatch: impl Fn(usize) -> bool) -> Vec<Slot<'_>> {
    let mut out = Vec::new();
    for slot in layout(items, dispatch) {
        match slot {
            Slot::Run(members) if !members.iter().any(|m| matches!(m, Item::Tool(_))) => {
                out.extend(members.into_iter().map(|m| Slot::Run(vec![m])));
            }
            slot => out.push(slot),
        }
    }
    out
}

/// How many of `count` steps the window hides, showing the newest `limit`.
pub(super) fn hidden_steps(count: usize, limit: usize) -> usize {
    count.saturating_sub(limit)
}

/// The turn's steps (`TurnSteps`), in `layout`'s order: the newest `step_limit` of them under
/// "Show N earlier steps". Thoughts and subagent groups new since the last draw rise in
/// (`RowReveal`), in arrival order from `seen`.
fn steps<S: 'static>(ctx: &Ctx<S>, s: &S, key: &str, a: &Activity, units: Vec<Slot<'_>>, seen: usize, still: bool) -> Vec<El> {
    let last = a.items.last();
    let hidden = hidden_steps(units.len(), (ctx.lenses.reader)(s).step_limit(key));
    let mut out = Vec::with_capacity(units.len() - hidden + 1);
    if hidden > 0 {
        out.push(show_earlier(ctx, key, hidden));
    }
    for (n, slot) in units.into_iter().enumerate().skip(hidden) {
        let reveal = |id: &str, body: El| {
            let (transition, delay) = turn::row_reveal(n.saturating_sub(seen), still);
            el().key(format!("step-{key}-{id}")).w_full().min_w(0.0).transition(transition).enter_delay(delay).child(body)
        };
        out.push(match slot {
            Slot::Run(items) => {
                let live = a.active && items.last().copied() == last;
                match items.as_slice() {
                    [Item::Thoughts(run)] => {
                        let id = ctx.messages(s).get(run[0]).map_or_else(String::new, |m| m.id.clone());
                        reveal(&id, work_run(ctx, s, &items, live))
                    }
                    _ => work_run(ctx, s, &items, live),
                }
            }
            Slot::Group(calls) => {
                let id = ctx.tools(s).get(calls[0]).map_or("", tool_id).to_owned();
                reveal(&id, subagent_group(ctx, s, a, &calls))
            }
            Slot::Step(item) => step(ctx, s, item, a.active, false),
        });
    }
    out
}

/// `TurnSteps`' "Show N earlier steps" button: 50 more show.
fn show_earlier<S: 'static>(ctx: &Ctx<S>, key: &str, hidden: usize) -> El {
    let c = &ctx.t.colors;
    let label = turn::show_earlier_label(hidden);
    let (reader, turn_key) = (ctx.lenses.reader_mut, key.to_owned());
    row()
        .key(format!("activity-earlier-{key}"))
        .role("button")
        .label(label.clone())
        .w_full()
        .min_h(28.0)
        .items_center()
        .focusable(true)
        .hover_group()
        .child(text(label).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).group_color(c.foreground).single_line())
        .on_press(move |s: &mut S| reader(s).show_earlier(&turn_key))
}

/// `WorkRunGroup`: the run's rollup ("Read 1 file, ran 2 commands" and `+N −M`), red when a
/// call failed, folded until pressed. A run of thoughts alone draws them bare.
fn work_run<S: 'static>(ctx: &Ctx<S>, s: &S, items: &[&Item], live: bool) -> El {
    let t = ctx.t;
    let c = &t.colors;
    let tools = ctx.tools(s);
    let calls: Vec<&model::acp::types::Object> = items.iter().filter_map(|i| if let Item::Tool(n) = i { tools.get(*n) } else { None }).collect();
    let thoughts = items.len() - calls.len();
    let Some((label, added, removed)) = tool_call::summarize(&calls, thoughts).filter(|_| !calls.is_empty()) else {
        return col().w_full().children(steps_of(ctx, s, items, live));
    };
    let failed = calls.iter().any(|t| t.get("status").and_then(serde_json::Value::as_str) == Some("failed"));
    let key = format!("run-{}", calls.first().map_or("", |t| tool_id(t)));
    let open = (ctx.lenses.reader)(s).is_tool_open(&key);
    let ink = if failed { c.destructive } else { c.muted_foreground };
    let font = sans(12.0, 400.0, 16.0);
    let mut trigger = row()
        .key(format!("{key}-toggle"))
        .role("button")
        .label(label.clone())
        .w_full()
        .min_h(28.0)
        .gap(6.0)
        .items_center()
        .focusable(true)
        .child(turn::chevron(open, 13.0, ink).key(format!("{key}-chevron")))
        .child(if live { crate::shimmer_text(t, label, font, false).min_w(0.0) } else { text(label).font(font).color(ink).single_line().truncate().min_w(0.0) });
    if added > 0 || removed > 0 {
        trigger = trigger.child(super::diff::stat(t, added, removed, false, sans(crate::type_::MICRO, 400.0, 18.0)));
    }
    let (reader, toggled) = (ctx.lenses.reader_mut, key.clone());
    let trigger = trigger.on_press_tx(move |s: &mut S, tx: &mut rune::Tx| {
        reader(s).toggle_tool(&toggled);
        turn::glide(tx, crate::base::shimmer_text::reduced_motion());
    });
    // Counted folded too, so members that arrived while folded don't rise in when it opens.
    let seen = (ctx.lenses.reader)(s).note_steps(&key, items.len());
    let mut frame = col().key(key.clone()).w_full().min_w(0.0).child(trigger);
    if open {
        let still = crate::base::shimmer_text::reduced_motion();
        // `RowReveal` around each member: one that arrived since the last draw rises in.
        let members = steps_of(ctx, s, items, live).into_iter().zip(items).enumerate().map(|(n, (body, item))| {
            let (transition, delay) = turn::row_reveal(n.saturating_sub(seen), still);
            let id = match item {
                Item::Tool(i) => tools.get(*i).map_or("", |t| tool_id(t)).to_owned(),
                Item::Thoughts(run) => ctx.messages(s).get(run[0]).map_or_else(String::new, |m| m.id.clone()),
                _ => n.to_string(),
            };
            el().key(format!("{key}-step-{id}")).w_full().min_w(0.0).transition(transition).enter_delay(delay).child(body)
        });
        frame = frame.child(
            col().key(format!("{key}-body")).w_full().min_w(0.0).pl(16.0).transition(body_transition(still)).children(members.collect::<Vec<_>>()),
        );
    }
    frame
}

/// A run's steps; only its last can be the turn's live tail.
fn steps_of<S: 'static>(ctx: &Ctx<S>, s: &S, items: &[&Item], live: bool) -> Vec<El> {
    let last = items.len().saturating_sub(1);
    items.iter().enumerate().map(|(n, i)| step(ctx, s, i, live, live && n == last)).collect()
}

/// One step of a turn; `live_tail` when it is the active turn's last.
fn step<S: 'static>(ctx: &Ctx<S>, s: &S, item: &Item, active: bool, live_tail: bool) -> El {
    let t = ctx.t;
    let (messages, tools) = (ctx.messages(s), ctx.tools(s));
    match item {
        Item::Thoughts(run) => super::thought::group(ctx, s, run, live_tail),
        Item::Tool(i) => {
            let Some(tool) = tools.get(*i) else { return el() };
            tool_card(ctx, s, tool)
        }
        Item::Message(i) => {
            let Some(m) = messages.get(*i) else { return el() };
            scan_message(ctx, m);
            markdown::prose(t, &format!("md-{}", m.id), &message_text(m), active && m.streaming, &ctx.hooks)
        }
        Item::Switch(_) => el(),
    }
}

/// `ToolCallCard` for `tool`, with the reader's open result and full diffs.
fn tool_card<S: 'static>(ctx: &Ctx<S>, s: &S, tool: &model::acp::types::Object) -> El {
    let key = format!("tool-{}", tool_id(tool));
    let lenses = ctx.lenses;
    let reader = (lenses.reader)(s);
    let expanded = |n: usize| reader.is_diff_open(&format!("{key}-diff-{n}"));
    let (toggled, expand) = (key.clone(), key.clone());
    let session = ctx.session.clone();
    let actions = tool_call::Actions {
        toggle: Box::new(move |s: &mut S| (lenses.reader_mut)(s).toggle_tool(&toggled)),
        expand_diff: Rc::new(move |s: &mut S, n| (lenses.reader_mut)(s).open_diff(format!("{expand}-diff-{n}"))),
        open_file: Some(Rc::new(move |s: &mut S, path: String, line: Option<usize>| {
            (lenses.open_file)(s, &session, line.map_or_else(|| path.clone(), |l| format!("{path}:{l}")))
        })),
    };
    let now = super::subagents::now_ms();
    let status = tool.get("status").and_then(serde_json::Value::as_str);
    let settled_at = reader.tool_settled_at(&format!("{}/{key}", ctx.session), matches!(status, Some("completed" | "failed")), now);
    let started_at = tool.get("timestamp").and_then(serde_json::Value::as_f64);
    let duration_ms = settled_at.zip(started_at).map(|(end, start)| end - start);
    let id = tool_id(tool);
    let commands = (lenses.acp)(s).sessions.get(&ctx.session).map(super::background::commands).unwrap_or_default();
    let background = commands.iter().find(|c| c.tool_call_id == id);
    let shown = tool_call::Shown { open: reader.is_tool_open(&key), expanded: &expanded, duration_ms, background, now, images: Some(&ctx.hooks.images) };
    tool_call::card(ctx.t, &key, tool, shown, actions)
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
