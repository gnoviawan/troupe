package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.SentMedia
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AvailableCommand
import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState
import dev.usetroupe.android.core.model.ChunkRole
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.MaterializedChatMessage
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.MaterializedToolCallSummary
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.ToolCall
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolCallUpdate
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsEventType
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Golden folds over recorded frames. Each test names the fixture it feeds, and asserts the
 * transcript a UI would draw: one bubble per message id, one card per tool call, a permission
 * card that disappears when it is resolved, and a turn that ends exactly once.
 */
class TranscriptFoldTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)

    private fun empty() = TranscriptModel(chatId = chat)

    private fun fold(vararg frames: String): TranscriptModel =
        TranscriptFold.applyAll(empty(), frames.map(Fixtures::at))

    /** ACP `image` block in an agent's `message_chunk`, the frame of [Fixtures.MESSAGE_CHUNK] with another content. */
    private val pictureChunk =
        """{"sid":"sess-b9ac9edb","seq":11,"type":"message_chunk","payload":{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","role":"agent","content":{"type":"image","data":"iVBORw0KGgo=","mimeType":"image/png"}}}"""

    @Test
    fun `a picture in an answer stays with the answer`() {
        val model = fold(Fixtures.USER_PROMPT, Fixtures.MESSAGE_CHUNK, pictureChunk)
        val answer = model.items.last() as TranscriptItem.AssistantText
        assertEquals("chunk-1 t=0s", answer.text)
        assertEquals(listOf(SentAttachment.Image("Image", SentMedia.bytes("image/png", "iVBORw0KGgo="))), answer.attachments)
    }

    @Test
    fun `an answer that only links a picture is read again with it`() {
        val link = ContentBlock.ResourceLink(uri = "file:///w/plan.png", name = "plan.png")
        val payload = MaterializedSessionPayload(
            metadata = SessionPayloadMetadata(id = chat, messageCount = 1, lastSeq = 3),
            messages = listOf(MaterializedChatMessage("m1", ChunkRole.Agent, listOf(link), false, timestamp = 1_000, seq = 3)),
        )
        val answer = TranscriptFold.fromHistory(chat, payload).items.single() as TranscriptItem.AssistantText
        assertEquals("", answer.text)
        assertEquals(listOf(SentAttachment.Image("plan.png", SentMedia.url("file:///w/plan.png"))), answer.attachments)
    }

    @Test
    fun `a recorded turn folds to one prompt turn with text plan and tool card`() {
        val model = fold(
            Fixtures.SESSION_CREATED,
            Fixtures.USER_PROMPT,
            Fixtures.PLAN_UPDATE,
            Fixtures.TOOL_CALL,
            Fixtures.PERMISSION_REQUEST,
            Fixtures.MESSAGE_CHUNK,
            Fixtures.PROMPT_COMPLETE,
        )

        assertEquals(Fixtures.AGENT, model.agentId?.value)
        assertEquals(26L, model.lastSeq)
        assertEquals(RunState.Idle, model.runState)
        assertNull(model.openTurn)

        val turn = model.turns.single()
        assertEquals(TurnId(Fixtures.TURN), turn.id)
        assertEquals(TurnState.Complete, turn.state)

        val prompt = turn.items.filterIsInstance<TranscriptItem.UserMessage>().single()
        assertEquals("turn:${Fixtures.TURN}", prompt.key)
        assertEquals("record fixtures", prompt.text)

        val plan = turn.items.filterIsInstance<TranscriptItem.Plan>().single()
        assertEquals(5, plan.entries.size)
        assertEquals("in_progress", plan.entries[3].status.value)

        val tool = turn.items.filterIsInstance<TranscriptItem.ToolCall>().single()
        assertEquals("fake-edit-1", tool.toolCallId)
        assertEquals(ToolKind.Edit, tool.kind)
        assertEquals(ToolCallStatus.Completed, tool.status)
        assertEquals(10L, tool.added)
        assertEquals(0L, tool.removed)
        assertEquals("src/auth.ts", tool.diffs.single().path)

        val text = turn.items.filterIsInstance<TranscriptItem.AssistantText>().single()
        assertEquals("chunk-1 t=0s", text.text)
        assertFalse(text.streaming)
    }

    @Test
    fun `chunks that share a message id append to one streaming bubble`() {
        val first = chunk(seq = 10, text = "Hel", messageId = "m1")
        val second = chunk(seq = 11, text = "lo", messageId = "m1")

        var model = TranscriptFold.apply(empty(), 10, first)
        model = TranscriptFold.apply(model, 11, second)

        val bubble = model.items.filterIsInstance<TranscriptItem.AssistantText>().single()
        assertEquals("Hello", bubble.text)
        assertTrue(bubble.streaming)
        assertEquals("msg:agent:m1", bubble.key)
        assertEquals(RunState.Idle, model.runState)
    }

    @Test
    fun `a new message id closes the previous bubble and starts a second`() {
        var model = TranscriptFold.apply(empty(), 10, chunk(seq = 10, text = "one", messageId = "m1"))
        model = TranscriptFold.apply(model, 11, chunk(seq = 11, text = "two", messageId = "m2"))

        val bubbles = model.items.filterIsInstance<TranscriptItem.AssistantText>()
        assertEquals(2, bubbles.size)
        assertFalse(bubbles[0].streaming)
        assertTrue(bubbles[1].streaming)
        assertEquals("one", bubbles[0].text)
        assertEquals("two", bubbles[1].text)
    }

    @Test
    fun `chunks without a message id merge into the open bubble`() {
        var model = TranscriptFold.apply(empty(), 10, chunk(seq = 10, text = "a"))
        model = TranscriptFold.apply(model, 11, chunk(seq = 11, text = "b"))

        val bubble = model.items.filterIsInstance<TranscriptItem.AssistantText>().single()
        assertEquals("ab", bubble.text)
        assertEquals(10L, bubble.seq)
    }

    @Test
    fun `thoughts are their own items and a thought closes the visible bubble`() {
        var model = TranscriptFold.apply(empty(), 10, chunk(seq = 10, text = "answer"))
        model = TranscriptFold.apply(model, 11, chunk(seq = 11, text = "thinking", role = "thought"))

        assertEquals(1, model.items.filterIsInstance<TranscriptItem.AssistantText>().size)
        assertEquals("thinking", model.items.filterIsInstance<TranscriptItem.Thought>().single().text)
        assertFalse(model.items.filterIsInstance<TranscriptItem.AssistantText>().single().streaming)
        assertTrue(model.items.filterIsInstance<TranscriptItem.Thought>().single().streaming)
    }

    @Test
    fun `a tool call update merges into its card and keeps the first seq`() {
        var model = fold(Fixtures.USER_PROMPT, Fixtures.TOOL_CALL)
        model = TranscriptFold.apply(
            model,
            12,
            Fixtures.typed(
                WsEventType.ToolCallUpdate,
                """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","update":{"toolCallId":"fake-edit-1","status":"failed","title":"Edit src/auth.ts (failed)","content":[{"type":"diff","path":"src/auth.ts","oldText":"a\nb","newText":"a\nb\nc"}]}}""",
            ),
        )

        val tool = model.items.filterIsInstance<TranscriptItem.ToolCall>().single()
        assertEquals(6L, tool.seq)
        assertEquals(ToolCallStatus.Failed, tool.status)
        assertEquals("Edit src/auth.ts (failed)", tool.title)
        // The update replaces the content: "a\nb\nc" adds three lines, "a\nb" removes two.
        assertEquals(3L, tool.added)
        assertEquals(2L, tool.removed)
    }

    @Test
    fun `an update for an unknown card creates it`() {
        val model = TranscriptFold.apply(
            empty(),
            9,
            Fixtures.typed(
                WsEventType.ToolCallUpdate,
                """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","update":{"toolCallId":"late-card","status":"completed","title":"Read a file"}}""",
            ),
        )
        val tool = model.items.filterIsInstance<TranscriptItem.ToolCall>().single()
        assertEquals("late-card", tool.toolCallId)
        assertEquals(ToolCallStatus.Completed, tool.status)
    }

    @Test
    fun `an empty plan removes the card`() {
        var model = fold(Fixtures.PLAN_UPDATE)
        assertEquals(1, model.items.filterIsInstance<TranscriptItem.Plan>().size)
        model = TranscriptFold.apply(
            model,
            8,
            Fixtures.typed(
                WsEventType.PlanUpdate,
                """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","plan":{"entries":[]}}""",
            ),
        )
        assertTrue(model.items.filterIsInstance<TranscriptItem.Plan>().isEmpty())
    }

    @Test
    fun `a replayed prompt complete for the same turn changes nothing`() {
        val once = fold(Fixtures.USER_PROMPT, Fixtures.PROMPT_COMPLETE)
        val twice = TranscriptFold.apply(once, 26, Fixtures.at(Fixtures.PROMPT_COMPLETE).second)
        assertEquals(once, twice)
        assertEquals(setOf(TurnId(Fixtures.TURN)), once.completedTurns)
    }

    @Test
    fun `a failed turn carries its error and the turn item`() {
        val model = fold(
            Fixtures.USER_PROMPT,
            """{"sid":"sess-b9ac9edb","seq":27,"type":"prompt_complete","payload":{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","stopReason":"error","turnId":"${Fixtures.TURN}","error":{"message":"provider quota","code":-32000,"providerCode":"provider_quota_exceeded"}}}""",
        )
        assertEquals(RunState.Failed, model.runState)
        assertEquals("provider quota", model.lastError?.message)
        assertEquals(TurnState.Failed, model.turns.single().state)

        val next = TranscriptFold.apply(model, 28, Fixtures.at(Fixtures.USER_PROMPT).second)
        assertNull(next.lastError)
        assertEquals(RunState.Running, next.runState)
    }

    @Test
    fun `a resolved permission disappears from the pending list but stays in the timeline`() {
        var model = fold(Fixtures.PERMISSION_REQUEST)
        assertEquals(1, model.pendingPermissions.size)
        assertEquals(RunState.NeedsInput, model.runState)

        model = TranscriptFold.apply(model, 8, Fixtures.at(Fixtures.PERMISSION_RESOLVED).second)

        assertTrue(model.pendingPermissions.isEmpty())
        val card = model.items.filterIsInstance<TranscriptItem.Permission>().single()
        assertEquals("claude-code", card.answeredBy)
        assertEquals(RunState.Idle, model.runState)
    }

    @Test
    fun `a permission waits in the turn and leaves with its end`() {
        val asked = fold(Fixtures.USER_PROMPT, Fixtures.PERMISSION_REQUEST)

        val card = asked.pendingPermissions.single()
        assertEquals("perm-fixture", card.requestId)
        assertEquals("npm test -- auth", card.title)
        assertEquals("allow-once", card.allowOption?.optionId)
        assertEquals("reject-once", card.denyOption?.optionId)
        assertFalse(card.isHostTicket)
        assertEquals(RunState.Running, asked.runState, "the open turn outranks the waiting card")

        val ended = TranscriptFold.apply(asked, 26, Fixtures.at(Fixtures.PROMPT_COMPLETE).second)
        assertTrue(ended.pendingPermissions.isEmpty())
        assertEquals(RunState.Idle, ended.runState)
    }

    @Test
    fun `a turn end leaves the requests of other agents and of the host waiting`() {
        val model = fold(
            Fixtures.USER_PROMPT,
            Fixtures.PERMISSION_REQUEST,
            Fixtures.PERMISSION_REQUEST.replace(Fixtures.AGENT, "agent-sub").replace("perm-fixture", "perm-sub"),
            """{"sid":"${Fixtures.CHAT}","seq":12,"type":"permission_request","payload":{"sessionId":"${Fixtures.CHAT}","requestId":"host:123","toolCall":{"kind":"fetch","status":"pending","title":"Open example.com"},"options":[{"optionId":"allow","name":"Allow","kind":"allow_once"}]}}""",
            Fixtures.PROMPT_COMPLETE,
        )

        assertEquals(listOf("perm-sub", "host:123"), model.pendingPermissions.map { it.requestId })
        assertEquals(RunState.NeedsInput, model.runState)
    }

    @Test
    fun `a host browser ticket has no agent and no tool call id`() {
        val model = fold(
            """{"sid":"sess-b9ac9edb","seq":3,"type":"permission_request","payload":{"sessionId":"${Fixtures.CHAT}","requestId":"host:123","toolCall":{"kind":"fetch","status":"pending","title":"Open example.com"},"options":[{"optionId":"allow","name":"Allow","kind":"allow_once"}]}}""",
        )
        val card = model.pendingPermissions.single()
        assertTrue(card.isHostTicket)
        assertNull(card.agentId)
        assertNull(card.toolCallId)
    }

    @Test
    fun `session info titles are tri-state and compaction and retry become notices`() {
        var model = fold(Fixtures.SESSION_INFO_TITLE)
        assertEquals("Fix the login redirect", model.title)

        model = TranscriptFold.apply(
            model,
            8,
            Fixtures.typed(
                WsEventType.SessionInfoUpdate,
                """{"agentId":"agent-fixture","sessionId":"sess-fixture","compaction":{"status":"started"}}""",
            ),
        )
        assertEquals("Compacting context", model.statusLine)

        model = TranscriptFold.apply(
            model,
            9,
            Fixtures.typed(
                WsEventType.SessionInfoUpdate,
                """{"agentId":"agent-fixture","sessionId":"sess-fixture","retry":{"attempt":3}}""",
            ),
        )
        assertEquals("Retrying, attempt 3", model.statusLine)

        model = TranscriptFold.apply(
            model,
            10,
            Fixtures.typed(
                WsEventType.SessionInfoUpdate,
                """{"agentId":"agent-fixture","sessionId":"sess-fixture","title":null,"retry":null,"compaction":{"status":"completed"}}""",
            ),
        )
        assertNull(model.title)
        assertNull(model.statusLine)
    }

    @Test
    fun `local title sets the durable title`() {
        assertEquals("Fix the login redirect", fold(Fixtures.LOCAL_TITLE).title)
    }

    @Test
    fun `agent working is busy outside a turn`() {
        val model = fold(Fixtures.AGENT_WORKING)
        assertEquals(RunState.Running, model.runState)
        val idle = TranscriptFold.apply(
            model,
            28,
            Fixtures.typed(
                WsEventType.AgentWorking,
                """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","working":false}""",
            ),
        )
        assertEquals(RunState.Idle, idle.runState)
    }

    @Test
    fun `agent error adds an error item and fails the transcript until the next prompt`() {
        val model = fold(Fixtures.AGENT_ERROR)
        val error = model.items.filterIsInstance<TranscriptItem.Error>().single()
        assertEquals("Upstream quota reached", error.message)
        assertEquals(-32000L, error.code)
        assertEquals("provider_quota_exceeded", error.providerCode)
        assertEquals(RunState.Failed, model.runState)
    }

    @Test
    fun `subagent text attaches to its dispatch card`() {
        var model = fold(Fixtures.TOOL_CALL)
        model = TranscriptFold.apply(
            model,
            11,
            Fixtures.typed(
                WsEventType.MessageChunk,
                """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","role":"agent","content":{"type":"text","text":"reviewing…"},"parentToolCallId":"fake-edit-1"}""",
            ),
        )
        val tool = model.items.filterIsInstance<TranscriptItem.ToolCall>().single()
        assertEquals("reviewing…", tool.subagentText)
        assertTrue(model.items.filterIsInstance<TranscriptItem.AssistantText>().isEmpty())
    }

    @Test
    fun `an unknown or malformed event advances the cursor and draws nothing`() {
        var model = TranscriptFold.apply(
            empty(),
            5,
            Fixtures.typed(WsEventType("usage_update"), """{"agentId":"a","sessionId":"${Fixtures.CHAT}","used":1,"size":2}"""),
        )
        assertTrue(model.items.isEmpty())
        assertEquals(5L, model.lastSeq)

        model = TranscriptFold.apply(model, 6, SessionEvent.Malformed(WsEventType.MessageChunk, JsonNull, "bad"))
        assertTrue(model.items.isEmpty())
        assertEquals(6L, model.lastSeq)
    }

    @Test
    fun `a request to leave plan mode carries its plan and no other request does`() {
        fun plan(kind: String, input: String) = fold(
            """{"sid":"${Fixtures.CHAT}","seq":3,"type":"permission_request","payload":{"sessionId":"${Fixtures.CHAT}","requestId":"p","toolCall":{"kind":"$kind","status":"pending","title":"Ready to code?","rawInput":$input},"options":[]}}""",
        ).pendingPermissions.single().plan
        assertEquals("1. Read it", plan("switch_mode", """{"plan":"1. Read it"}"""))
        assertNull(plan("switch_mode", "{}"))
        assertNull(plan("switch_mode", """{"plan":" "}"""))
        assertNull(plan("switch_mode", """{"plan":3}"""))
        assertNull(plan("execute", """{"plan":"1. Read it"}"""))
    }

    @Test
    fun `a permission card with only a reject option offers no allow`() {
        val card = PermissionCard(
            requestId = "p",
            sessionId = chat,
            agentId = null,
            title = "t",
            kind = ToolKind.Other,
            toolCallId = null,
            options = listOf(
                dev.usetroupe.android.core.model.PermissionOption(
                    optionId = "no",
                    name = "Deny",
                    kind = dev.usetroupe.android.core.model.PermissionOptionKind.RejectOnce,
                ),
            ),
        )
        assertNull(card.allowOption)
        assertNotNull(card.denyOption)
    }

    @Test
    fun `file diffs count lines without a trailing phantom`() {
        assertEquals(0L, FileDiff("a", null, "").addedLines)
        assertEquals(1L, FileDiff("a", null, "one").addedLines)
        assertEquals(2L, FileDiff("a", null, "one\ntwo").addedLines)
        assertEquals(2L, FileDiff("a", null, "one\ntwo\n").addedLines)
        assertEquals(0L, FileDiff("a", null, "new").removedLines)
    }

    private fun chunk(seq: Long, text: String, role: String = "agent", messageId: String? = null): SessionEvent {
        val id = if (messageId != null) ",\"messageId\":\"$messageId\"" else ""
        return Fixtures.typed(
            WsEventType.MessageChunk,
            """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","role":"$role","content":{"type":"text","text":"$text"}$id}""",
        )
    }

    // ---- arrival stamps ------------------------------------------------------------------------

    private val agent = AgentId(Fixtures.AGENT)

    private fun prompt(turn: String) =
        SessionEvent.UserPrompt(agent, chat, TurnId(turn), listOf(ContentBlock.Text("go")))

    private fun reply(text: String) = SessionEvent.MessageChunk(agent, chat, ChunkRole.Agent, ContentBlock.Text(text))

    private fun tool(id: String, status: ToolCallStatus) =
        SessionEvent.ToolCallStarted(agent, chat, ToolCall(id, "Run the tests", ToolKind.Execute, status))

    private fun toolUpdate(id: String, status: ToolCallStatus) =
        SessionEvent.ToolCallUpdated(agent, chat, ToolCallUpdate(toolCallId = id, status = status))

    @Test
    fun `a live event stamps a new item with its arrival and an appended chunk keeps the first stamp`() {
        var model = TranscriptFold.apply(empty(), 1, prompt("t1"), atMs = 1_000)
        model = TranscriptFold.apply(model, 2, reply("Reading "), atMs = 2_000)
        model = TranscriptFold.apply(model, 3, reply("the file."), atMs = 9_000)

        assertEquals(1_000L, model.items.filterIsInstance<TranscriptItem.UserMessage>().single().atMs)
        val text = model.items.filterIsInstance<TranscriptItem.AssistantText>().single()
        assertEquals("Reading the file.", text.text)
        assertEquals(2_000L, text.atMs)
    }

    @Test
    fun `a tool card keeps its first stamp and records when it was seen to settle`() {
        var model = TranscriptFold.apply(empty(), 1, tool("call-1", ToolCallStatus.InProgress), atMs = 5_000)
        model = TranscriptFold.apply(model, 2, toolUpdate("call-1", ToolCallStatus.InProgress), atMs = 6_000)
        model = TranscriptFold.apply(model, 3, toolUpdate("call-1", ToolCallStatus.Completed), atMs = 9_200)
        model = TranscriptFold.apply(model, 4, toolUpdate("call-1", ToolCallStatus.Completed), atMs = 12_000)

        val card = model.items.filterIsInstance<TranscriptItem.ToolCall>().single()
        assertEquals(5_000L, card.atMs)
        assertEquals(9_200L, card.endedAtMs)
    }

    @Test
    fun `a card that arrives settled or settles in a replay has no settle stamp`() {
        val settled = TranscriptFold.apply(empty(), 1, tool("call-1", ToolCallStatus.Completed), atMs = 5_000)
        assertNull(settled.items.filterIsInstance<TranscriptItem.ToolCall>().single().endedAtMs)

        var replayed = TranscriptFold.apply(empty(), 1, tool("call-2", ToolCallStatus.InProgress))
        replayed = TranscriptFold.apply(replayed, 2, toolUpdate("call-2", ToolCallStatus.Completed))
        val card = replayed.items.filterIsInstance<TranscriptItem.ToolCall>().single()
        assertEquals(0L, card.atMs)
        assertNull(card.endedAtMs)
    }

    @Test
    fun `a restored page takes the host's timestamps`() {
        val page = MaterializedSessionPayload(
            metadata = SessionPayloadMetadata(id = chat, messageCount = 2, lastSeq = 30),
            messages = listOf(
                MaterializedChatMessage("turn:t1", ChunkRole.User, listOf(ContentBlock.Text("go")), false, timestamp = 1_000, seq = 2),
                MaterializedChatMessage("snapshot:agent:20", ChunkRole.Agent, listOf(ContentBlock.Text("done")), false, timestamp = 66_000, seq = 20),
            ),
            toolCalls = listOf(
                MaterializedToolCallSummary("edit-1", ToolKind.Edit, seq = 10, timestamp = 30_000, restoredSummary = true),
            ),
        )

        val model = TranscriptFold.fromHistory(chat, page)

        assertEquals(listOf(1_000L, 30_000L, 66_000L), model.items.map { it.stamp() })
        assertNull(model.items.filterIsInstance<TranscriptItem.ToolCall>().single().endedAtMs)
    }

    @Test
    fun `a prompt stored as the agent got it reads the same live and restored`() {
        val path = "/home/u/.agents/skills/bmad-build/SKILL.md"
        val content = listOf(
            ContentBlock.Text("# Agent Skills\n\nbmad-build: $path\n\n---\n\n(bmad-build) for (login.ts)"),
            ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg"),
            ContentBlock.ResourceLink(uri = "file:///w/login.ts", name = "login.ts"),
        )
        val shown = "\uE000bmad-build\uE001 for ${PromptToken.File("login.ts", "/w/login.ts").raw}"

        val live = TranscriptFold.apply(empty(), 1, SessionEvent.UserPrompt(AgentId(Fixtures.AGENT), chat, TurnId("t1"), content))
        val page = MaterializedSessionPayload(
            metadata = SessionPayloadMetadata(id = chat, messageCount = 1, lastSeq = 1),
            messages = listOf(MaterializedChatMessage("turn:t1", ChunkRole.User, content, false, timestamp = 1_000, seq = 1)),
        )
        val restored = TranscriptFold.fromHistory(chat, page)

        listOf(live, restored).forEach { model ->
            val message = model.items.filterIsInstance<TranscriptItem.UserMessage>().single()
            assertEquals(shown, message.text)
            assertEquals(mapOf("bmad-build" to path), message.skillPaths)
            assertEquals(listOf<SentAttachment>(SentAttachment.Image("Image", SentMedia.bytes("image/jpeg", "aGk="))), message.attachments)
        }
    }

    @Test
    fun `a snapshot replay keeps the stamps the live stream gave`() {
        var live = TranscriptFold.apply(empty(), 1, prompt("t1"), atMs = 1_000)
        live = TranscriptFold.apply(live, 2, tool("call-1", ToolCallStatus.InProgress), atMs = 3_000)
        live = TranscriptFold.apply(live, 3, toolUpdate("call-1", ToolCallStatus.Completed), atMs = 4_500)

        val replay = listOf(
            1L to prompt("t1"),
            2L to tool("call-1", ToolCallStatus.InProgress),
            3L to toolUpdate("call-1", ToolCallStatus.Completed),
            4L to reply("after"),
        )
        val model = TranscriptFold.fromSnapshot(live, "epoch-2", 4, replay)

        assertEquals(1_000L, model.items.filterIsInstance<TranscriptItem.UserMessage>().single().atMs)
        val card = model.items.filterIsInstance<TranscriptItem.ToolCall>().single()
        assertEquals(3_000L, card.atMs)
        assertEquals(4_500L, card.endedAtMs)
        assertEquals(0L, model.items.filterIsInstance<TranscriptItem.AssistantText>().single().atMs)
    }

    @Test
    fun `background commands keep the newest list from one agent and take another agent's at once`() {
        fun update(agent: String, revision: Long, vararg ids: String) = SessionEvent.BackgroundCommandsUpdated(
            agentId = AgentId(agent),
            sessionId = chat,
            revision = revision,
            commands = ids.map { BackgroundCommand(it, it, null, 0, BackgroundCommandState.Running) },
        )
        var model = TranscriptFold.apply(empty(), 1, update("a1", 3, "dev"))
        assertEquals(listOf("dev"), model.backgroundCommands?.commands?.map { it.toolCallId })
        model = TranscriptFold.apply(model, 2, update("a1", 2, "stale"))
        assertEquals(listOf("dev"), model.backgroundCommands?.commands?.map { it.toolCallId })
        model = TranscriptFold.apply(model, 3, update("a1", 4))
        assertEquals(emptyList(), model.backgroundCommands?.commands?.map { it.toolCallId })
        // A respawned agent starts its revisions again.
        model = TranscriptFold.apply(model, 4, update("a2", 1, "watch"))
        assertEquals(AgentId("a2"), model.backgroundCommands?.agentId)
        assertEquals(listOf("watch"), model.backgroundCommands?.commands?.map { it.toolCallId })
    }

    @Test
    fun `the slash commands come from the restored page and the newest commands_update replaces them`() {
        val page = MaterializedSessionPayload(
            metadata = SessionPayloadMetadata(id = chat, messageCount = 0, lastSeq = 4),
            messages = emptyList(),
            commands = buildJsonArray {
                add(buildJsonObject { put("name", "review"); put("description", "Review the changes so far") })
            },
        )
        var model = TranscriptFold.fromHistory(chat, page)
        assertEquals(listOf("review"), model.commands?.map { it.name })
        val update = SessionEvent.CommandsUpdated(AgentId("a1"), chat, listOf(AvailableCommand("compact", "Shorten the chat")))
        model = TranscriptFold.apply(model, 5, update)
        assertEquals(listOf(AvailableCommand("compact", "Shorten the chat")), model.commands)
        assertNull(TranscriptFold.fromHistory(chat, page.copy(commands = null)).commands)
    }

    private fun TranscriptItem.stamp(): Long = when (this) {
        is TranscriptItem.UserMessage -> atMs
        is TranscriptItem.AssistantText -> atMs
        is TranscriptItem.Thought -> atMs
        is TranscriptItem.ToolCall -> atMs
        else -> 0
    }
}
