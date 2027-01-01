//! What a group's routine posted in its conversation: a line that names the routine, where the words of
//! a person would stand, and in Detailed the way to the instructions.

use model::crew_posts::{self, Kind, Post};
use model::crew_rooms::Message;
use rune::{El, col};

use crate::State;
use crate::crew::group_transcript::Page;
use crate::crew::talk::Look;
use crate::crew::transcript::{clock, post_marker};

/// None for what a person wrote.
pub(in crate::crew) fn marker(p: &Page, message: &Message) -> Option<El> {
    let by = message.routine.as_ref()?;
    let post = Post { kind: Kind::Routine, name: &by.name, body: &message.text };
    let look = p.look();
    let out = post_marker(p.s, look, &post, &message.id, &clock(message.at as f64), p.detailed());
    // The transcript names its entries itself, so the line keeps its own name inside.
    Some(col().w_full().py(if look.code { look.room() } else { 0.0 }).child(out))
}

/// The same in the chat of the teammate who answered, under the name of the group. `post` is the
/// group's message there, with the id `id`. None for what a person wrote, and while the group's
/// conversation is not known here.
pub(in crate::crew) fn in_chat(s: &State, look: Look, post: &Post<'_>, id: &str, time: &str) -> Option<El> {
    let own = crew_posts::turn_id(id)?;
    let message = s.crew_ui.rooms.groups.values().find_map(|group| {
        let turn = group.room.turns().find(|turn| turn.chat_turn_id.as_deref() == Some(own.as_str()))?;
        group.room.message(&turn.request_id)
    })?;
    let by = message.routine.as_ref()?;
    let post = Post { kind: Kind::Routine, name: &by.name, body: post.body };
    Some(post_marker(s, look, &post, id, time, s.crew.detailed))
}
