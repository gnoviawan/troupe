//! Settings → Accounts → Token use: a figure, a bar for each day and the models, from the
//! transcripts on the host. The sums are `model::settings::token_usage`.

use model::settings::token_usage::{Agent, History, Model, PERIODS, Period, Range, Tokens as Count, today};
use rune::{El, col, el, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::controls::token_count;
use ui::base::diff_stat_counts::tabular;
use ui::settings::{Heading, Layout, card, empty_state, segmented};
use ui::type_::{TEXT_XS, TEXT_XS_MEDIUM, floored, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_accounts::{AccountsCall, provider_data};
use crate::sync::Pending;

const CHART: f32 = 96.0;
/// Models listed before "Show all".
const MODELS: usize = 5;
const DAY_MS: f64 = 86_400_000.0;

pub(crate) struct TokenUse {
    history: Option<History>,
    /// An index into `PERIODS`.
    range: usize,
    /// The bar the reader picked, counted back from today's.
    picked: Option<usize>,
    all_models: bool,
    loading: bool,
    failed: bool,
}

impl Default for TokenUse {
    fn default() -> Self {
        // A month: long enough to show a habit, short enough to press a day.
        Self { history: None, range: 1, picked: None, all_models: false, loading: false, failed: false }
    }
}

impl State {
    /// Reads the longest range once per visit; a shorter one is a slice of it.
    pub(crate) fn token_usage_read(&mut self) {
        let use_ = &mut self.accounts_ui.token_use;
        if use_.loading {
            return;
        }
        use_.loading = true;
        let offset = crate::ids::utc_offset_minutes(crate::ids::now_ms());
        self.call(
            WsRequestType::ListTokenUsage,
            json!({ "days": PERIODS[PERIODS.len() - 1].days, "utcOffsetMinutes": offset }),
            Pending::Accounts(AccountsCall::TokenUse),
        );
    }

    pub(crate) fn token_usage_answered(&mut self, result: Result<Option<Value>, WsError>) {
        if let Err(e) = &result {
            log::warn!("[settings.tokenUse] the read failed: {}", e.code);
        }
        let read = result.ok().flatten().as_ref().and_then(History::from_value);
        let use_ = &mut self.accounts_ui.token_use;
        use_.loading = false;
        use_.failed = read.is_none();
        // A failed read keeps the numbers of the one before it.
        if read.is_some() {
            use_.history = read;
        }
    }
}

pub(crate) fn section(s: &State, t: &'static Tokens) -> El {
    let use_ = &s.accounts_ui.token_use;
    let period = PERIODS[use_.range];
    let options = PERIODS.map(|p| (p.label, None));
    let ranges = segmented(t, "token-range", "Period", &options, use_.range, false, |i, option| {
        option.on_press(move |s: &mut State| {
            let use_ = &mut s.accounts_ui.token_use;
            use_.range = i;
            use_.picked = None;
        })
    });
    let heading = Heading { title: "Token use", description: "Counted from the chat files of Claude Code, Codex and Pi.", ..Heading::default() };
    let body = match &use_.history {
        Some(history) => {
            let now = crate::ids::now_ms();
            let range = history.range(period, today(now, crate::ids::utc_offset_minutes(now)));
            if range.models.is_empty() {
                let title = format!("No tokens used in the last {}", period.label);
                let empty = empty_state(t, "token-empty", "History", &title, "Use shows here after a chat with Claude Code, Codex or Pi.", None);
                col().w_full().gap(8.0).items_stretch().child(empty).children(note(t, use_, history))
            } else {
                filled(s, t, history, period, &range)
            }
        }
        None if use_.failed => {
            let size = if ui::pointer::coarse() { ButtonSize::Touch } else { ButtonSize::Xs };
            let retry = Button::new("Try again").variant(ButtonVariant::Outline).size(size).build(t).key("token-retry").on_press(State::token_usage_read);
            empty_state(t, "token-failed", "AlertCircle", "Could not read token use", "Troupe reads the chat files on the computer it runs on.", Some(retry))
        }
        None => loading(t),
    };
    // Beside the stacked heading of a narrow page the ranges have no room: they lead the card.
    let (beside, above) = if ui::settings::split() { (vec![ranges], None) } else { (Vec::new(), Some(row().child(ranges))) };
    ui::settings::section(t, "token-use", heading, Layout::Split, beside, above.into_iter().chain([body]).collect())
}

fn filled(s: &State, t: &'static Tokens, history: &History, period: Period, range: &Range) -> El {
    let use_ = &s.accounts_ui.token_use;
    let bars = range.bars.len();
    let picked = use_.picked.filter(|back| *back < bars).map(|back| bars - 1 - back);
    // The figure and the models answer for the same days: the picked bar, or the whole period.
    let count = picked.map_or(range.total, |i| range.bars[i]);
    let when = picked.map_or_else(|| format!("tokens in the last {}", period.label), |i| spoken(period, bars - 1 - i));
    let mut rows = vec![
        col()
            .key("token-chart-card")
            .w_full()
            .padding(16.0)
            .gap(16.0)
            .items_stretch()
            .child(row().w_full().gap(12.0).items_start().child(figure(t, count, &when).grow(1.0).min_w(0.0)).child(steps(t, period, picked.map(|i| bars - 1 - i))))
            .child(chart(t, period, range, picked)),
    ];
    let listed = if use_.all_models { range.models.len() } else { MODELS };
    // The order stays the period's, so a press on a bar changes numbers and moves no row.
    rows.extend(range.models.iter().take(listed).map(|m| model_row(s, t, m, picked.map_or(m.total, |i| m.bars[i]))));
    let mut out = col().key("token-use-body").w_full().gap(8.0).items_stretch().child(card(t, "token-card", rows));
    if range.models.len() > MODELS {
        let all = use_.all_models;
        let words = if all { "Show fewer models".to_owned() } else { format!("Show all {} models", range.models.len()) };
        let size = if ui::pointer::coarse() { ButtonSize::Touch } else { ButtonSize::Xs };
        let toggle = Button::new(words).variant(ButtonVariant::Ghost).size(size).build(t).key("token-models").on_press(move |s: &mut State| s.accounts_ui.token_use.all_models = !all);
        out = out.child(row().child(toggle));
    }
    out.children(note(t, use_, history))
}

/// Why the numbers can be old or low.
fn note(t: &Tokens, use_: &TokenUse, history: &History) -> Option<El> {
    let words = if use_.failed {
        "These numbers could not be updated."
    } else if history.unread_files > 0 {
        "Some chat files could not be read, so the count is low."
    } else {
        return None;
    };
    Some(text(words).key("token-note").font(floored(TEXT_XS)).color(t.colors.muted_foreground).wrap())
}

/// The number, what it counts, and what it is made of.
fn figure(t: &Tokens, count: Count, when: &str) -> El {
    let c = &t.colors;
    let parts = format!("{} input · {} output · {} cached", token_count(count.input), token_count(count.output), token_count(count.cached));
    let quiet = |words: String| text(words).font(tabular(floored(TEXT_XS))).color(c.muted_foreground).wrap();
    col()
        .key("token-figure")
        .child(text(token_count(count.total())).font(tabular(sans(24.0, 500.0, 32.0))).color(c.foreground).key("token-total").help(exact(count.total())))
        .child(quiet(when.to_owned()).key("token-when"))
        .child(quiet(parts).key("token-parts"))
}

/// The bars by a keyboard or a finger, since one of thirty is too thin to press and too many to
/// tab through: earlier starts at today, and later than today is the whole period again.
fn steps(t: &'static Tokens, period: Period, back: Option<usize>) -> El {
    let last = period.days / period.step - 1;
    let unit = if period.step == 1 { "day" } else { "week" };
    let size = if ui::pointer::coarse() { ui::pointer::TOUCH_TARGET } else { 28.0 };
    let step = |key: &str, glyph: &str, label: String, to: Option<Option<usize>>| {
        let button = ui::quiet_icon_button(t, crate::settings_accounts::glyph(glyph), label, size, 14.0).key(key.to_owned());
        match to {
            Some(to) => button.on_press(move |s: &mut State| s.accounts_ui.token_use.picked = to),
            None => button.disabled(true).opacity(0.4),
        }
    };
    let earlier = back.map_or(Some(0), |b| (b < last).then_some(b + 1)).map(Some);
    let later = back.map(|b| b.checked_sub(1));
    row()
        .key("token-steps")
        .gap(4.0)
        .child(step("token-earlier", "ChevronLeft", format!("Earlier {unit}"), earlier))
        .child(step("token-later", "ChevronRight", format!("Later {unit}"), later))
}

/// Every digit, with commas.
fn exact(n: f64) -> String {
    let digits = format!("{n:.0}");
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(d);
    }
    out + " tokens"
}

/// A press on a bar shows its days in the figure and the models, and a second one the period.
fn chart(t: &Tokens, period: Period, range: &Range, picked: Option<usize>) -> El {
    let c = &t.colors;
    let bars = range.bars.len();
    let most = range.bars.iter().map(Count::total).fold(0.0, f64::max).max(1.0);
    let columns = range.bars.iter().enumerate().map(|(i, count)| {
        let back = bars - 1 - i;
        let total = count.total();
        let on = picked == Some(i);
        let ink = if on { c.foreground } else { c.muted_foreground.alpha(if picked.is_some() { 0.35 } else { 0.7 }) };
        // Any use at all is a visible bar; days without use are the bare line.
        let height = if total > 0.0 { ((total / most) as f32 * CHART).max(2.0) } else { 0.0 };
        col()
            .key(format!("token-bar-{back}"))
            .role("button")
            .label(format!("{}: {} tokens", dates(period, back), token_count(total)))
            .checked(on)
            .help(format!("{} · {}", dates(period, back), token_count(total)))
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .justify_end()
            .items_stretch()
            .radius(2.0)
            .hover(c.foreground.alpha(0.06))
            .press(c.foreground.alpha(0.1))
            .child(el().h(height).radius(2.0).fill(ink))
            .on_press(move |s: &mut State| s.accounts_ui.token_use.picked = (!on).then_some(back))
    });
    let end = |words: String| text(words).font(floored(TEXT_XS)).color(c.muted_foreground);
    col()
        .key("token-chart")
        .role("group")
        .label(if period.step == 1 { "Tokens per day" } else { "Tokens per week" })
        .w_full()
        .gap(6.0)
        .items_stretch()
        .child(row().w_full().h(CHART).gap(3.0).items_stretch().border_sides([0.0, 0.0, 0.5, 0.0], c.border).children(columns))
        .child(row().w_full().justify_between().child(end(day_name(period.days - 1))).child(end("Today".into())))
}

fn agent_data(agent: Agent) -> ui::agent_icon::AgentIconData {
    match agent {
        Agent::Account(p) => provider_data(p),
        Agent::Pi => ui::agent_icon::AgentIconData {
            agent_id: None,
            template_id: Some(model::selector::entries::PI_AGENT_ID.to_owned()),
            name: Some(agent.heading().to_owned()),
            icon: None,
            definition_icon: None,
        },
    }
}

fn model_row(s: &State, t: &'static Tokens, m: &Model, tokens: f64) -> El {
    let c = &t.colors;
    // An en dash for a model the picked days did not use.
    let (words, ink) = if tokens > 0.0 { (token_count(tokens), c.foreground) } else { ("–".to_owned(), c.muted_foreground) };
    row()
        .key(format!("token-model-{}-{}", m.agent.id(), m.name))
        .role("group")
        .label(format!("{}, {}: {} tokens", m.name, m.agent.heading(), token_count(tokens)))
        .w_full()
        .min_h(if ui::pointer::coarse() { 44.0 } else { 36.0 })
        .px(16.0)
        .gap(8.0)
        .items_center()
        .child(crate::agent_icons::view(s, t, &agent_data(m.agent), 14.0))
        .child(text(m.name.clone()).font(floored(TEXT_XS)).color(c.foreground).single_line().truncate().min_w(0.0).grow(1.0))
        .child(text(words).font(tabular(floored(TEXT_XS_MEDIUM))).color(ink))
}

/// The chart's own shape while the first read runs, so nothing moves when it lands.
fn loading(t: &Tokens) -> El {
    let block = |w: f32, h: f32| ui::base::skeleton::skeleton(t).w(w).h(h);
    let body = col()
        .key("token-loading")
        .role("status")
        .label("Counting tokens")
        .w_full()
        .padding(16.0)
        .gap(16.0)
        .items_stretch()
        .child(col().gap(8.0).child(block(96.0, 24.0)).child(block(148.0, 12.0)).child(block(220.0, 12.0)))
        .child(ui::base::skeleton::skeleton(t).w_full().h(CHART + 22.0));
    card(t, "token-card", vec![body])
}

/// "Dec 12".
fn day_name(ago: usize) -> String {
    let now = crate::ids::now_ms();
    // Noon, so a clock change never lands on the day beside it.
    crate::ids::short_date(crate::ids::day_start(now) + DAY_MS / 2.0 - ago as f64 * DAY_MS, now)
}

/// The days of the bar `back` bars before the last: "Today", "Dec 12", or "Dec 6 – Dec 12".
fn dates(period: Period, back: usize) -> String {
    match (period.step, back) {
        (1, 0) => "Today".to_owned(),
        (1, _) => day_name(back),
        (step, 0) => format!("{} – today", day_name(step - 1)),
        (step, _) => format!("{} – {}", day_name(back * step + step - 1), day_name(back * step)),
    }
}

/// What the figure counts while a bar is picked.
fn spoken(period: Period, back: usize) -> String {
    match (period.step, back) {
        (1, 0) => "tokens today".to_owned(),
        (1, _) => format!("tokens on {}", day_name(back)),
        _ => format!("tokens, {}", dates(period, back)),
    }
}

#[cfg(test)]
#[path = "settings_token_usage_tests.rs"]
mod tests;
