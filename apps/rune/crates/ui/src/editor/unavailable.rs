//! `UnsupportedFileView` (`UnsupportedFileView.tsx`): a file the editor cannot show as text.

use rune::{El, col, row, text};
use theme::Tokens;

use crate::type_::sans;

/// `UnsupportedFileView`: the file's name, why it shows no text, Show in File Manager when
/// `reveal` is set and the file is not missing (`isTauriContext() && reason !== 'missing'`),
/// and Copy Path.
pub(crate) fn unavailable<S: 'static>(t: &'static Tokens, path: &str, why: &model::editor::Unavailable, reveal: Option<fn(&mut S, &str)>) -> El {
    let c = &t.colors;
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
    let mut lines = col()
        .items_center()
        .gap(4.0)
        .child(text(name).font(sans(14.0, 500.0, 20.0)).color(c.foreground))
        .child(text(why.headline()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    if let Some(detail) = why.detail() {
        lines = lines.child(text(detail).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground));
    }
    let copied = path.to_owned();
    let mut buttons = row().gap(8.0).items_center();
    if let Some(reveal) = reveal.filter(|_| !matches!(why, model::editor::Unavailable::Missing)) {
        let shown = path.to_owned();
        buttons = buttons.child(
            crate::Button::new("Show in File Manager")
                .variant(crate::ButtonVariant::Outline)
                .size(crate::ButtonSize::Sm)
                .icon(&theme::icons::FOLDER_OPEN)
                .build(t)
                .key("editor-reveal")
                .on_press(move |s: &mut S| reveal(s, &shown)),
        );
    }
    col()
        .key(format!("editor-unavailable-{path}"))
        .grow(1.0)
        .w_full()
        .center()
        .gap(12.0)
        .px(24.0).py(24.0)
        .child(rune::icon(theme::icons::named("FileQuestion").unwrap_or(&theme::icons::FILE_DIFF), 32.0).color(c.muted_foreground))
        .child(lines)
        .child(
            buttons.child(
                crate::Button::new("Copy Path")
                    .variant(crate::ButtonVariant::Ghost)
                    .size(crate::ButtonSize::Sm)
                    .icon(&theme::icons::COPY)
                    .build(t)
                    .key("editor-copy-path")
                    .on_press(move |_s: &mut S, tx: &mut rune::Tx| tx.copy(copied.clone())),
            ),
        )
}
