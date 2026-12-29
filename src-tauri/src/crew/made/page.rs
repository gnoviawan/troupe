//! Which file under an answer is a web page. `crate::html_preview::alone` opens
//! nothing else in a browser.

use super::Kind;
use crate::crew::CrewStore;
use crate::media_bytes::{MediaErrorCode, MediaReadError};

impl CrewStore {
    /// The name of the file of the row `id`, or of the file `item` of a row for
    /// many, when it is a web page.
    pub(crate) fn made_page(&self, id: &str, item: Option<u32>) -> Result<String, MediaReadError> {
        let rows = self.made.rows(|record, _| record.id == id);
        let row = rows.first().map(|(record, _)| record);
        let file = row.and_then(|record| match item {
            None => record.file(),
            Some(item) => record.many()?.files.get(item as usize),
        });
        let file =
            file.ok_or_else(|| MediaReadError::new(MediaErrorCode::NotFound, "file not found"))?;
        if file.kind == Kind::Page && file.fits {
            return Ok(file.name());
        }
        let says = "this is no web page";
        Err(MediaReadError::new(MediaErrorCode::UnsupportedMedia, says))
    }
}
