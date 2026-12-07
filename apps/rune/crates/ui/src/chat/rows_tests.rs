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
