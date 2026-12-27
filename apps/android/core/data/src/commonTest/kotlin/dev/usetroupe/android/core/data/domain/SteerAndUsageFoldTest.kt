package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.UsageCost
import dev.usetroupe.android.core.model.WsEventType
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** `user_steer` and `usage_update` as the host sends them (`session_payload.rs`, `acp/events.rs`). */
class SteerAndUsageFoldTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val ids = """"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}""""

    private fun fold(from: TranscriptModel, seq: Long, type: WsEventType, payload: String) =
        TranscriptFold.apply(from, seq, Fixtures.typed(type, payload))

    private fun TranscriptModel.writes(seq: Long, text: String) = fold(
        this,
        seq,
        WsEventType.MessageChunk,
        """{$ids,"role":"agent","content":{"type":"text","text":"$text"},"messageId":"m1"}""",
    )

    private fun TranscriptModel.steered(seq: Long, text: String, id: String?) = fold(
        this,
        seq,
        WsEventType.UserSteer,
        """{$ids,"turnId":"t1",${id?.let { """"steerId":"$it",""" }.orEmpty()}"content":[{"type":"text","text":"$text"}]}""",
    )

    private fun runningTurn(): TranscriptModel = fold(
        TranscriptModel(chatId = chat),
        1,
        WsEventType.UserPrompt,
        """{$ids,"turnId":"t1","content":[{"type":"text","text":"fix it"}]}""",
    )

    @Test
    fun `a steered message joins the running turn`() {
        val model = runningTurn().writes(2, "Looking").steered(3, "use the old API", "s1").writes(4, "Right.")

        assertEquals(listOf("turn:t1", "msg:agent:m1", "steer:s1", "msg:agent:m1/steer:s1"), model.items.map { it.key })
        val steered = model.items[2] as TranscriptItem.UserMessage
        assertEquals("use the old API", steered.text)
        assertTrue(steered.steered)
        assertEquals(listOf("Looking", "Right."), model.items.filterIsInstance<TranscriptItem.AssistantText>().map { it.text })
        assertEquals(TurnId("t1"), model.openTurn)
        assertEquals(TurnId("t1"), model.turns.single().id)
    }

    @Test
    fun `the same steer twice is one bubble and one without an id is named by its place`() {
        val model = runningTurn().steered(2, "again", "s1").steered(3, "again", "s1").steered(4, "no id", null)
        assertEquals(listOf("turn:t1", "steer:s1", "steer:seq-4"), model.items.map { it.key })
    }

    @Test
    fun `usage is the last report as a whole`() {
        var model = fold(
            runningTurn(),
            2,
            WsEventType.UsageUpdate,
            """{$ids,"used":150000,"size":200000,"cost":{"amount":0.42,"currency":"USD"}}""",
        )
        assertEquals(ContextUsage(150_000, 200_000, UsageCost(0.42, "USD")), model.usage)
        assertEquals(75, model.usage?.percent)
        assertEquals(50_000, model.usage?.left)

        model = fold(model, 3, WsEventType.UsageUpdate, """{$ids,"used":20000,"size":200000}""")
        assertEquals(ContextUsage(20_000, 200_000, cost = null), model.usage)
        assertEquals(1, model.items.size)
    }

    @Test
    fun `a report without tokens keeps the last one`() {
        val known = fold(runningTurn(), 2, WsEventType.UsageUpdate, """{$ids,"used":10,"size":100}""")
        assertEquals(10, fold(known, 3, WsEventType.UsageUpdate, """{$ids,"used":0,"size":0}""").usage?.percent)
        assertNull(fold(runningTurn(), 2, WsEventType.UsageUpdate, """{$ids,"used":0,"size":100}""").usage)
    }

    @Test
    fun `usage past the window is all of it`() {
        val over = ContextUsage(used = 250_000, size = 200_000)
        assertEquals(100, over.percent)
        assertEquals(0, over.left)
    }
}
