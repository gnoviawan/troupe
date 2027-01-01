//! What the viewer is given: a file and what is known of it.

use model::crew_sources::Source;
use model::crew_viewer::{self as say, Shown};

/// A file for the viewer (`State::view_file`).
///
/// One that is asked for by ids is made with [`Handed::of`]; the rest is filled in as far as it is
/// known:
///
/// ```ignore
/// let row = Source::Made { id: made.id, mark: made.mark, item: None };
/// s.view_file(Handed { by, at, path, size: Some(made.size), ..Handed::of(&row, &made.name) });
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Handed {
    /// Where it may be, in the order to look: paths on the computer, or the one key of a file that
    /// is asked for by ids ([`Source::key`]).
    pub places: Vec<String>,
    pub name: String,
    /// The teammate it is from, where that is known. For a path it is the one in whose folder it is.
    pub by: Option<String>,
    /// When it last changed, or when it was sent, in milliseconds.
    pub at: Option<f64>,
    /// What it is, when the host looked into it. Its name says it otherwise.
    pub kind: Option<Shown>,
    /// Where on the computer a file is that is asked for by ids. The buttons that open it there need
    /// it, and nothing is read from it.
    pub path: Option<String>,
    /// In bytes, when that is known before it is asked for.
    pub size: Option<u64>,
}

impl Handed {
    pub(crate) fn of(source: &Source, name: &str) -> Self {
        Self { places: vec![source.key()], name: name.to_owned(), ..Self::default() }
    }

    /// The ids it is asked for by. None for one with a path.
    pub(super) fn source(&self) -> Option<Source> {
        self.places.first().and_then(|place| Source::of_key(place))
    }

    pub(super) fn shown(&self) -> Shown {
        let shown = self.kind.unwrap_or_else(|| say::shown(&self.name));
        // The computer gives a browser only what a teammate made, by its ids.
        let is_made = matches!(self.source(), Some(Source::Made { .. }));
        if shown == Shown::Page && !is_made { Shown::Text } else { shown }
    }
}
