//! The blocks of a prompt as the transcript records them.

use agent_client_protocol::v1::schema::ContentBlock;

use crate::acp::vendor::opencode::CONTEXT_META;

/// `blocks` without the `troupe/context` mark, which is for the agent's
/// adapter alone.
pub(crate) fn recorded(mut blocks: Vec<ContentBlock>) -> Vec<ContentBlock> {
    for block in &mut blocks {
        let meta = match block {
            ContentBlock::Text(b) => &mut b.meta,
            ContentBlock::Image(b) => &mut b.meta,
            ContentBlock::Audio(b) => &mut b.meta,
            ContentBlock::ResourceLink(b) => &mut b.meta,
            ContentBlock::Resource(b) => &mut b.meta,
            _ => continue,
        };
        if let Some(map) = meta {
            if map.remove(CONTEXT_META).is_some() && map.is_empty() {
                *meta = None;
            }
        }
    }
    blocks
}
