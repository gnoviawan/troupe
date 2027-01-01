//! `Avatar` and `MentionChip`: image/initial fallbacks, stable tinting, every presence colour,
//! paused dimming and the inline mention's neutral chip paint.

use rune::{row, Cx, El, Env, Image, Runtime};

use super::avatar::{fallback_fill, initials, Avatar, AvatarSize, AvatarStatus};
use crate::MentionChip;

struct S {
    image: Image,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    row()
        .padding(10.0)
        .gap(8.0)
        .child(
            Avatar::new("Nadia Lee")
                .size(AvatarSize::Px32)
                .status(AvatarStatus::NeedsYou)
                .build(t)
                .key("initials"),
        )
        .child(
            Avatar::new("Mia Chen")
                .size(AvatarSize::Px32)
                .image(s.image.clone())
                .status(AvatarStatus::Online)
                .build(t)
                .key("image"),
        )
}

fn paused_view(_: &(), _: &mut Cx<()>) -> El {
    let t = theme::tokens("termul", true);
    Avatar::new("Nadia Lee")
        .size(AvatarSize::Px32)
        .paused(true)
        .build(t)
}

fn statuses_view(_: &(), _: &mut Cx<()>) -> El {
    let t = theme::tokens("termul", true);
    let mut out = row().padding(10.0).gap(8.0);
    for status in AvatarStatus::ALL {
        out = out.child(
            Avatar::new(status.label())
                .size(AvatarSize::Px24)
                .status(status)
                .build(t)
                .key(status.label()),
        );
    }
    out
}

fn mention_view(s: &S, _: &mut Cx<S>) -> El {
    let t = theme::tokens("termul", true);
    row().padding(10.0).child(
        MentionChip::new("Mia Chen")
            .image(s.image.clone())
            .text_size(14.0)
            .build(t)
            .key("mention"),
    )
}

fn runtime<V: 'static>(state: V, view: fn(&V, &mut Cx<V>) -> El) -> Runtime<V> {
    let mut rt = Runtime::new(state, view, (360.0, 120.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn fixed_sizes_are_the_design_sizes() {
    let px: Vec<f32> = AvatarSize::ALL.into_iter().map(|size| size.px()).collect();
    assert_eq!(px, vec![14.0, 16.0, 20.0, 24.0, 32.0, 48.0, 72.0]);
}

#[test]
fn initials_come_from_the_first_two_words() {
    assert_eq!(initials("Nadia Lee"), "NL");
    assert_eq!(initials("mia chen"), "MC");
    assert_eq!(initials("Leo"), "L");
    assert_eq!(initials("  "), "?");
    assert_eq!(initials("Élodie Brontë"), "ÉB");
}

#[test]
fn initials_fill_is_stable_and_name_derived() {
    let t = theme::tokens("termul", true);
    assert_eq!(fallback_fill(t, "Mia Chen"), fallback_fill(t, "Mia Chen"));
    let names = [
        "Mia Chen",
        "Nadia Lee",
        "Leo",
        "Kopi Arunika",
        "Sofia Reyes",
    ];
    assert!(
        names
            .windows(2)
            .any(|pair| fallback_fill(t, pair[0]) != fallback_fill(t, pair[1])),
        "the stable hash should separate ordinary neighbouring crew names",
    );
}

#[test]
fn every_status_maps_to_a_semantic_token() {
    let t = theme::tokens("termul", true);
    let c = &t.colors;
    assert_eq!(AvatarStatus::Online.color(t), c.connection);
    assert_eq!(AvatarStatus::Working.color(t), c.primary);
    assert_eq!(AvatarStatus::NeedsYou.color(t), c.warning);
    assert_eq!(AvatarStatus::Paused.color(t), c.muted_foreground);
    assert_eq!(AvatarStatus::Offline.color(t), c.disabled_foreground);
}

#[test]
fn an_image_replaces_the_initials_fallback() {
    let mut rt = runtime(
        S {
            image: crate::test_image::png(),
        },
        view,
    );
    rt.frame(0.016);
    let elements = rt.elements();
    assert!(
        elements.iter().any(|e| e.text.as_deref() == Some("NL")),
        "the imageless portrait shows initials"
    );
    assert!(
        !elements.iter().any(|e| e.text.as_deref() == Some("MC")),
        "a ready image does not also draw initials"
    );
    let image = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("image"))
        .expect("the image avatar");
    assert_eq!(image.rect[2], 32.0);
    assert_eq!(image.rect[3], 32.0);
    assert_eq!(image.label.as_deref(), Some("Mia Chen, Online"));
    let initials = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("initials"))
        .expect("the initials avatar");
    assert_eq!(initials.label.as_deref(), Some("Nadia Lee, Needs you"));
}

#[test]
fn every_status_dot_is_drawn_in_its_token_colour() {
    let rt = runtime((), statuses_view);
    let t = theme::tokens("termul", true);
    let elements = rt.elements();
    for status in AvatarStatus::ALL {
        let ink = status.color(t);
        assert!(
            elements.iter().any(|e| e.fill == ink),
            "{} does not draw its status dot",
            status.label(),
        );
        let avatar = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(status.label()))
            .expect("the status avatar");
        let expected = format!("{}, {}", status.label(), status.label());
        assert_eq!(avatar.label.as_deref(), Some(expected.as_str()));
    }
}

#[test]
fn paused_dimming_fades_the_portrait_not_the_root() {
    let mut rt = runtime((), paused_view);
    for _ in 0..30 {
        rt.frame(0.05);
    }
    let elements = rt.elements();
    let letters = elements
        .iter()
        .find(|e| e.text.as_deref() == Some("NL"))
        .expect("the initials");
    assert!(
        (letters.opacity - 0.5).abs() < 0.03,
        "paused initials are dimmed: {}",
        letters.opacity
    );
}

#[test]
fn a_mention_chip_is_inline_sized_bold_and_neutral() {
    let rt = runtime(
        S {
            image: crate::test_image::png(),
        },
        mention_view,
    );
    let t = theme::tokens("termul", true);
    let elements = rt.elements();
    let chip = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("mention"))
        .expect("the chip");
    assert!(
        (chip.rect[3] - 14.0 * 1.4).abs() < 0.01,
        "the chip is 1.4em tall: {:?}",
        chip.rect
    );
    assert_eq!(
        chip.fill,
        t.colors.foreground.alpha(0.11),
        "the chip is a foreground tint"
    );
    assert_ne!(chip.fill, t.colors.primary);
    assert_ne!(chip.fill, t.colors.primary_fill);
    let name = elements
        .iter()
        .find(|e| e.text.as_deref() == Some("Mia Chen"))
        .expect("the name");
    let style = name
        .text_style
        .as_ref()
        .expect("the name has a resolved style");
    assert!(style.weight >= 600.0, "the name is bold: {}", style.weight);
    assert!(
        !elements.iter().any(|e| e.text.as_deref() == Some("MC")),
        "the image portrait does not draw initials"
    );
}
