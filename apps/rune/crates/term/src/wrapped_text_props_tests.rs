//! Property tests for words, matches and links in lines that wrap (#3012).

use proptest::prelude::*;

use super::{Selection, Unit};
use crate::Term;
use crate::links::link_at;
use crate::search::{Query, compile, find_all};
use crate::text::Point;

/// Wide enough that nothing wraps.
const WIDE: u16 = 500;

fn a_line() -> impl Strategy<Value = String> {
    let part = prop::sample::select(vec![
        "a", "bc", "src/", "main.rs", "中", "文字", "🚀", "e\u{301}", " ", " ", "  ", "(", ")", "[", "'", "\"", ",", "`", ":12", "https://troupe.dev/a", "http://x.io/中", ".",
    ]);
    prop::collection::vec(part, 1..14).prop_map(|parts| parts.concat())
}

fn terminal(line: &str, cols: u16) -> Term {
    let mut term = Term::new(cols, 4);
    term.advance(line.as_bytes());
    term
}

/// Each character's cell, in order.
fn places(term: &Term) -> Vec<Point> {
    let mut places = Vec::new();
    for (row, line) in term.lines().iter().enumerate() {
        places.extend(line.cells.iter().enumerate().filter(|(_, cell)| cell.has_content()).map(|(col, _)| Point::new(row, col)));
    }
    places
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    /// A double click selects the same word, a search finds the same text and a click opens the
    /// same link, whether the line wraps or not.
    #[test]
    fn a_line_reads_the_same_when_it_wraps(line in a_line(), cols in 2u16..30, query in prop::sample::select(vec!["a", "中文", "main", "c", "rs", "字", "s/m", "🚀"])) {
        let (narrow, wide) = (terminal(&line, cols), terminal(&line, WIDE));
        let (here, there) = (places(&narrow), places(&wide));
        prop_assert_eq!(here.len(), there.len());
        for (&here, &there) in here.iter().zip(&there) {
            let blank = wide.lines()[there.line].cells[there.col].ch == ' ';
            if !blank {
                let word = |term: &Term, at| Selection::new(at, Unit::Word).text(term.lines());
                prop_assert_eq!(word(&narrow, here), word(&wide, there), "the word at {:?}", here);
            }
            let link = |term: &Term, at| link_at(term.lines(), at).map(|link| link.url);
            prop_assert_eq!(link(&narrow, here), link(&wide, there), "the link at {:?}", here);
        }
        let re = compile(&Query { text: query.into(), ..Query::default() }).expect("it compiles");
        let found = |term: &Term, places: &[Point]| {
            find_all(term.lines(), &re, usize::MAX).iter().map(|found| places.iter().filter(|at| (found.start..found.end).contains(at)).count()).collect::<Vec<_>>()
        };
        let starts = |term: &Term, places: &[Point]| find_all(term.lines(), &re, usize::MAX).iter().map(|found| places.iter().position(|at| *at == found.start)).collect::<Vec<_>>();
        prop_assert_eq!(starts(&narrow, &here), starts(&wide, &there));
        prop_assert_eq!(found(&narrow, &here), found(&wide, &there));
    }
}
