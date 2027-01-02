package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.fakes.WorkFixtures
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SubagentAndDiffMappingTest {
    private fun childOf(parent: String) = buildJsonObject { putJsonObject("claudeCode") { put("parentToolUseId", parent) } }

    private fun call(id: String, seq: Long, parent: String? = null, kind: ToolKind = ToolKind.Read, meta: JsonObject? = null) =
        TranscriptItem.ToolCall(
            key = "tool:$id",
            seq = seq,
            toolCallId = id,
            title = id,
            kind = kind,
            status = ToolCallStatus.Completed,
            meta = meta ?: parent?.let(::childOf),
        )

    @Test
    fun theLensTakesTheTaskTheSubagentsOwnCallsAndItsWords() {
        val running = (WorkFixtures.subagentMeta(activity = "running", reason = null, endedAt = null) as JsonObject).let { meta ->
            val record = meta[WorkMapping.SUBAGENT_META] as JsonObject
            JsonObject(mapOf(WorkMapping.SUBAGENT_META to JsonObject(record + ("prompt" to kotlinx.serialization.json.JsonPrimitive("Check every token")))))
        }
        val nested = "nested-dispatch"
        val parent = WorkFixtures.transcript().let { model ->
            model.copy(
                items = model.items.map { if (it is TranscriptItem.ToolCall && it.toolCallId == WorkFixtures.DISPATCH) it.copy(meta = running) else it } +
                    call("own-read", 20, parent = WorkFixtures.DISPATCH) +
                    call(nested, 21, parent = WorkFixtures.DISPATCH) +
                    call("grandchild", 22, parent = nested) +
                    call("someone-else", 23, parent = "other-dispatch"),
            )
        }

        val lens = SubagentLens.of(parent, WorkFixtures.DISPATCH, agentLive = true)!!

        assertEquals("Check theme contrast", lens.title)
        val items = lens.model.items
        assertEquals("Check every token", (items.first() as TranscriptItem.UserMessage).text)
        assertEquals(listOf("own-read", nested, "grandchild"), items.filterIsInstance<TranscriptItem.ToolCall>().map { it.toolCallId })
        val reply = items.last() as TranscriptItem.AssistantText
        assertTrue(reply.text.startsWith("Checked 14 colour tokens"))
        assertTrue(reply.streaming)
        assertEquals(RunState.Running, lens.model.runState)
        assertNull(SubagentLens.of(parent, "not-here", agentLive = true))

        // With its agent gone the row reads Stopped, and so does the subagent's own screen.
        val stopped = SubagentLens.of(parent, WorkFixtures.DISPATCH, agentLive = false)!!
        assertFalse((stopped.model.items.last() as TranscriptItem.AssistantText).streaming)
        assertEquals(RunState.Idle, stopped.model.runState)
    }

    @Test
    fun aDiffShowsEachEditOfTheFileAndCountsTheOnesWithoutLines() {
        val path = "${WorkFixtures.CWD}/src/a.ts"
        fun edit(id: String, seq: Long, diff: ToolCallContent.Diff?) = TranscriptItem.ToolCall(
            key = "tool:$id",
            seq = seq,
            toolCallId = id,
            title = "Edit a.ts",
            kind = ToolKind.Edit,
            status = ToolCallStatus.Completed,
            locations = listOf(ToolCallLocation(path)),
            content = listOfNotNull(diff),
            added = if (diff == null) 3L else 0L,
            restored = diff == null,
        )
        val model = WorkFixtures.transcript().copy(
            items = listOf(
                edit("restored", 1, null),
                edit("live-1", 2, ToolCallContent.Diff(path, "a\nb\n", "a\nc\n")),
                edit("live-2", 3, ToolCallContent.Diff("src/a.ts", "a\nc\n", "a\nc\nd\n")),
            ),
        )

        val diff = DiffMapping.file(WorkMapping.toolCalls(model), WorkFixtures.CWD, path)!!

        assertEquals(listOf("@@ -1,2 +1,2 @@", "@@ -1,2 +1,3 @@"), diff.edits.map { it.single().header })
        assertEquals(1, diff.missing)
        assertEquals(1 to 1, diff.position to diff.total)
        assertNull(DiffMapping.file(WorkMapping.toolCalls(model), WorkFixtures.CWD, "/elsewhere.ts"))
    }
}
