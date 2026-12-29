//! A csv in the viewer: the head stays, the lines scroll under it both ways, and what is not drawn is
//! told below, where it is seen without scrolling.

use std::rc::Rc;

use model::crew_table::{Column, Table};
use rune::{El, GrowthSpec, col, row, text};
use ui::base::diff_stat_counts::tabular;
use ui::base::scroll_area_xy;

use super::Frame;
use crate::State;
use crate::crew::talk::Look;

/// The space on either side of a cell.
const SIDE: f32 = 12.0;
const NARROWEST: f32 = 48.0;
/// How heavy the letters of the head and of the lines are.
const HEAD: f32 = 600.0;
const CELL: f32 = 400.0;

/// How every line is laid out: the least width of each column, and which ones hold numbers.
#[derive(Clone)]
struct Layout {
    look: Look,
    columns: Rc<[(f32, bool)]>,
}

impl Layout {
    fn of(look: Look, columns: &[Column]) -> Self {
        let widest = if look.phone { 240.0 } else { 320.0 };
        // In the letters of a line, whose digits are all as wide as the widest.
        let takes = |words: &str, weight: f32| rune::text::advance(words, tabular(look.body(weight)));
        let width = |column: &Column| {
            let most = takes(&column.head, HEAD).max(takes(&column.longest, CELL));
            (most.ceil() + 2.0 * SIDE).clamp(NARROWEST, widest)
        };
        Self { look, columns: columns.iter().map(|column| (width(column), column.is_number)).collect() }
    }

    fn width(&self) -> f32 {
        self.columns.iter().map(|(width, _)| width).sum()
    }

    fn line<'a>(&self, cells: impl Iterator<Item = &'a str>, role: &'static str, weight: f32) -> El {
        let c = &self.look.t.colors;
        let cells = cells.zip(self.columns.iter()).enumerate().map(|(at, (words, (width, is_number)))| {
            let font = tabular(self.look.body(weight));
            let shown = text(words.to_owned()).font(font).color(c.foreground).single_line().truncate().min_w(0.0).shrink().selectable(true).help_when_truncated(words);
            let cell = row().key(at.to_string()).role(role).grow(*width).flex_basis(*width).min_w(0.0).px(SIDE).items_center().child(shown);
            if *is_number { cell.justify_end() } else { cell }
        });
        row().role("row").w_full().h(self.height()).shrink_by(0.0).border_sides([0.0, 0.0, 1.0, 0.0], c.border).children(cells)
    }

    /// A line is as high as a finger on a phone, so that one is held while it scrolls sideways.
    fn height(&self) -> f32 {
        if self.look.phone { 40.0 } else { 32.0 }
    }
}

impl Frame<'_> {
    pub(super) fn table(&self, table: &Rc<Table>) -> El {
        let c = &self.t.colors;
        let layout = Layout::of(self.look, &table.columns);
        let (side, width, height) = (if self.look.phone { 4.0 } else { 8.0 }, layout.width(), layout.height());
        let head = layout.line(table.columns.iter().map(|column| column.head.as_str()), "columnheader", HEAD);
        let head = head.key("crew-viewer-table-head").fill(c.background).sticky_top(0.0);
        let count = table.rows.len();
        let lines = Rc::clone(table);
        let lines = col().key("crew-viewer-table-lines").w_full().pb(16.0).growth(GrowthSpec::default()).virtual_rows(
            count,
            height,
            |_: &State, at| at.to_string().into(),
            move |_: &State, at| match lines.rows.get(at) {
                Some(cells) => layout.line(cells.iter().map(String::as_str), "cell", CELL),
                None => row(),
            },
        );
        let content = col().w_full().min_w(width + 2.0 * side).px(side).child(head).child(lines);
        let rest = table.rest().map(|rest| {
            let rest = text(rest).key("crew-viewer-rest").font(self.look.small(400.0)).color(c.muted_foreground).wrap();
            row().w_full().shrink_by(0.0).px(side + SIDE).py(10.0).border_sides([1.0, 0.0, 0.0, 0.0], c.border).child(rest.min_w(0.0).shrink())
        });
        let area = scroll_area_xy(self.t, &format!("{}-table", self.open.page_key()), content);
        col().key("crew-viewer-table").role("table").w_full().grow(1.0).min_h(0.0).child(area).children(rest)
    }
}
