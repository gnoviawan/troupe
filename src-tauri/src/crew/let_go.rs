//! What a let-go member leaves behind: when it was let go, and why its id is
//! not handed out again.

use super::home::{let_go_stamp, parked_name_blocks, LET_GO_DIR};
use super::model::{CrewError, CrewState, MemberId};
use super::store::{io_error, now_ms, CrewStore};
use super::view::CrewView;

/// The largest `-<n>` a refused rehire suggests.
const MAX_ID_SUFFIX: u32 = 99;

impl CrewStore {
    /// When `id` was last let go (epoch ms), or `None` without proof of it.
    /// Proof is a let-go folder name of exactly this id (see
    /// [`let_go_stamp`]), on disk or in the record. There is none for a
    /// member on the crew, nor when the record was missing, damaged or
    /// read-only at boot: a member it does not name may still exist.
    #[must_use]
    pub fn let_go_at(&self, id: &MemberId) -> Option<u64> {
        if !self.whole {
            return None;
        }
        let state = self.state();
        if state.member(id.as_str()).is_some() {
            return None;
        }
        let kept = state
            .retained_chats
            .iter()
            .filter(|kept| kept.member_id == id.as_str())
            .filter_map(|kept| kept.home.clone());
        let moving = state
            .pending_moves
            .iter()
            .filter(|moving| moving.id == id.as_str())
            .filter_map(|moving| moving.to.strip_prefix(LET_GO_DIR)?.strip_prefix('/'))
            .map(str::to_string);
        let now = now_ms();
        self.homes
            .parked_names()
            .unwrap_or_default()
            .into_iter()
            .chain(kept)
            .chain(moving)
            .filter_map(|name| let_go_stamp(id, &name))
            // A stamp from a clock that ran ahead dates nothing.
            .filter(|at| *at <= now)
            .max()
    }

    /// [`Self::let_go`], and the time (epoch ms) before which everything
    /// made for `id` belonged to a hire that is over. `None` when neither
    /// this call nor an earlier one is known to have let the member go. A
    /// write that landed but was not synced answers an error and a time.
    pub fn let_go_dated(&self, id: &str) -> (Result<CrewView, CrewError>, Option<u64>) {
        let hired_at = || self.state().member(id).map(|member| member.created_at);
        let before = hired_at();
        let result = self.let_go(id);
        // Taken before the second look, so a later hire is never older.
        let now = now_ms();
        let ended = match (before, hired_at()) {
            (Some(_), None) => Some(now),
            // Let go and hired again since: what the new hire made is newer.
            (Some(old), Some(new)) => (old != new).then_some(new),
            (None, _) => MemberId::parse(id).ok().and_then(|id| self.let_go_at(&id)),
        };
        (result, ended)
    }

    /// Refuse to hire `id` while anything an earlier hire with that id left
    /// can still name it: a let-go chat, a home folder move in progress or a
    /// parked folder. A chat, a saved launch or a role read of that hire
    /// holds the path `crew/<id>/`; with the id never handed out again, that
    /// path is the parked folder or nothing, never a later hire's home. The
    /// refusal names a free id to hire instead.
    pub(super) fn refuse_a_let_go_id(
        &self,
        id: &MemberId,
        state: &CrewState,
    ) -> Result<(), CrewError> {
        let mut parked = self
            .homes
            .parked_names()
            .map_err(|error| io_error("listing the let-go folders", &error))?;
        parked.extend(
            state
                .retained_chats
                .iter()
                .filter_map(|kept| kept.home.clone()),
        );
        parked.extend(state.pending_moves.iter().map(|moving| {
            moving
                .to
                .strip_prefix(LET_GO_DIR)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(&moving.to)
                .to_string()
        }));
        let left_by_a_let_go = |id: &MemberId| {
            state
                .retained_chats
                .iter()
                .any(|kept| kept.member_id == id.as_str())
                || state
                    .pending_moves
                    .iter()
                    .any(|moving| moving.id == id.as_str())
                || parked.iter().any(|name| parked_name_blocks(id, name))
        };
        if !left_by_a_let_go(id) {
            return Ok(());
        }
        let free = (2..=MAX_ID_SUFFIX)
            .filter_map(|n| MemberId::parse(&format!("{id}-{n}")).ok())
            .find(|free| state.member(free.as_str()).is_none() && !left_by_a_let_go(free));
        let instead = free.map_or_else(
            || "; hire with another id".to_string(),
            |free| format!("; hire as {free}"),
        );
        Err(CrewError::Invalid(format!(
            "{id} was let go and its chat or folder still uses that id{instead}"
        )))
    }
}
