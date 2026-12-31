//! Settings → Accounts → Token use: a figure, a bar for each day and the models, from the
//! transcripts on the host. The sums are `model::settings::token_usage`.

use model::settings::accounts::Provider;
use model::settings::token_usage::{History, RANGES, Range, Tokens as Count};
use rune::{El, col, el, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::controls::token_count;
use ui::settings::{Heading, Layout, card, segmented};
use ui::type_::{TEXT_XS, TEXT_XS_MEDIUM, sans};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::settings_accounts::{AccountsCall, provider_data};
use crate::sync::Pending;

const CHART: f32 = 96.0;
/// Models listed before "Show all".
const MODELS: usize = 5;
const DAY_MS: f64 = 86_400_000.0;

#[derive(Default)]
pub(crate) struct TokenUse {
    history: Option<History>,
    /// An index into `RANGES`; 0 is a week.
    range: usize,
    /// The day the reader picked, in days before today.
    day: Option<usize>,
    all_models: bool,
    loading: bool,
    failed: bool,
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
            json!({ "days": RANGES[RANGES.len() - 1], "utcOffsetMinutes": offset }),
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
    let labels = RANGES.map(|days| format!("{days} days"));
    let options: Vec<(&str, Option<usize>)> = labels.iter().map(|l| (l.as_str(), None)).collect();
    let range = segmented(t, "token-range", "Days shown", &options, use_.range, false, |i, option| {
        option.on_press(move |s: &mut State| {
            let use_ = &mut s.accounts_ui.token_use;
            use_.range = i;
            use_.day = None;
        })
    });
    let heading = Heading {
        title: "Token use",
        description: "What Claude Code and Codex used on the computer that runs Troupe, counted from their own chat files.",
        ..Heading::default()
    };
    let body = match &use_.history {
        Some(history) => {
            let range = history.range(RANGES[use_.range]);
            if range.models.is_empty() { message(t, &format!("No tokens used in the last {} days.", range.days.len()), None) } else { filled(s, t, history, &range) }
        }
        None if use_.failed => {
            let retry = Button::new("Try again").variant(ButtonVariant::Outline).size(ButtonSize::Xs).build(t).key("token-retry").on_press(State::token_usage_read);
            message(t, "Token use could not be read.", Some(retry))
        }
        None => loading(t),
    };
    // Beside the stacked heading of a narrow page the ranges have no room: they lead the card.
    let (beside, above) = if ui::settings::split() { (vec![range], None) } else { (Vec::new(), Some(row().child(range))) };
    ui::settings::section(t, "token-use", heading, Layout::Split, beside, above.into_iter().chain([body]).collect())
}

fn filled(s: &State, t: &'static Tokens, history: &History, range: &Range) -> El {
    let use_ = &s.accounts_ui.token_use;
    let days = range.days.len();
    let shown = use_.day.filter(|ago| *ago < days);
    let count = shown.map_or(range.total, |ago| range.days[days - 1 - ago]);
    let when = shown.map_or_else(|| format!("tokens in the last {days} days"), |ago| format!("tokens on {}", day_name(ago)));
    let mut rows = vec![
        col()
            .key("token-chart-card")
            .w_full()
            .padding(16.0)
            .gap(16.0)
            .items_stretch()
            .child(figure(t, count, &when))
            .child(chart(t, range, shown)),
    ];
    let listed = if use_.all_models { range.models.len() } else { MODELS };
    rows.extend(range.models.iter().take(listed).map(|(agent, model, tokens)| model_row(s, t, *agent, model, *tokens)));
    let mut out = col().key("token-use-body").w_full().gap(8.0).items_stretch().child(card(t, "token-card", rows));
    if range.models.len() > MODELS {
        let all = use_.all_models;
        let words = if all { "Show fewer models".to_owned() } else { format!("Show all {} models", range.models.len()) };
        let toggle = Button::new(words).variant(ButtonVariant::Ghost).size(ButtonSize::Xs).build(t).key("token-models").on_press(move |s: &mut State| s.accounts_ui.token_use.all_models = !all);
        out = out.child(row().child(toggle));
    }
    let note = match (use_.failed, history.unread_files) {
        (true, _) => Some("These numbers could not be updated.".to_owned()),
        (_, 0) => None,
        (_, 1) => Some("1 chat file could not be read, so the count is low.".to_owned()),
        (_, n) => Some(format!("{n} chat files could not be read, so the count is low.")),
    };
    out.children(note.map(|n| text(n).key("token-note").font(TEXT_XS).color(t.colors.muted_foreground).wrap()))
}

/// The number, what it counts, and what it is made of.
fn figure(t: &Tokens, count: Count, when: &str) -> El {
    let c = &t.colors;
    let parts = format!("{} input · {} output · {} cached", token_count(count.input), token_count(count.output), token_count(count.cached));
    col()
        .key("token-figure")
        .gap(2.0)
        .child(
            row()
                .gap(6.0)
                .items_end()
                .flex_wrap()
                .child(text(token_count(count.total())).font(ui::base::diff_stat_counts::tabular(sans(24.0, 500.0, 32.0))).color(c.foreground).key("token-total"))
                .child(text(when.to_owned()).font(TEXT_XS).color(c.muted_foreground).pb(6.0)),
        )
        .child(text(parts).font(ui::base::diff_stat_counts::tabular(TEXT_XS)).color(c.muted_foreground).wrap().key("token-parts"))
}

/// One bar a day. A press shows that day in the figure, and a second one the whole range.
fn chart(t: &Tokens, range: &Range, shown: Option<usize>) -> El {
    let c = &t.colors;
    let days = range.days.len();
    let most = range.days.iter().map(Count::total).fold(0.0, f64::max).max(1.0);
    let gap = if days > 31 { 1.0 } else { 3.0 };
    let bars = range.days.iter().enumerate().map(|(i, day)| {
        let ago = days - 1 - i;
        let total = day.total();
        let picked = shown == Some(ago);
        let ink = if picked { c.foreground } else { c.muted_foreground.alpha(if shown.is_some() { 0.35 } else { 0.7 }) };
        // Any use at all is a visible bar; a day without use is the bare line.
        let height = if total > 0.0 { ((total / most) as f32 * CHART).max(2.0) } else { 0.0 };
        col()
            .key(format!("token-day-{ago}"))
            .role("button")
            .label(format!("{}: {} tokens", day_name(ago), token_count(total)))
            .help(format!("{} · {}", day_name(ago), token_count(total)))
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .justify_end()
            .items_stretch()
            .radius(2.0)
            .hover(c.foreground.alpha(0.06))
            .press(c.foreground.alpha(0.1))
            .child(el().h(height).radius(if days > 31 { 1.0 } else { 2.0 }).fill(ink))
            .on_press(move |s: &mut State| s.accounts_ui.token_use.day = (!picked).then_some(ago))
    });
    let end = |words: String| text(words).font(TEXT_XS).color(c.muted_foreground);
    col()
        .key("token-chart")
        .role("group")
        .label("Tokens per day")
        .w_full()
        .gap(6.0)
        .items_stretch()
        .child(row().w_full().h(CHART).gap(gap).items_stretch().border_sides([0.0, 0.0, 0.5, 0.0], c.border).children(bars))
        .child(row().w_full().justify_between().child(end(day_name(days - 1))).child(end("Today".into())))
}

fn model_row(s: &State, t: &'static Tokens, agent: Provider, model: &str, tokens: f64) -> El {
    let c = &t.colors;
    row()
        .key(format!("token-model-{}-{model}", agent.id()))
        .role("group")
        .label(format!("{model}, {}: {} tokens", agent.heading(), token_count(tokens)))
        .w_full()
        .min_h(if ui::pointer::coarse() { 44.0 } else { 36.0 })
        .px(16.0)
        .gap(8.0)
        .items_center()
        .child(crate::agent_icons::view(s, t, &provider_data(agent), 14.0))
        .child(text(model.to_owned()).font(TEXT_XS).color(c.foreground).single_line().truncate().min_w(0.0).grow(1.0))
        .child(text(token_count(tokens)).font(ui::base::diff_stat_counts::tabular(TEXT_XS_MEDIUM)).color(c.foreground))
}

/// A card the height of the chart that says why there is none.
fn message(t: &Tokens, words: &str, action: Option<El>) -> El {
    let c = &t.colors;
    let body = col()
        .key("token-message")
        .w_full()
        .min_h(CHART)
        .padding(16.0)
        .gap(10.0)
        .center()
        .child(text(words.to_owned()).font(TEXT_XS).color(c.muted_foreground).wrap())
        .children(action);
    card(t, "token-card", vec![body])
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
        .child(col().gap(6.0).child(block(120.0, 28.0)).child(block(220.0, 12.0)))
        .child(ui::base::skeleton::skeleton(t).w_full().h(CHART + 22.0));
    card(t, "token-card", vec![body])
}

/// "Dec 12", or "today".
fn day_name(ago: usize) -> String {
    if ago == 0 {
        return "today".to_owned();
    }
    let now = crate::ids::now_ms();
    // Noon, so a clock change never lands on the day beside it.
    crate::ids::short_date(crate::ids::day_start(now) + DAY_MS / 2.0 - ago as f64 * DAY_MS, now)
}

#[cfg(test)]
#[path = "settings_token_usage_tests.rs"]
mod tests;
