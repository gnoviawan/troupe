//! A fenced code block is its own segment (so it never fades), yet the reply lays out as one
//! document would: the seam above and below each fence keeps the margin the toolkit would have
//! collapsed there.

use rune::{Cx, El, Env, Runtime, col};

use super::{Hooks, Live, prose, prose_run};

/// Prose blocks of every margin kind on both sides of a fence (a Setext heading among them), a
/// reference link defined in another run, and no table (a table is its own segment in either
/// rendering).
const REPLY: &str = "# Title\n\nIntro words.\n\n```rust\nlet a = 1;\n```\n\n## Next\n\n- one\n- two\n\n```bash\nls\n```\n\n- three\n\n> A quote.\n\n```text\nx\n```\n\n> After\n\n### Small\n\n```\ny\n```\n\n---\n\nEnd with a paragraph.\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\n1. first\n\nSetext title\n---\n\n```\nz\n```\n\nSee [docs][r] here.\n\n```\nq\n```\n\n[r]: https://example.com/\n";

struct S {
    whole: bool,
}

fn view(s: &S, _cx: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    let hooks = Hooks::<S>::default();
    if s.whole {
        col().key("reply").w_full().min_w(0.0).child(prose_run(t, "reply-seg0", REPLY.to_owned(), Live::default(), false, &hooks).key("seg0"))
    } else {
        prose(t, "reply", REPLY, false, &hooks)
    }
}

/// Every text and its rect to a hundredth of a point.
fn texts(whole: bool) -> Vec<String> {
    let mut rt = Runtime::new(S { whole }, view, (760.0, 4000.0), Env::new(true, 1.0));
    for _ in 0..240 {
        rt.frame(1.0 / 30.0);
    }
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let [x, y, w, h] = e.rect.map(|v| (v * 100.0).round() / 100.0);
            e.text.map(|t| format!("{t:?} {x} {y} {w} {h}"))
        })
        .collect()
}

fn reply(s: &&'static str, _: &mut Cx<&'static str>) -> El {
    prose(theme::tokens("termul", true), "reply", s, false, &Hooks::<&'static str>::default())
}

#[test]
fn what_follows_a_table_stands_as_far_away_as_after_a_paragraph() {
    // As the toolkit has them after a paragraph: 12, or the heading's own space when that is more.
    for (words, space) in [
        ("| A |\n| --- |\n| cell |\n\n## Next\n", 24.0),
        ("| A |\n| --- |\n| cell |\n\n### Next\n", 20.0),
        ("| A |\n| --- |\n| cell |\n\nNext\n", 12.0),
        ("| A |\n| --- |\n| cell |\n\n- one\n- two\n", 12.0),
    ] {
        let mut rt = Runtime::new(words, reply, (760.0, 900.0), Env::new(true, 1.0));
        rt.frame(1.0 / 30.0);
        let all = rt.elements();
        let [table, next] = ["seg0", "seg1"].map(|key| all.iter().find(|e| e.key.as_deref() == Some(key)).expect("a segment").rect);
        let got = next[1] - table[1] - table[3];
        assert!((got - space).abs() < 0.6, "{got} after a table and not {space}: {words:?}");
    }
}

#[test]
fn code_segments_lay_out_as_one_document() {
    let (want, got) = (texts(true), texts(false));
    assert!(want.len() > 10, "the reply draws ({} texts)", want.len());
    assert!(got.iter().any(|t| t.starts_with("\"See docs here.")), "the reference resolves across runs: {got:?}");
    assert_eq!(want, got);
}
