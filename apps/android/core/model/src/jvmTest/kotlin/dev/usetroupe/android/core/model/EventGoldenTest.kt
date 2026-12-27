package dev.usetroupe.android.core.model

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Every ws-event fixture types without failing: the v1 kinds into their variant with a
 * lossless round trip, every other kind into [SessionEvent.Unknown].
 */
class EventGoldenTest {
    private fun event(label: String): SessionEvent =
        (WsCodec.decodeServerFrame(Fixtures.frame(EVENTS, label)) as WsEvent).decode()

    @Test
    fun everyEventTypesWithoutFailing() {
        val frames = Fixtures.frames(EVENTS)
        for (label in V1.events.keys) assertTrue("no ws-event fixture for v1 event $label", label in frames)
        for ((label, frame) in frames) {
            val envelope = WsCodec.decodeServerFrame(frame) as WsEvent
            val typed = envelope.decode()
            val expected = V1.events[label]
            if (expected == null) {
                assertTrue("ws-event $label is not modelled, got $typed", typed is SessionEvent.Unknown)
            } else {
                assertEquals("ws-event $label", expected, typed::class)
            }
            assertEquals("ws-event $label type", envelope.type, typed.type)
            // An install request loses its source on purpose and is never stored (`ConnectorTest`).
            if (typed !is SessionEvent.InstallRequested) {
                assertSamePayload("ws-event $label", envelope.payload, SessionEvents.encode(typed))
            }
        }
    }

    @Test
    fun batchedEventsType() {
        val batch = WsCodec.decodeServerFrame(Fixtures.frame(FRAMES, "events")) as WsEventBatch
        val typed = batch.events.map { it.decode() }
        assertTrue(typed.first() is SessionEvent.PlanUpdated)
        assertTrue(typed.none { it is SessionEvent.Malformed })
    }

    @Test
    fun backgroundCommandsEvent() {
        val update = event("background_commands") as SessionEvent.BackgroundCommandsUpdated
        assertEquals(AgentId("agent-fixture"), update.agentId)
        assertEquals(3L, update.revision)
        assertEquals(listOf("toolu_fixture", "toolu_fixture_2"), update.commands.map { it.toolCallId })
        assertEquals(BackgroundCommandState.Running, update.commands[0].state)
        assertEquals(BackgroundCommandState.Ended, update.commands[1].state)
        assertEquals(1763884860000L, update.commands[1].endedAtMs)
    }

    @Test
    fun commandsUpdateEvent() {
        val update = event("commands_update") as SessionEvent.CommandsUpdated
        assertEquals(AgentId("agent-fixture"), update.agentId)
        assertEquals(SessionId("sess-fixture"), update.sessionId)
        assertEquals(listOf(AvailableCommand("review", "Review the current diff")), update.availableCommands)
        assertNull(update.availableCommands.single().hint)
    }

    @Test
    fun commandHintReadsTheUnstructuredInput() {
        val command = TroupeJson.decodeFromString(AvailableCommand.serializer(), """{"name":"init","input":{"hint":" path "}}""")
        assertEquals("path", command.hint)
        assertEquals("", command.description)
    }

    @Test
    fun authEvents() {
        assertEquals(SessionEvent.AuthRequired, event("auth_required"))
        val challenge = (event("authChallenge") as SessionEvent.AuthChallengeReceived).challenge
        assertEquals(AuthChallenge(2, "host", "key", "nonce", 30_000, "ws"), challenge)
    }

    @Test
    fun transcriptEvents() {
        val prompt = event("user_prompt") as SessionEvent.UserPrompt
        assertEquals(TurnId("fixture-turn-1"), prompt.turnId)
        assertEquals(
            "[DOCK] [USAGE] [ASK:permission] [DURATION:3] record fixtures",
            (prompt.content.single() as ContentBlock.Text).text,
        )

        val chunk = event("message_chunk") as SessionEvent.MessageChunk
        assertEquals(ChunkRole.Agent, chunk.role)
        assertTrue((chunk.content as ContentBlock.Text).text.startsWith("chunk-1"))
        assertNull(chunk.parentToolCallId)

        val tool = (event("tool_call") as SessionEvent.ToolCallStarted).toolCall
        assertEquals("fake-edit-1", tool.toolCallId)
        assertEquals(ToolKind.Edit, tool.effectiveKind)
        assertEquals(ToolCallStatus.Completed, tool.effectiveStatus)
        val diff = tool.content!!.single() as ToolCallContent.Diff
        assertEquals("src/auth.ts", diff.path)
        assertNull("a new file has no oldText", diff.oldText)
        assertEquals(listOf(ToolCallLocation("src/auth.ts")), tool.locations)

        val update = (event("tool_call_update") as SessionEvent.ToolCallUpdated).update
        assertEquals("termul-subagent:sess-da8ce08a-sub-a-589588", update.toolCallId)
        assertEquals(ToolCallStatus.Completed, update.status)
        assertTrue((update.meta as JsonObject).containsKey("termul/subagent"))
        assertNull("an update leaves the title alone", update.title)

        val plan = (event("plan_update") as SessionEvent.PlanUpdated).plan
        assertEquals(5, plan.entries.size)
        assertEquals(PlanEntryStatus.InProgress, plan.entries[3].status)
        assertEquals(PlanEntryPriority.Low, plan.entries[4].priority)

        val done = event("prompt_complete") as SessionEvent.PromptCompleted
        assertEquals(StopReason.EndTurn, done.stopReason)
        assertEquals(TurnId("fixture-turn-1"), done.turnId)
        assertNull(done.error)

        assertEquals(true, (event("agent_working") as SessionEvent.AgentWorking).working)
    }

