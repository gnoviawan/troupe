//! `{{` suggestions under a template field (`TemplateField` in `fields.tsx`).

use model::automations::Graph;
use model::automations::template_scope::{self, Suggestion};
use rune::{El, TextEdit, col, text};
use theme::Tokens;
use ui::type_::TEXT_XS;

use crate::State;

pub const PROMPT_HELP: &str = "Type {{ to insert a value from an earlier step.";

/// The help line under an agent prompt, then any suggestions for the open hole.
pub fn prompt_help(t: &Tokens, graph: &Graph, id: &str, edit: &TextEdit) -> El {
    let mut col = col().w_full().gap(4.0).child(
        text(PROMPT_HELP.to_owned())
            .font(TEXT_XS)
            .color(t.colors.muted_foreground),
    );
    col = col.child(list(t, graph, id, edit, prompt_lens));
    col
}

fn prompt_lens(s: &mut State) -> &mut TextEdit {
    &mut s
        .session.automations
        .editor
        .as_mut()
        .expect("the editor is open")
        .fields
        .b
}

fn url_lens(s: &mut State) -> &mut TextEdit {
    &mut s
        .session.automations
        .editor
        .as_mut()
        .expect("the editor is open")
        .fields
        .a
}

/// Suggestions for the HTTP URL field.
pub fn url_suggestions(t: &Tokens, graph: &Graph, id: &str, edit: &TextEdit) -> El {
    list(t, graph, id, edit, url_lens)
}

fn list(
    t: &Tokens,
    graph: &Graph,
    id: &str,
    edit: &TextEdit,
    lens: fn(&mut State) -> &mut TextEdit,
) -> El {
    let Some((start, query)) = template_scope::open_hole(&edit.text, edit.focus) else {
        return col();
    };
    let scope = template_scope::scope(graph, id);
    let matched = template_scope::match_suggestions(&scope, &query);
    let mut box_ = col()
        .key("automation-template-suggestions")
        .w_full()
        .gap(2.0)
        .padding(4.0)
        .radius(8.0)
        .border(1.0, t.colors.border)
        .fill(t.colors.popover);
    for (index, item) in matched.iter().enumerate() {
        let path = item.path.clone();
        box_ = box_.child(suggestion_row(t, item, index, start, path, lens));
    }
    if matched.is_empty() {
        return col();
    }
    box_
}

fn suggestion_row(
    t: &Tokens,
    item: &Suggestion,
    index: usize,
    start: usize,
    path: String,
    lens: fn(&mut State) -> &mut TextEdit,
) -> El {
    let label = format!("{}  {}", item.path, item.detail);
    rune::row()
        .key(format!("automation-template-suggestion-{index}"))
        .role("button")
        .label(item.path.clone())
        .w_full()
        .h(28.0)
        .px(8.0)
        // Concentric with the 8 px popover box over its 4 px padding.
        .radius(4.0)
        .items_center()
        .hover(t.colors.foreground.alpha(ui::overlay::menu::MENU_HIGHLIGHT))
        .press(t.colors.foreground.alpha(ui::overlay::menu::MENU_PICKED))
        .child(
            text(label)
                .font(TEXT_XS)
                .color(t.colors.foreground)
                .truncate(),
        )
        .on_press(move |s: &mut State| {
            let edit = lens(s);
            let (next, caret) = template_scope::fill_hole(&edit.text, edit.focus, start, &path);
            edit.text = next;
            edit.focus = caret;
            edit.anchor = caret;
            s.automation_commit_fields();
        })
}
