//! What it costs to draw an answer while its words come in: in Code, in a teammate's chat in Crew
//! and in a group. The table is for a person to read, so it only comes when it is asked for:
//! `cargo test --release -p troupe-app --lib words_cost -- --ignored --nocapture`.

use std::cell::Cell;
use std::time::{Duration, Instant};

use client::link::Status;
use client::ws::Output;
use model::acp::Event;
use rune::{Cx, El, Env, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::State;

pub(super) const CHAT: &str = "crew-raka";
pub(super) const GROUP: &str = "shop-team";
pub(super) const DESKTOP: (f32, f32) = (1440.0, 900.0);
pub(super) const PHONE: (f32, f32) = (390.0, 844.0);
/// As a fast agent sends them.
const WORDS_IN_A_PIECE: usize = 5;
const WORDS: usize = 2000;
const LAST: &str = "That was all of it.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Talk {
    Code,
    Chat,
    Group,
}

thread_local! {
    static IN_VIEW: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let from = Instant::now();
    let out = crate::view(s, cx);
    IN_VIEW.set(IN_VIEW.get() + from.elapsed());
    out
}

/// An answer as they come: paragraphs, a list, a table and some code.
pub(super) fn answer(words: usize) -> String {
    const PARTS: [&str; 5] = [
        "The roaster sent **14 kg of Gayo Wine** this morning, which is about ninety bags, so I would keep the promo at eighty and say so in the post. @Bima counted the bags twice and wrote it down in `stock/december.md` for everybody.\n\n",
        "- Gayo Wine: ninety bags, all of them with the new label\n- Toraja: forty bags, and ten of them still have the *old* one\n- Java Preanger is out until Thursday, because the truck broke down\n\n",
        "### What I would do next\n\nFirst the photo, then the words, and the message to our regulars on WhatsApp at ten. See [the plan](https://example.com/plan) for the hours, since most of them look at their phones before noon.\n\n",
        "| Coffee | Bags | Price |\n|---|---|---|\n| Gayo Wine | 90 | Rp 95.000 |\n| Toraja | 40 | Rp 88.000 |\n\n",
        "```python\ndef bags(kilos: float, grams: int = 150) -> int:\n    return int(kilos * 1000 / grams)\n\nprint(bags(14))\n```\n\n",
    ];
    let mut out = String::new();
    for part in PARTS.iter().cycle() {
        if out.split_whitespace().count() >= words {
            out.push_str(LAST);
            return out;
        }
        out.push_str(part);
    }
    out
}

/// The answer in the pieces it comes in.
pub(super) fn pieces(text: &str) -> Vec<&str> {
    let mut ends: Vec<usize> = text.match_indices(' ').map(|(at, _)| at + 1).collect();
    ends = ends.into_iter().skip(WORDS_IN_A_PIECE - 1).step_by(WORDS_IN_A_PIECE).chain([text.len()]).collect();
    let starts = std::iter::once(0).chain(ends.iter().copied());
    starts.zip(&ends).map(|(from, to)| &text[from..*to]).collect()
}

fn chat(s: &mut State) {
    super::super::via_scenes::chat(s, &[]);
}

pub(super) fn talk(talk: Talk, messages: usize) -> State {
    let mut s = State::default();
    let now = crate::ids::now_ms() as i64;
    let begins = now - messages as i64 * 60_000;
    let (asks, says) = ("@Nina what is still open for Saturday, and who has the photo?", answer(60));
    if talk == Talk::Group {
        let row = |n: usize| {
            let (seq, at) = (n as i64 + 1, begins + n as i64 * 60_000);
            if n.is_multiple_of(2) {
                return json!({"kind": "message", "id": format!("m{n}"), "seq": seq, "rev": seq, "groupId": GROUP, "at": at, "text": asks, "mentions": ["nina"]});
            }
            super::super::room_scenes::turn(seq, &format!("t{n}"), "Raka", &json!({"text": says, "createdAt": at, "startedAt": at, "finishedAt": at + 9_000}))
        };
        let mut rows: Vec<Value> = (0..messages).map(row).collect();
        let runs = json!({"text": null, "state": "running", "createdAt": now, "startedAt": now, "finishedAt": null});
        rows.push(super::super::room_scenes::turn(messages as i64 + 1, "now", "Raka", &runs));
        super::super::room_scenes::show(&mut s, &rows, 1);
        s.session.status = Status::Live;
        return s;
    }
    if talk == Talk::Code { super::super::via_scenes::chat_tab(&mut s, chat) } else { chat(&mut s) }
    let row = |n: usize| {
        let (role, words) = if n.is_multiple_of(2) { ("user", asks) } else { ("agent", says.as_str()) };
        let row = json!({"id": format!("turn:r{n}"), "role": role, "blocks": [{"type": "text", "text": words}], "streaming": false, "timestamp": begins + n as i64 * 60_000, "seq": n + 1});
        serde_json::from_value(row).expect("a message")
    };
    // The last one asks.
    s.session.chat.acp.messages.insert(CHAT.into(), (0..messages + 1).map(row).collect());
    let works = json!({"id": CHAT, "agentId": "assistant", "status": "active", "title": null, "activeTurn": true, "openTurnId": format!("turn:r{messages}")});
    s.session.chat.acp.sessions.insert(CHAT.into(), serde_json::from_value(works).expect("a session"));
    s.session.status = Status::Live;
    s
}

