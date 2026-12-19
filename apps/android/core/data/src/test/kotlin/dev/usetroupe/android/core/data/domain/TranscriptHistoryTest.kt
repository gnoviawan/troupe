package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolCallStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * The restored-history fold (`get_session_payload_tail`): messages and path-level tool summaries
 * interleaved by seq, with the host's diff stat and no diff text. Also proves the trimmed
 * `_before` metadata decodes, since that page only carries `{id, messageCount, lastSeq}`.
 */
@RunWith(RobolectricTestRunner::class)
class TranscriptHistoryTest {
    private val chat = SessionId(Fixtures.CHAT)

    @Test
    fun `the tail page folds into messages and restored file cards in seq order`() {
        val model = TranscriptFold.fromHistory(chat, Fixtures.history(Fixtures.HISTORY_TAIL))

        assertEquals("Record fixtures…", model.title)
        assertEquals(62L, model.lastSeq)
        assertEquals("e07754a6-7529-42cf-9d37-1f82a4298cc2", model.logEpoch)
        assertEquals(Fixtures.AGENT, model.agentId?.value)
        assertTrue(model.hasOlder)
        assertFalse(model.fromCache)

        // seq 6 and 8 cards come before the seq 55 message, which comes before seq 62.
        assertEquals(
            listOf("tool:fake-edit-1", "tool:fake-edit-3", "snapshot:agent:55", "snapshot:agent:62"),
            model.items.map { it.key },
        )
        val first = model.items[0] as TranscriptItem.ToolCall
        assertTrue(first.restored)
        assertEquals(10L, first.added)
        assertEquals(0L, first.removed)
        assertTrue(first.diffs.isEmpty())
        assertEquals(ToolCallStatus.Completed, first.status)
        assertEquals("edit", first.kind.value)

        val second = model.items[1] as TranscriptItem.ToolCall
        assertEquals(3L, second.added)
        assertEquals(2L, second.removed)

        assertEquals("final answer", (model.items[2] as TranscriptItem.AssistantText).text)
        assertFalse((model.items[3] as TranscriptItem.AssistantText).streaming)
    }

    @Test
    fun `a trimmed before page folds with defaulted metadata`() {
        val model = TranscriptFold.fromHistory(chat, Fixtures.history(Fixtures.HISTORY_BEFORE))
        assertTrue(model.items.isEmpty())
        assertTrue(model.hasOlder)
        assertEquals(62L, model.lastSeq)
        assertEquals(RunState.Idle, model.runState)
    }

    @Test
    fun `an exhausted page closes history paging`() {
        val model = TranscriptFold.fromHistory(chat, Fixtures.history(Fixtures.HISTORY_BEFORE_LAST))
        assertFalse(model.hasOlder)
        val item = model.items.single() as TranscriptItem.UserMessage
        assertEquals("earlier question", item.text)
        assertEquals("user:seq-3", item.key)
    }

    @Test
    fun `a history last-turn error shows as a failed turn`() {
        val json =
            """{"metadata":{"id":"sess-b9ac9edb","messageCount":1,"lastSeq":9,"title":"Chat","status":"active","lastTurnError":{"stopReason":"error","message":"boom","code":7}},"messages":[]}"""
        val model = TranscriptFold.fromHistory(chat, Fixtures.history("""{"ok":true,"payload":$json}"""))
        assertEquals(RunState.Failed, model.runState)
        assertEquals("boom", model.lastError?.message)
        assertEquals(7L, model.lastError?.code)
    }
}