    @Test
    fun steerAndUsageEvents() {
        val steer = event("user_steer") as SessionEvent.UserSteered
        assertEquals("steer-fixture-1", steer.steerId)
        assertEquals(TurnId("turn-fixture"), steer.turnId)
        assertEquals("Use the staging config instead", (steer.content.single() as ContentBlock.Text).text)

        val usage = event("usage_update") as SessionEvent.UsageUpdated
        assertEquals(20_000L, usage.used)
        assertEquals(200_000L, usage.size)
        assertNull(usage.cost)
    }

    @Test
    fun titleAndErrorEvents() {
        val info = event("session_info_update") as SessionEvent.SessionInfoUpdated
        assertEquals(TitleChange.Set("Fix the login redirect"), info.title)
        val local = event("local_title_generated") as SessionEvent.LocalTitleGenerated
        assertEquals(SessionId("sess-fixture"), local.sessionId)
        assertEquals("Fix the login redirect", local.title)

        val error = event("agent_error") as SessionEvent.AgentError
        assertEquals("Upstream quota reached", error.message)
        assertEquals(-32000L, error.code)
        assertEquals("provider_quota_exceeded", error.providerCode)
    }

    @Test
    fun sessionInfoTitleIsTriState() {
        fun decode(payload: Map<String, JsonElement>) = SessionEvents.decode(
            WsEventType.SessionInfoUpdate,
            JsonObject(mapOf("agentId" to JsonPrimitive("a"), "sessionId" to JsonPrimitive("s")) + payload),
        ) as SessionEvent.SessionInfoUpdated

        val unchanged = decode(emptyMap())
        assertEquals(TitleChange.Unchanged, unchanged.title)
        assertTrue("title" !in (SessionEvents.encode(unchanged) as JsonObject))

        val cleared = decode(mapOf("title" to JsonNull))
        assertEquals(TitleChange.Cleared, cleared.title)
        assertEquals(JsonNull, (SessionEvents.encode(cleared) as JsonObject)["title"])

        val retryCleared = decode(mapOf("retry" to JsonNull))
        assertEquals(JsonNull, retryCleared.retry)
    }

    @Test
    fun permissionEvents() {
        val request = event("permission_request") as SessionEvent.PermissionRequested
        assertEquals("perm-e3d0cb63-aea4-4e90-bedb-e8bd71d48dc7", request.requestId)
        assertEquals(ToolKind.Execute, request.toolCall.kind)
        assertEquals("npm test -- auth", request.toolCall.title)
        assertEquals(
            listOf(PermissionOptionKind.RejectOnce, PermissionOptionKind.AllowAlways, PermissionOptionKind.AllowOnce),
            request.options.map { it.kind },
        )
        assertEquals(TurnId("fixture-turn-1"), request.turnId)
        assertEquals(false, request.isHostTicket)

        val resolved = event("permission_resolved") as SessionEvent.PermissionResolved
        assertEquals("perm-fixture", resolved.requestId)
        assertEquals("claude-code", resolved.answeredBy)
    }

    @Test
    fun questionEvents() {
        val asked = event("question_request") as SessionEvent.QuestionRequested
        assertEquals(AgentId("e57cf051-ca37-42f1-ba67-7be8bfeb93c0"), asked.agentId)
        assertEquals("q-fcb73ba4-6296-4998-b80e-4691d48d5994", asked.questionId)
        assertEquals("Which test suite should run?", asked.question)
        assertEquals(
            listOf(QuestionOption("unit", "Unit tests", "Fast, no network"), QuestionOption("e2e", "End-to-end tests")),
            asked.options,
        )
        assertNull("the _session/question path offers no free text", asked.allowFreeText)
        assertEquals(false, asked.allowsSeveral)

        val cancelled = event("question_cancelled") as SessionEvent.QuestionCancelled
        assertEquals("question-fixture", cancelled.questionId)
        assertEquals(AgentId("agent-fixture"), cancelled.agentId)
    }

