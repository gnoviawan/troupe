//! Where a crew member proposed a routine: the chat and the turn whose answer
//! it is part of. Ids only, never what was said there.

use rusqlite::params;
use troupe_protocol::ws::CrewNoteFrom;

use super::{get_live, AutomationStore, StoreError, StoreResult};
use crate::automation::model::{Automation, AutomationId};

impl AutomationStore {
    /// Writes only the link: the revision, the approval and `updated_at` stay
    /// as they are, like with [`AutomationStore::set_layout`].
    pub fn set_suggested_in(
        &self,
        id: &AutomationId,
        from: &CrewNoteFrom,
    ) -> StoreResult<Automation> {
        let db = self.conn()?;
        db.execute(
            "UPDATE automation SET suggested_in_json = ?1 WHERE id = ?2 AND deleted_at IS NULL",
            params![serde_json::to_string(from)?, id.as_str()],
        )?;
        get_live(&db, id)?.ok_or_else(|| StoreError::NotFound(id.to_string()))
    }
}
