//! The prompts at the end of a chat's log, found without parsing the rest of it.

use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};

use memchr::memmem;

use super::{PersistedEventRecord, Result, SessionPersistence, MESSAGES_FILE};

/// Begins the type of a prompt and of what a person adds while an answer runs.
const TYPE: &[u8] = b"\"type\":\"user_";

impl SessionPersistence {
    /// What was sent to the agent of `session_id`, as far as it is in the last
    /// `most` bytes of its log, and how many bytes were read. It reads the disk.
    pub(crate) fn sent_prompts(
        &self,
        session_id: &str,
        most: u64,
    ) -> Result<(Vec<PersistedEventRecord>, u64)> {
        let storage_key = self.metadata(session_id)?.storage_key;
        let mut log = File::open(self.session_dir(&storage_key)?.join(MESSAGES_FILE))?;
        let size = log.metadata()?.len();
        let skipped = size.saturating_sub(most);
        log.seek(SeekFrom::Start(skipped))?;
        let mut log = BufReader::new(log);
        let mut line = Vec::new();
        let mut read = 0;
        if skipped > 0 {
            // It begins somewhere in the middle of a line.
            read += log.read_until(b'\n', &mut line)?;
        }
        let is_prompt = memmem::Finder::new(TYPE);
        let mut prompts = Vec::new();
        loop {
            line.clear();
            let length = log.read_until(b'\n', &mut line)?;
            if length == 0 {
                break;
            }
            read += length;
            if is_prompt.find(&line).is_none() {
                continue;
            }
            // The last line may still be written.
            if let Ok(record) = serde_json::from_slice::<PersistedEventRecord>(&line) {
                if matches!(record.type_.as_str(), "user_prompt" | "user_steer") {
                    prompts.push(record);
                }
            }
        }
        Ok((prompts, read as u64))
    }
}

#[cfg(test)]
#[path = "sent_prompts_tests.rs"]
mod tests;