    @Test
    fun elicitationRequestEvent() {
        val asked = event("elicitation_request") as SessionEvent.ElicitationRequested
        assertEquals(AgentId("e57cf051-ca37-42f1-ba67-7be8bfeb93c0"), asked.agentId)
        assertEquals(SessionId("sess-b9ac9edb"), asked.sessionId)
        assertEquals("elicit-38d95c49-639d-445a-8aa0-1b756e10eec1", asked.requestId)
        assertEquals(ElicitationMode.Form, asked.mode)
        assertEquals("Name the branch to test", asked.message)
        assertNull(asked.url)
        assertEquals(false, asked.allowOther)
        assertEquals(listOf("branch", "env", "verbose"), asked.fields.map { it.name })
        assertEquals(
            listOf(ElicitationFieldKind.Text, ElicitationFieldKind.Choice, ElicitationFieldKind.Bool),
            asked.fields.map { it.kind },
        )
        assertEquals(listOf(true, false, false), asked.fields.map { it.required })
        assertEquals(
            listOf(ElicitationOption("staging", "staging"), ElicitationOption("production", "production")),
            asked.fields[1].options,
        )
        assertNull(asked.fields[0].title)
    }

    @Test
    fun aUrlElicitationAndAFieldKindThisModelDoesNotKnowDecode() {
        val link = Json.parseToJsonElement(
            """{"agentId":"a","sessionId":"s","requestId":"e-1","mode":"url","message":"Sign in to continue",
               "url":"https://example.com/auth","fields":[],"allowOther":false}""",
        )
        val asked = SessionEvents.decode(WsEventType.ElicitationRequest, link) as SessionEvent.ElicitationRequested
        assertEquals(ElicitationMode.Url, asked.mode)
        assertEquals("https://example.com/auth", asked.url)
        assertTrue(asked.fields.isEmpty())

        val form = Json.parseToJsonElement(
            """{"agentId":"a","sessionId":"s","requestId":"e-2","mode":"form","message":"When?",
               "fields":[{"name":"day","kind":"date","required":true,"title":"Day","description":"Pick a day","options":[]}],
               "allowOther":true}""",
        )
        val dated = SessionEvents.decode(WsEventType.ElicitationRequest, form) as SessionEvent.ElicitationRequested
        assertEquals(ElicitationFieldKind("date"), dated.fields.single().kind)
        assertEquals("Day", dated.fields.single().title)
        assertEquals(withoutNulls(form), withoutNulls(SessionEvents.encode(dated)))
    }

    @Test
    fun aMultiCardinalityOptionAllowsSeveralPicks() {
        val payload = Json.parseToJsonElement(
            """{"agentId":"a","sessionId":"s","questionId":"q","question":"Which?",
               "options":[{"value":"x","label":"X","cardinality":"multi"},{"value":"y","label":"Y"}]}""",
        )
        val asked = SessionEvents.decode(WsEventType.QuestionRequest, payload) as SessionEvent.QuestionRequested
        assertTrue(asked.allowsSeveral)
        assertEquals(withoutNulls(payload), withoutNulls(SessionEvents.encode(asked)))
    }

    @Test
    fun hostBrowserTicketHasNoAgentAndNoToolCallId() {
        val payload = Json.parseToJsonElement(
            """{"sessionId":"s","requestId":"host:browser-1","toolCall":{"toolCallId":null,"kind":"fetch","title":"Open a page"},
               "options":[{"optionId":"allow-once","name":"Allow","kind":"allow_once"}]}""",
        )
        val ticket = SessionEvents.decode(WsEventType.PermissionRequest, payload) as SessionEvent.PermissionRequested
        assertNull(ticket.agentId)
        assertNull(ticket.toolCall.toolCallId)
        assertTrue(ticket.isHostTicket)
    }

    @Test
    fun pickerEvents() {
        val models = (event("models_update") as SessionEvent.ModelsUpdated).models
        assertEquals("openrouter:openai/gpt-5", models.currentModelId)
        assertEquals(2, models.availableModels.size)

        val mode = event("mode_update") as SessionEvent.ModeUpdated
        assertEquals("plan", mode.currentModeId)
        assertNull(mode.availableModes)

        val options = (event("config_options_update") as SessionEvent.ConfigOptionsUpdated).configOptions
        val model = options.single { it.category == ConfigOptionCategory.Model }
        assertEquals(JsonPrimitive("opus-5-5"), model.currentValue)
        assertEquals(listOf("Opus 5.5", "Sonnet 5.5"), model.flatOptions.map { it.name })

        val created = event("session_created") as SessionEvent.SessionCreated
        assertEquals(SessionId("sess-b9ac9edb"), created.sessionId)
        assertNull(created.configOptions)
    }
}
