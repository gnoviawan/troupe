package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.feature.chat.work.SubagentStatus
import dev.usetroupe.android.feature.chat.work.readableOutput
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * A subagent's own chat, cut out of its parent chat's transcript. The PWA builds its subagent panel
 * the same way, from the parent session only, with no frame of its own (`SubagentPanel.tsx`):
 * - the opening task is the host's record `prompt` (`_meta["termul/subagent"]`,
 *   `src-tauri/src/acp/subagents/mod.rs` `prompt`);
 * - its steps are the tool calls stamped `_meta.claudeCode.parentToolUseId` with the dispatch id
 *   (`subagentChildCalls`, `subagent-strip.ts`), and theirs in turn for a nested subagent;
 * - its words are the text the host routed onto the dispatch card ([TranscriptItem.ToolCall.subagentText]),
 *   or the result the dispatch returned.
 *
 * The result renders with the main chat's composables: one user message, one turn of work, one reply.
 */
object SubagentLens {
    data class Lens(val title: String, val model: TranscriptModel)

    /**
     * The subagent dispatched by [dispatchId] in [parent], or null when the chat does not hold it.
     * It runs exactly when its row in the parent says Running ([WorkMapping.subagentStatusIn]).
     */
    fun of(parent: TranscriptModel, dispatchId: String, agentLive: Boolean): Lens? {
        val dispatch = parent.items.firstOrNull { it is TranscriptItem.ToolCall && it.toolCallId == dispatchId }
            as? TranscriptItem.ToolCall ?: return null
        val record = record(dispatch.meta)
        val title = record?.text("title") ?: dispatch.title.ifBlank { "Subagent" }
        val running = WorkMapping.toolCalls(parent).firstOrNull { it.toolCallId == dispatchId }
            ?.let { WorkMapping.subagentStatusIn(parent, it, agentLive) == SubagentStatus.Running } == true
        val task = record?.text("prompt") ?: (dispatch.rawInput as? JsonObject)?.text("prompt") ?: title

        val owned = mutableSetOf(dispatchId)
        val calls = ArrayList<TranscriptItem.ToolCall>()
        // Items are in log order, so a nested dispatch is owned before its own calls arrive.
        for (item in parent.items) {
            if (item !is TranscriptItem.ToolCall || item.toolCallId == dispatchId) continue
            if (parentToolUseId(item.meta) in owned) {
                calls += item
                owned += item.toolCallId
            }
        }
        val reply = dispatch.subagentText?.ifBlank { null } ?: readableOutput(dispatch.rawOutput).ifBlank { null }
        val lastSeq = calls.maxOfOrNull { it.seq } ?: dispatch.seq
        val items = buildList<TranscriptItem> {
            add(TranscriptItem.UserMessage("subagent-task:$dispatchId", dispatch.seq, null, listOf(ContentBlock.Text(task)), task, atMs = dispatch.atMs))
            addAll(calls)
            if (reply != null) {
                add(TranscriptItem.AssistantText("subagent-reply:$dispatchId", lastSeq + 1, null, reply, streaming = running))
            }
        }
        return Lens(
            title = title,
            model = TranscriptModel(
                chatId = parent.chatId,
                agentId = parent.agentId,
                title = title,
                items = items,
                runState = if (running) RunState.Running else RunState.Idle,
                lastSeq = parent.lastSeq,
                hasOlder = false,
                fromCache = parent.fromCache,
            ),
        )
    }

    /** The worktree of its own the subagent works in (`subagents/mod.rs` `SubagentWorkspace.path`); null when it shares the chat's folder. */
    fun folder(parent: TranscriptModel, dispatchId: String): String? {
        val dispatch = parent.items.firstOrNull { it is TranscriptItem.ToolCall && it.toolCallId == dispatchId } as? TranscriptItem.ToolCall
        return (record(dispatch?.meta)?.get("workspace") as? JsonObject)?.text("path")
    }

    private fun record(meta: JsonElement?): JsonObject? = (meta as? JsonObject)?.get(WorkMapping.SUBAGENT_META) as? JsonObject

    private fun parentToolUseId(meta: JsonElement?): String? =
        ((meta as? JsonObject)?.get("claudeCode") as? JsonObject)?.text("parentToolUseId")

    private fun JsonObject.text(key: String): String? =
        (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content?.trim()?.ifEmpty { null }
}
