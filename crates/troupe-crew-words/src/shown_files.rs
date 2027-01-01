//! The files a waiting request would send, as the host looked at them, and what its card says of one
//! that it can't show. Nothing here opens a file: a card has the bytes from the host by the ids.

use serde::Deserialize;

use crate::requests::ApprovalRequest;

/// The host's code for a yes that did not count because a file is another one by now. The request
/// waits on, with the new file.
pub const FILE_CHANGED: &str = "CREW_FILE_CHANGED";
/// The same because a file that was shown can't be read any more.
pub const FILE_UNREADABLE: &str = "CREW_FILE_UNREADABLE";

/// The most letters of an address or a place on a card.
const PLACE: usize = 90;
/// How many of them are its end, where the name is.
const PLACE_END: usize = 30;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FileKind {
    /// Also a film, which the host never shows.
    Picture,
    Pdf,
    #[default]
    #[serde(other)]
    File,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FileState {
    /// The host still looks.
    Reading,
    /// The host hands out its bytes for as long as the request waits.
    Ready,
    /// It is on the internet, where the host does not look.
    Online,
    TooBig,
    /// No picture and no PDF. Its name says what goes along.
    NameOnly,
    /// Also a state that a newer host added: the person has to look for themselves.
    #[default]
    #[serde(other)]
    Unreadable,
}

/// One file of a request.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RequestFile {
    /// It never stands for other bytes: a file that was changed comes back under a new one.
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: FileKind,
    #[serde(default)]
    pub state: FileState,
    #[serde(default)]
    pub size: Option<u64>,
    /// It took the place of the one that was here first.
    #[serde(default)]
    pub changed: bool,
    /// Where the person finds one that can't be shown. None when that may hold a secret.
    #[serde(default)]
    pub at: Option<String>,
}

impl RequestFile {
    /// Whether the card has a frame for it, from the first moment.
    #[must_use]
    pub fn has_frame(&self) -> bool {
        self.state != FileState::NameOnly
    }

    /// The card can't show it, so whoever says yes has to look elsewhere first.
    #[must_use]
    pub fn is_out_of_sight(&self) -> bool {
        matches!(self.state, FileState::Unreadable | FileState::Online | FileState::TooBig)
    }

    #[must_use]
    pub const fn noun(&self) -> &'static str {
        match self.kind {
            FileKind::Picture => "picture",
            FileKind::Pdf => "PDF",
            FileKind::File => "file",
        }
    }

    /// Where it is, without the "https://".
    #[must_use]
    pub fn whole_place(&self) -> Option<&str> {
        let at = self.at.as_deref().map(str::trim).filter(|at| !at.is_empty())?;
        Some(["https://", "file://"].iter().find_map(|scheme| at.strip_prefix(scheme)).unwrap_or(at))
    }

    /// The same in a sentence: a long one without its middle.
    #[must_use]
    pub fn place(&self) -> Option<String> {
        let at = self.whole_place()?;
        let letters = at.chars().count();
        if letters <= PLACE {
            return Some(at.to_owned());
        }
        let start: String = at.chars().take(PLACE - PLACE_END - 1).collect();
        let end: String = at.chars().skip(letters - PLACE_END).collect();
        Some(format!("{start}…{end}"))
    }

    /// The address to open, for one that is on the internet.
    #[must_use]
    pub fn address(&self) -> Option<&str> {
        self.at.as_deref().filter(|_| self.state == FileState::Online)
    }

    /// Why the card can't show it, and what to do. None for one it shows.
    #[must_use]
    pub fn trouble(&self) -> Option<String> {
        const LOOK: &str = "Look at it before you say yes.";
        let noun = self.noun();
        Some(match (self.state, self.place()) {
            (FileState::Unreadable, _) => self.not_read(),
            (FileState::Online, Some(at)) => format!("This {noun} is on the internet: {at}. {LOOK}"),
            (FileState::Online, None) => format!("This {noun} is on the internet. {LOOK}"),
            (FileState::TooBig, Some(at)) => format!("This {noun} is too big to show here. It is at {at}."),
            (FileState::TooBig, None) => format!("This {noun} is too big to show here. {LOOK}"),
            (FileState::Reading | FileState::Ready | FileState::NameOnly, _) => return None,
        })
    }

    /// For one that can't be read, by the host or here.
    #[must_use]
    pub fn not_read(&self) -> String {
        format!("This {} could not be read. Look at it before you say yes.", self.noun())
    }

    /// For one that takes longer than a moment to come.
    #[must_use]
    pub fn still_coming(&self) -> String {
        format!("This {} is still on its way.", self.noun())
    }

    /// For the new one, in place of the one that was changed. A yes that was given for the old one did
    /// not count.
    #[must_use]
    pub fn new_words(&self) -> Option<String> {
        let says = || format!("The {} was changed after it came here. This is the new one. Look at it and answer again.", self.noun());
        (self.changed && self.state == FileState::Ready).then(says)
    }
}

impl ApprovalRequest {
    /// The files that have a frame on the card.
    pub fn framed(&self) -> impl Iterator<Item = &RequestFile> {
        self.files.iter().filter(|file| file.has_frame())
    }

    /// Something goes along that the card can't show. The opposite says nothing about the request.
    #[must_use]
    pub fn hides_a_file(&self) -> bool {
        self.more_files > 0 || self.files.iter().any(RequestFile::is_out_of_sight)
    }

    /// Over the buttons, what no frame can say: "4 pictures. You have seen 1.", and that a file whose
    /// contents the card doesn't show is another one now, or a yes that didn't count for it would seem
    /// lost.
    #[must_use]
    pub fn seen_words(&self, seen: usize) -> Option<String> {
        let framed: Vec<&RequestFile> = self.framed().collect();
        let alike = framed.windows(2).all(|two| two[0].kind == two[1].kind);
        let several = framed.first().filter(|_| framed.len() > 1).map(|first| {
            let noun = if alike { first.noun() } else { "file" };
            format!("{} {noun}s. You have seen {seen}.", framed.len())
        });
        let rest = match self.more_files {
            0 => None,
            1 => Some("One more file is not shown here.".to_owned()),
            more => Some(format!("{more} more files are not shown here.")),
        };
        let said: Vec<String> = [self.changed_unseen(), several, rest].into_iter().flatten().collect();
        (!said.is_empty()).then(|| said.join(" "))
    }

    fn changed_unseen(&self) -> Option<String> {
        let is_one = |file: &&RequestFile| file.changed && matches!(file.state, FileState::NameOnly | FileState::TooBig);
        let changed: Vec<&RequestFile> = self.files.iter().filter(is_one).collect();
        match changed[..] {
            [] => None,
            [file] => Some(format!("{} was changed after it came here. Look at it and answer again.", file.name)),
            _ => Some(format!("{} files were changed after they came here. Look at them and answer again.", changed.len())),
        }
    }

    /// "Goes along" and the names, for a card that does not have the call itself.
    pub(crate) fn files_fact(&self) -> Option<(String, String)> {
        let mut names: Vec<String> = self.files.iter().map(|file| file.name.clone()).collect();
        if self.more_files > 0 {
            names.push(format!("and {} more", self.more_files));
        }
        let label = match self.files.len() + self.more_files {
            0 => return None,
            1 => "Goes along".to_owned(),
            many => format!("Goes along ({many})"),
        };
        Some((label, names.join(", ")))
    }

    /// The yes for a card that leaves something for the person to look at elsewhere.
    #[must_use]
    pub fn anyway(&self) -> &'static str {
        self.verb().anyway()
    }
}

#[cfg(test)]
#[path = "shown_files_tests.rs"]
mod tests;
