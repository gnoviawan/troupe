//! `crew-addresses.json`: what is known, as a start finds it and as it is saved.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::table::Row;
use crate::acp::atomic_file;
use crate::crew::check::{Address, AddressKind, Source};

pub(super) const FILE_NAME: &str = "crew-addresses.json";
const VERSION: u32 = 1;

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Saved {
    version: u32,
    /// The saved talks were read to the end, so they never are again.
    #[serde(default)]
    pub(super) talks_read: bool,
    #[serde(default)]
    pub(super) known: Vec<Row<Entry>>,
    /// With the day each was last heard ([`super::day`]).
    #[serde(default)]
    pub(super) parties: Vec<Row<u64>>,
    /// What members put into calls themselves, with the day it was last heard.
    #[serde(default)]
    pub(super) own: Vec<Row<u64>>,
    /// The last day on which some of that could not be noted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) own_missed: Option<u64>,
    #[serde(default)]
    pub(super) yeses: Vec<Yes>,
    /// What a person took out of the list while the saved talks are still to be
    /// read. Empty after that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) kept_out: Vec<Row<()>>,
}

/// What every version of the file has.
#[derive(Deserialize)]
struct Version {
    version: u32,
}

/// An address the user wrote or something went to.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    pub(super) kind: AddressKind,
    /// `None` for a phone number and an account until something goes there: a
    /// number that the user typed can be a code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) text: Option<Text>,
    pub(super) how: How,
    /// The last time, epoch ms.
    pub(super) at: u64,
    /// The first time.
    #[serde(default)]
    pub(super) since: u64,
    /// The groups it is from, when it is from nowhere else. Only those that
    /// keep to themselves count: `crew/private.rs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) only_in: Vec<String>,
    /// It may be a secret or a short code, so it never gets into the file.
    #[serde(skip)]
    pub(super) stays_here: bool,
}

impl Entry {
    pub(super) fn address(&self) -> Option<Address> {
        self.text.as_ref().map(|text| Address {
            kind: self.kind,
            key: text.key.clone(),
            shown: text.shown.clone(),
        })
    }
}

impl Row<Entry> {
    /// The same address again. What went there keeps how it was written then.
    pub(super) fn with(self, new: Self) -> Self {
        let went = [self.value.how, new.value.how].contains(&How::Went);
        let at = self.value.at.max(new.value.at);
        let since = self.value.since.min(new.value.since);
        let mut only_in = self.value.only_in.clone();
        if only_in.is_empty() || new.value.only_in.is_empty() {
            only_in.clear();
        } else {
            only_in.extend(new.value.only_in.clone());
            only_in.sort();
            only_in.dedup();
        }
        let mut row = if new.value.text.is_none() && self.value.text.is_some() {
            self
        } else {
            new
        };
        row.value.how = if went { How::Went } else { How::Wrote };
        row.value.at = at;
        row.value.since = since;
        row.value.only_in = only_in;
        row
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Text {
    pub(super) key: String,
    pub(super) shown: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum How {
    Wrote,
    Went,
}

/// How often the user allowed something to a new address of one source.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Yes {
    pub(super) source: Source,
    pub(super) count: u32,
    pub(super) at: u64,
}

#[derive(Default)]
pub(super) struct Found {
    pub(super) saved: Saved,
    /// There is a file that cannot be used and has no copy, or one of a newer
    /// Troupe, so it stays as it is and nothing is saved.
    pub(super) stays: bool,
}

/// A file that cannot be used never keeps the crew from opening.
pub(super) fn load(path: &Path) -> Found {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Found::default(),
        Err(error) => {
            log::warn!("[crew] the known addresses could not be read: {error}");
            return Found {
                stays: true,
                ..Found::default()
            };
        }
    };
    let version = serde_json::from_slice::<Version>(&bytes).map(|found| found.version);
    match (version, serde_json::from_slice::<Saved>(&bytes)) {
        (Ok(version), _) if version > VERSION => {
            log::warn!(
                "[crew] the known addresses are of a newer version, so they are left alone and nothing is saved"
            );
            return Found {
                stays: true,
                ..Found::default()
            };
        }
        (Ok(VERSION), Ok(saved)) => {
            return Found {
                saved,
                stays: false,
            };
        }
        _ => {}
    }
    let copy = atomic_file::backup_corrupt(path, &bytes);
    match &copy {
        Ok(_) => log::warn!(
            "[crew] the known addresses cannot be used; they were copied aside and start anew"
        ),
        Err(error) => log::warn!(
            "[crew] the known addresses cannot be used or copied aside, so nothing is saved: {error}"
        ),
    }
    Found {
        stays: copy.is_err(),
        ..Found::default()
    }
}

pub(super) fn write(path: &Path, mut saved: Saved) -> io::Result<()> {
    saved.version = VERSION;
    let bytes = serde_json::to_vec(&saved).map_err(io::Error::other)?;
    atomic_file::replace_private(path, &bytes)
}
