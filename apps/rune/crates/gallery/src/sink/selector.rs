//! The composer's agent and model panel in each of its states.

use std::rc::Rc;

use rune::{El, col, row};
use ui::composer::selector::samples::{self, Fields, Sample};
use ui::composer::selector::{SelectorHooks, selector_panel};

use super::cell;
use crate::{Ctx, State};

pub(super) fn hooks() -> SelectorHooks<State> {
    fn field(s: &mut State) -> &mut rune::TextEdit {
        &mut s.panel_filter
    }
    SelectorHooks {
        act: Rc::new(|_, _, _| {}),
        search_edit: Rc::new(field),
        api_key_edit: Rc::new(field),
        gateway_url_edit: Rc::new(field),
        gateway_key_edit: Rc::new(field),
        factory_key_edit: Rc::new(field),
    }
}

pub fn section(c: &Ctx) -> El {
    let colors = &c.t.colors;
    let mut out = row().w_full().flex_wrap().items_start().gap(24.0);
    for sample in Sample::ALL {
        let fields = Fields::of(sample);
        let mut spec = samples::spec(sample, &format!("sink-selector-{sample:?}"), &fields);
        spec.agent_icons = Some(&c.s.icons);
        let panel = selector_panel(c.t, &spec, &hooks(), &mut c.layer.borrow_mut());
        let surface = col().w(340.0).radius(12.0).fill(colors.popover).border(0.5, colors.border).child(panel);
        out = out.child(cell(c.t, sample.name(), surface));
    }
    out
}
