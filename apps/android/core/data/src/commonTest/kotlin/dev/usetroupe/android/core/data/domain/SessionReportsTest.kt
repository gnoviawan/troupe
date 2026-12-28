package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.cache.CachedEvent
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.UsageCost
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionCursor
import dev.usetroupe.android.core.net.ws.SessionUpdate
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * The context usage and the plan a history page carries (`session_payload/progress.rs`): a chat that opens has them
 * without waiting for the agent's next report, and neither ever replaces a newer one.
 */
class SessionReportsTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val ids = """"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}""""

    private val usage = """"usage":{"used":62000,"size":200000,"cost":{"amount":0.25,"currency":"USD"},"seq":8}"""
    private val plan =
        """"plan":{"entries":[{"content":"Read the code","priority":"high","status":"completed"},{"content":"Write the fix","priority":"medium","status":"in_progress"}],"seq":5}"""

    /** A whole chat of ten records: a prompt, the plan, the answer and the count of its tokens. */
    private fun page(reports: String = "", lastSeq: Long = 10, epoch: String = "e1") = Fixtures.history(
        """{"id":"r","ok":true,"payload":{"metadata":{"id":"${Fixtures.CHAT}","agentId":"${Fixtures.AGENT}","title":"Fix the login","messageCount":2,"lastSeq":$lastSeq,"logEpoch":"$epoch","status":"active"},"messages":[""" +
            """{"id":"turn:t1","role":"user","blocks":[{"type":"text","text":"fix it"}],"streaming":false,"timestamp":1,"seq":1},""" +
            """{"id":"snapshot:agent:7","role":"agent","blocks":[{"type":"text","text":"Looking"}],"streaming":false,"timestamp":2,"seq":7}]""" +
            (if (reports.isEmpty()) "" else ",$reports") + "}}",
    )

    private fun TestScope.repository(link: FakeHostLink, cache: FakeTranscriptCache? = null) =
        TranscriptRepository(link, "host-fixture", backgroundScope, cache, compute = UnconfinedTestDispatcher(testScheduler))

    private fun event(type: WsEventType, payload: String): SessionEvent = Fixtures.typed(type, "{$ids,$payload}")

    private fun usageOf(used: Long) = event(WsEventType.UsageUpdate, """"used":$used,"size":200000""")

    private fun planOf(vararg steps: String) = event(
        WsEventType.PlanUpdate,
        steps.joinToString(",", """"plan":{"entries":[""", "]}") { """{"content":"$it","priority":"high","status":"pending"}""" },
    )

    private val TranscriptModel.steps: List<String>?
        get() = items.filterIsInstance<TranscriptItem.Plan>().singleOrNull()?.entries?.map { it.content }

    private val TranscriptModel.keys: List<String> get() = items.map { it.key }

    @Test
    fun `a chat opens with the usage and the plan of its page`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, page("$usage,$plan"))

        val model = repository(link).open(chat).value
        runCurrent()

        assertEquals(ContextUsage(62_000, 200_000, UsageCost(0.25, "USD")), model.usage)
        assertEquals(listOf("Read the code", "Write the fix"), model.steps)
        assertEquals(listOf("completed", "in_progress"), model.items.filterIsInstance<TranscriptItem.Plan>().single().entries.map { it.status.value })
        assertEquals(listOf("turn:t1", TranscriptItem.Plan.KEY, "snapshot:agent:7"), model.keys, "the plan stands where the log has it")
        assertEquals(SessionCursor("e1", 10, 0), link.subscribeCursor, "the reports do not move the stream")
    }

    @Test
    fun `the page of an older computer has neither and takes nothing away`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, page())
        val repo = repository(link)

        val opened = repo.open(chat).value
        runCurrent()
        assertNull(opened.usage)
        assertEquals(listOf("turn:t1", "snapshot:agent:7"), opened.keys)

        link.stream(chat.value).event(11, usageOf(70_000))
        link.stream(chat.value).event(12, planOf("Test"))
        val after = repo.refresh(chat)
        assertEquals(70_000L, after.usage?.used)
        assertEquals(listOf("Test"), after.steps)
    }

    @Test
    fun `a page older than what the phone heard replaces nothing`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, page("$usage,$plan"))
        val repo = repository(link)
        repo.open(chat)
        runCurrent()

        link.stream(chat.value).event(11, usageOf(70_000))
        link.stream(chat.value).event(12, planOf("Test"))
        val heard = repo.refresh(chat)
        assertEquals(ContextUsage(70_000, 200_000), heard.usage)
        assertEquals(listOf("Test"), heard.steps)

        link.stream(chat.value).event(13, planOf())
        assertNull(repo.refresh(chat).steps, "a plan the agent took back does not return")
    }

    @Test
    fun `a page newer than what the phone heard replaces both`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, page("$usage,$plan"))
        val repo = repository(link)
        repo.open(chat)
        runCurrent()

        link.respond(
            WsRequestType.GetSessionPayloadTail,
            page(""""usage":{"used":90000,"size":200000,"seq":20},"plan":{"entries":[],"seq":19}""", lastSeq = 21),
        )
        val model = repo.refresh(chat)
        assertEquals(ContextUsage(90_000, 200_000), model.usage)
        assertEquals(listOf("turn:t1", "snapshot:agent:7"), model.keys, "a cleared plan is gone")
    }

    @Test
    fun `the page of another log replaces both whatever their places`() = runTest(UnconfinedTestDispatcher()) {
        // The phone heard both at 12 and 13; the new log has them at the same places, or before.
        for ((usageSeq, planSeq) in listOf(12 to 13, 2 to 3)) {
            val link = FakeHostLink()
            link.respond(WsRequestType.GetSessionPayloadTail, page("$usage,$plan"))
            val repo = repository(link)
            repo.open(chat)
            runCurrent()
            link.stream(chat.value).event(12, usageOf(70_000))
            link.stream(chat.value).event(13, planOf("Test"))

            val reports =
                """"usage":{"used":1000,"size":200000,"seq":$usageSeq},"plan":{"entries":[{"content":"Start over","priority":"high","status":"pending"}],"seq":$planSeq}"""
            link.respond(WsRequestType.GetSessionPayloadTail, page(reports, lastSeq = 13, epoch = "e2"))
            val model = repo.refresh(chat)
            assertEquals(ContextUsage(1_000, 200_000), model.usage)
            assertEquals(listOf("Start over"), model.steps)

            // From here the places of the new log count.
            link.stream(chat.value).event(14, usageOf(2_000))
            assertEquals(2_000L, repo.observe(chat)!!.value.usage?.used)
        }
    }

    @Test
    fun `after a crash the reports of the new log count from its start`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, page("$usage,$plan"))
        val repo = repository(link)
        repo.open(chat)
        runCurrent()
        val stream = link.stream(chat.value)
        stream.event(12, usageOf(70_000))
        stream.event(13, planOf("Test"))

        fun frame(seq: Long, type: String, payload: String) = """{"sid":"${Fixtures.CHAT}","seq":$seq,"type":"$type","payload":{$ids,$payload}}"""
        val snapshot = Fixtures.snapshot(
            """{"id":"r","ok":true,"payload":{"sessionId":"${Fixtures.CHAT}","watermark":3,"headSeq":3,"logEpoch":"e2","events":[""" +
                frame(1, "user_prompt", """"turnId":"t1","content":[{"type":"text","text":"fix it"}]""") + "," +
                frame(2, "usage_update", """"used":1000,"size":200000""") + "," +
                frame(3, "plan_update", """"plan":{"entries":[{"content":"Start over","priority":"high","status":"pending"}]}""") + "]}}",
        )
        stream.push(SessionUpdate.Reset(snapshot, snapshot.events.map { it.decode() }))
        val reset = repo.observe(chat)!!.value
        assertEquals(1_000L, reset.usage?.used)
        assertEquals(listOf("Start over"), reset.steps)

        stream.event(4, usageOf(2_000))
        stream.event(5, planOf("Go on"))
        val live = repo.observe(chat)!!.value
        assertEquals(2_000L, live.usage?.used)
        assertEquals(listOf("Go on"), live.steps)
    }

    @Test
    fun `an odd value costs its report and not the page`() = runTest(UnconfinedTestDispatcher()) {
        val oddUsages = listOf(
            """"usage":{"used":62000,"size":200000,"cost":"0.25 USD","seq":8}""",
            """"usage":{"used":99999999999999999999,"size":200000,"seq":8}""",
        )
        val oddPlan = """"plan":{"entries":[{"content":"Read the code","status":"completed"}],"seq":5}"""
        for (reports in oddUsages.map { "$it,$plan" } + "$usage,$oddPlan") {
            val link = FakeHostLink()
            link.respond(WsRequestType.GetSessionPayloadTail, page(reports))
            val model = repository(link).open(chat).value
            runCurrent()

            assertEquals("Fix the login", model.title, reports)
            assertEquals(10L, model.lastSeq, reports)
            // The other one is read.
            assertEquals(if (oddPlan in reports) 62_000L else null, model.usage?.used, reports)
            assertEquals(if (oddPlan in reports) null else listOf("Read the code", "Write the fix"), model.steps, reports)
        }
    }

    @Test
    fun `an old report in a replay does not replace the one of the page`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, page("$usage,$plan"))
        val repo = repository(link)
        repo.open(chat)
        runCurrent()

        link.stream(chat.value).event(3, usageOf(20_000))
        link.stream(chat.value).event(4, planOf("Old"))
        val model = repo.observe(chat)!!.value
        assertEquals(62_000L, model.usage?.used)
        assertEquals(listOf("Read the code", "Write the fix"), model.steps)
    }

    @Test
    fun `a page in the middle of a running turn leaves the turn as it is`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.GetSessionPayloadTail, page())
        val repo = repository(link)
        repo.open(chat)
        runCurrent()

        fun chunk(text: String) = event(WsEventType.MessageChunk, """"role":"agent","messageId":"m2","content":{"type":"text","text":"$text"}""")
        val stream = link.stream(chat.value)
        stream.event(11, event(WsEventType.UserPrompt, """"turnId":"t2","content":[{"type":"text","text":"and the tests"}]"""))
        stream.event(12, chunk("On "))
        link.respond(WsRequestType.GetSessionPayloadTail, page("$usage,$plan"))
        val during = repo.refresh(chat)

        assertEquals(62_000L, during.usage?.used)
        assertEquals(RunState.Running, during.runState)
        assertEquals(12L, during.lastSeq)
        assertEquals(listOf("turn:t1", TranscriptItem.Plan.KEY, "snapshot:agent:7", "turn:t2", "msg:agent:m2"), during.keys)
        assertTrue((during.items.last() as TranscriptItem.AssistantText).streaming)

        stream.event(13, chunk("it."))
        val reply = repo.observe(chat)!!.value.items.last() as TranscriptItem.AssistantText
        assertEquals("On it.", reply.text, "the reply goes on in its own bubble")
    }

    @Test
    fun `the newer of the stored report and the page counts`() = runTest(UnconfinedTestDispatcher()) {
        for ((storedSeq, used) in listOf(4L to 62_000L, 12L to 30_000L)) {
            val link = FakeHostLink()
            link.respond(WsRequestType.GetSessionPayloadTail, page(usage))
            assertEquals(used, repository(link, stored(storedSeq)).open(chat).value.usage?.used, "stored at $storedSeq")
            runCurrent()
        }
    }

    @Test
    fun `without a connection the stored report is all there is`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.failWith(WsRequestType.GetSessionPayloadTail, RequestFailure.NotConnected)
        val model = repository(link, stored(4)).open(chat).value
        runCurrent()
        assertEquals(30_000L, model.usage?.used)
        assertNull(model.steps)
    }

    /** The phone stored this one event of the chat. */
    private fun stored(seq: Long) = FakeTranscriptCache().apply {
        chats[chat.value] = cachedChat(chat.value, lastSeq = seq, epoch = "e1")
        val frame = Fixtures.wire("""{"sid":"${Fixtures.CHAT}","seq":$seq,"type":"usage_update","payload":{$ids,"used":30000,"size":200000}}""")
        events[chat.value] = mutableListOf(CachedEvent(seq, WsCodec.encodeServerFrame(frame).toString()))
    }

    @Test
    fun `the earlier session of a switched chat keeps its reports to itself`() {
        val model = TranscriptModel(chatId = SessionId("sess-new"), hasOlder = false, continuedFrom = chat)
        val step = SwitchChain.nextEarlierStep(model)!!
        val spliced = SwitchChain.splice(model, step, page("$usage,$plan"), limit = 50)
        assertNull(spliced.usage)
        assertNull(spliced.steps)
        assertEquals(2, spliced.items.size)
    }
}