/// One piece of the answer arrives, after `from` letters of it.
pub(super) fn comes(s: &mut State, talk: Talk, from: usize, piece: &str) {
    if talk == Talk::Group {
        let delta = json!({"groupId": GROUP, "entries": [], "live": [{"turnId": "now", "from": from, "text": piece}]});
        s.apply(Output::WatchDelta { watch: WsWatchName::Crew, scope: format!("group:{GROUP}"), delta });
        return;
    }
    let chunk = json!({"_onMessageChunk": [{"agentId": "assistant", "sessionId": CHAT, "role": "agent", "content": {"type": "text", "text": piece}}]});
    s.acp_step(serde_json::from_value::<Event>(chunk).expect("a chunk"));
}

#[derive(Default)]
struct Cost {
    open: f64,
    frames: Vec<f64>,
    apply: f64,
    view: f64,
    nodes: usize,
    visits: usize,
}

fn ms(of: Duration) -> f64 {
    of.as_secs_f64() * 1000.0
}

fn cost(of: Talk, messages: usize, size: (f32, f32)) -> Cost {
    let text = answer(WORDS);
    let mut out = Cost::default();
    let from = Instant::now();
    let mut rt = Runtime::new(talk(of, messages), view, size, Env::new(true, 1.0));
    rt.frame(0.016);
    out.open = ms(from.elapsed());
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let mut at = 0;
    for piece in pieces(&text) {
        IN_VIEW.set(Duration::ZERO);
        let from = Instant::now();
        rt.update(|s, _| comes(s, of, at, piece));
        out.apply += ms(from.elapsed());
        rt.frame(1.0 / 60.0);
        out.frames.push(ms(from.elapsed()));
        out.view += ms(IN_VIEW.get());
        out.nodes = out.nodes.max(rt.stats.layout_total_nodes);
        out.visits = out.visits.max(rt.stats.layout_solver_visits);
        at += piece.encode_utf16().count();
        let from = Instant::now();
        rt.frame(1.0 / 60.0);
        out.frames.push(ms(from.elapsed()));
    }
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let shows = rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains(LAST)));
    assert!(shows, "{of:?}, {messages} messages, {} wide: the end of the answer is not on screen", size.0);
    out
}

#[test]
#[ignore = "it measures time"]
fn words_cost_table() {
    println!("| talk | messages | size | first frame | piece, mean | p95 | longest | over 16.7 ms | view, mean | apply, mean | nodes | visits |");
    for size in [DESKTOP, PHONE] {
        for messages in [10, 300] {
            for of in [Talk::Code, Talk::Chat, Talk::Group] {
                let cost = cost(of, messages, size);
                let pieces: Vec<f64> = cost.frames.iter().step_by(2).copied().collect();
                let n = pieces.len() as f64;
                let mut sorted = cost.frames.iter().step_by(2).copied().collect::<Vec<_>>();
                sorted.sort_by(f64::total_cmp);
                let longest = cost.frames.iter().copied().fold(0.0, f64::max);
                println!(
                    "| {of:?} | {messages} | {} | {:.1} | {:.2} | {:.2} | {longest:.2} | {} of {} | {:.2} | {:.2} | {} | {} |",
                    size.0,
                    cost.open,
                    pieces.iter().sum::<f64>() / n,
                    sorted[sorted.len() * 95 / 100],
                    cost.frames.iter().filter(|ms| **ms > 16.7).count(),
                    cost.frames.len(),
                    cost.view / n,
                    cost.apply / n,
                    cost.nodes,
                    cost.visits,
                );
            }
        }
    }
}
