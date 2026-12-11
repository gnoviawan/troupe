use std::rc::Rc;

use crate::composer::Pill;
use crate::markdown::{Hooks, LinkChipView};

use super::super::user_chips::{Inline, inline};

#[test]
fn urls_inside_composer_pill_labels_are_not_link_chips() {
    let pill = Pill::File { display: "https://inside-pill.dev/file".into(), abs_path: "/tmp/file".into() };
    let display = format!("{} https://outside.dev/ok", pill.token());
    let mut hooks = Hooks::<()>::default();
    hooks.link_chips = Some(Rc::new(|url, _| {
        Some(LinkChipView { label: format!("chip {url}"), icon: None })
    }));
    let Inline { text: shown, links, .. } = inline(theme::tokens("termul", true), &display, &hooks);
    assert_eq!(shown, "https://inside-pill.dev/file chip https://outside.dev/ok");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].url, "https://outside.dev/ok");
}

#[test]
fn user_bubble_chip_labels_truncate_near_reacts_48_columns() {
    let long = "a".repeat(80);
    let mut hooks = Hooks::<()>::default();
    hooks.link_chips = Some(Rc::new(move |_, _| {
        Some(LinkChipView { label: long.clone(), icon: None })
    }));
    let Inline { text: shown, links, .. } = inline(theme::tokens("termul", true), "https://outside.dev/ok", &hooks);
    assert_eq!(shown, format!("{}…", "a".repeat(47)));
    assert_eq!(shown.chars().count(), 48);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].range.end, shown.len());
}

/// `layoutTurnSteps`: a tool call between two dispatches does not split their group; narration
/// does, and each run keeps its first item's seat.
#[test]
fn dispatches_group_across_tool_calls_and_split_at_narration() {
    use super::super::timeline::Item;
    use super::{Slot, layout};
    // Tools 0, 2, 4 and 6 are dispatches; 1 and 3 plain calls.
    let items = vec![
        Item::Tool(0),
        Item::Tool(1),
        Item::Tool(2),
        Item::Thoughts(vec![0]),
        Item::Tool(3),
        Item::Message(1),
        Item::Tool(4),
        Item::Switch(0),
        Item::Tool(6),
    ];
    let slots = layout(&items, |n| n % 2 == 0);
    assert_eq!(
        slots,
        vec![
            Slot::Group(vec![0, 2]),
            Slot::Run(vec![&items[1], &items[3], &items[4]]),
            Slot::Step(&items[5]),
            Slot::Group(vec![4]),
            Slot::Group(vec![6]),
        ]
    );
}
