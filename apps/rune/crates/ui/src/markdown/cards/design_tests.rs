//! Cards keep Troupe's own rules (`docs/design`) whatever a program asks for: words and targets a
//! finger can use, and colours that read in every theme.

use super::standard::VISIT;
use super::*;
use crate::pointer::sync_coarse;

/// A finger, until the test ends.
struct Finger;

impl Finger {
    fn down() -> Finger {
        sync_coarse(true);
        Finger
    }
}

impl Drop for Finger {
    fn drop(&mut self) {
        sync_coarse(false);
    }
}

const KIT: &str = r#"root = Card([Title("Trip", "sm"), Text("Small print", "xs"), Caption("As of today"), Label("Pick"), badges, link, list, more, days, go, fold, note])
badges = Row([Badge("Early", "info"), Badge("Late", "purple")])
link = Link("Read more", "https://example.com/a")
list = List(["First", "Second"], "number")
more = Popover("What is this?", ["A trip."])
days = RadioGroup($days, ["1", "2"], "Days", "pills")
$days = "1"
go = Row([Button("Go"), IconButton("plus", Action([@Set($days, "2")]), "Add"), IconButton("minus", Action([@Set($days, "1")]), "Less", "ghost")])
fold = Pressable([Text("Whole tile")], Action([@Set($days, "2")]), true)
note = Checkbox($coat, "Pack a coat")
$coat = false"#;

const REPORT: &str = r#"root = Card([head, call, steps, lines, asks, tags], [{title: "The paper", url: "https://example.com/p"}])
head = InlineHeader("Findings", "From three runs")
call = Callout("info", "Note", "It was quick.")
steps = Steps([StepsItem("Open", "The door"), StepsItem("Close", "It again")])
lines = ListBlock([ListItem("One", "The first", null, "Open", Action([@ToAssistant("One")]))], "number", "small")
asks = FollowUpBlock([FollowUpItem("And then?")])
tags = Stack([Tag("New", null, "sm", "info"), Tag("Plain")], "row")"#;

/// What is pressed, or opens something.
const PRESSED: [&str; 7] = ["button", "radio", "checkbox", "switch", "link", "tab", "combobox"];

/// Words a card does not size: the reply's own around it, and the labels of the app's `Button`.
const OTHERS: [&str; 5] = ["Before.", "After.", "Go", "Book", "Skip"];

#[test]
fn a_finger_gets_words_it_can_read_and_targets_it_can_hit() {
    let _finger = Finger::down();
    for program in [KIT, REPORT, VISIT] {
        let rt = open(S { reply: fence(program), ..S::default() }, 340.0);
        assert!(is_card(&rt) && !says(&rt, BROKEN_NOTE), "{:?}", texts(&rt));
        let mut targets = 0;
        let mut small = Vec::new();
        for e in rt.elements().into_iter().filter(|e| !e.exiting) {
            let h = e.rect[3];
            // 15 px words stand on a 24 px line; 12 and 14 px ones on 16 and 20.
            if let Some(words) = e.text.as_ref().filter(|words| !OTHERS.contains(&words.as_str()) && h < 23.5) {
                small.push(format!("{words:?} is {h} tall"));
            }
            if PRESSED.contains(&e.role) {
                targets += 1;
                if h < 43.5 {
                    small.push(format!("{} {:?} is {h} tall", e.role, e.label));
                }
            }
        }
        assert!(small.is_empty(), "{small:#?}");
        assert!(targets > 2, "{targets} targets");
    }
}

#[test]
fn a_mouse_keeps_the_dense_scale() {
    let rt = drawn(KIT);
    assert_eq!([rect(&rt, "Small print")[3], rect(&rt, "Pick")[3]], [16.0, 20.0]);
}

#[test]
fn every_named_colour_reads_as_words_in_every_theme() {
    use super::super::paint;
    use crate::paint::{contrast, readable};
    let names = ["ink", "muted", "faint", "info", "success", "warning", "danger", "purple", "pink", "chart1", "chart2", "chart3", "chart4", "chart5", "chart6", "#ffff00", "navy"];
    for t in theme::all() {
        for name in names {
            let ink = readable(paint::ink(t, name).expect("a colour"), t.colors.card);
            let ratio = contrast(ink, t.colors.card);
            assert!(ratio >= 4.5, "{name} on {}: {ratio}", t.name);
        }
    }
}

#[test]
fn a_shape_filled_with_surface_is_a_tint_its_label_reads_on() {
    use super::super::paint;
    use crate::paint::contrast;
    for t in theme::all() {
        let filled = |name| paint::filling(t, name).expect("a colour");
        let (tint, card) = (filled("surface"), t.colors.card);
        let mix = |over: f32, under: f32| over * tint.a + under * (1.0 - tint.a);
        let shown = rune::Color { r: mix(tint.r, card.r), g: mix(tint.g, card.g), b: mix(tint.b, card.b), a: 1.0 };
        let ratio = contrast(t.colors.foreground, shown);
        assert!(ratio >= 4.5, "{}: {ratio}", t.name);
        assert_eq!(filled("surface-strong"), t.colors.muted, "the theme's own pair");
        assert_eq!(filled("info"), paint::ink(t, "info").expect("a colour"), "the others keep their own");
    }
}
