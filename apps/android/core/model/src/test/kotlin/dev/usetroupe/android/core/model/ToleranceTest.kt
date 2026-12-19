package dev.usetroupe.android.core.model

import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A newer host must never fail the socket: new types, new fields and new enum values all decode. */
class ToleranceTest {
    private fun frame(text: String): WsServerFrame = WsCodec.decodeServerFrame(text)

    @Test
    fun unknownEventTypeKeepsItsPayload() {
        val decoded = frame("""{"sid":"s1","seq":4,"type":"hologram_update","payload":{"depth":3}}""") as WsEvent
        val typed = decoded.decode()
        assertEquals(SessionEvent.Unknown(WsEventType("hologram_update"), Json.parseToJsonElement("""{"depth":3}""")), typed)
        assertEquals(ReliabilityTier.Reliable, decoded.type.tier)
    }

    @Test
    fun knownEventWithABadPayloadIsMalformedNotFatal() {
        val typed = SessionEvents.decode(WsEventType.AgentWorking, Json.parseToJsonElement("""{"agentId":"a"}"""))
        assertTrue("got $typed", typed is SessionEvent.Malformed)
        assertEquals(WsEventType.AgentWorking, typed.type)
    }

    @Test
    fun unknownWatchKeepsItsBody() {
        val watch = frame(
            """{"type":"watch","watch":"weather","scope":"","revision":{"hostEpoch":"e","n":1},"reset":true,"state":{"sun":true}}""",
        ) as WsWatchFrame.State
        assertEquals(WatchUpdate.Unknown(WsWatchName("weather"), watch.state), watch.decode())
    }

    @Test
    fun resyncDeltaOnAnyWatch() {
        val delta = frame(
            """{"type":"watch","watch":"chat_activity","scope":"","revision":{"hostEpoch":"e","n":7},"delta":{"resync":true}}""",
        ) as WsWatchFrame
        assertEquals(WatchUpdate.Resync, delta.decode())
    }

    @Test
    fun unrecognizedFramesDoNotThrow() {
        assertTrue(frame("""[1,2]""") is WsUnrecognizedFrame)
        assertTrue(frame("""{"type":"events","events":[{"nope":true}]}""") is WsUnrecognizedFrame)
        assertTrue(frame("""{"hello":"world"}""") is WsUnrecognizedFrame)
        assertTrue(frame("""{"type":"canvas_call","callId":1}""") is WsCanvasFrame)
        assertTrue(frame("""{"id":"r","ok":false}""") is WsUnrecognizedFrame)
    }

    @Test
    fun replyPayloadNullDiffersFromAbsent() {
        assertEquals(JsonNull, (frame("""{"id":"r","ok":true,"payload":null}""") as WsReply.Ok).payload)
        assertEquals(null, (frame("""{"id":"r","ok":true}""") as WsReply.Ok).payload)
    }

    @Test
    fun extraFieldsAreIgnored() {
        val event = SessionEvents.decode(
            WsEventType.PromptComplete,
            Json.parseToJsonElement(
                """{"agentId":"a","sessionId":"s","stopReason":"end_turn","turnId":"t","future":{"x":1},"error":{"message":"m","later":2}}""",
            ),
        ) as SessionEvent.PromptCompleted
        assertEquals(TurnErrorSummary("m"), event.error)

        val reply = WsMethods.Subscribe.decodeReply(
            WsReply.Ok(
                "r",
                Json.parseToJsonElement("""{"sessionId":"s","replayed":0,"logEpoch":"e","headSeq":0,"priority":"high"}"""),
            ),
        )
        assertEquals(SessionId("s"), reply.sessionId)

        val frame = frame("""{"id":"r","ok":true,"payload":{},"visible_at":3,"trace":"x"}""") as WsReply.Ok
        assertEquals(3L, frame.visibleAt)
    }

    @Test
    fun unknownEnumValuesSurvive() {
        val chunk = SessionEvents.decode(
            WsEventType.MessageChunk,
            Json.parseToJsonElement("""{"agentId":"a","sessionId":"s","role":"narrator","content":{"type":"text","text":"hi"}}"""),
        ) as SessionEvent.MessageChunk
        assertEquals(ChunkRole("narrator"), chunk.role)

        val done = SessionEvents.decode(
            WsEventType.PromptComplete,
            Json.parseToJsonElement("""{"agentId":"a","sessionId":"s","stopReason":"timeout"}"""),
        ) as SessionEvent.PromptCompleted
        assertTrue(done.stopReason.isHostTerminator)

        val code = (frame("""{"id":"r","ok":false,"err":{"code":"AUTH_REPLAY","message":"m"}}""") as WsReply.Err).error.code
        assertEquals(WsErrorCode("AUTH_REPLAY"), code)
    }

    @Test
    fun unknownContentBlocksAndToolContentSurvive() {
        val raw = Json.parseToJsonElement("""{"type":"hologram","depth":3}""")
        val block = TroupeJson.decodeFromJsonElement(ContentBlockSerializer, raw)
        assertEquals(ContentBlock.Unknown(raw as JsonObject), block)
        assertEquals("hologram", (block as ContentBlock.Unknown).type)
        assertEquals(raw, TroupeJson.encodeToJsonElement(ContentBlockSerializer, block))

        val tool = TroupeJson.decodeFromJsonElement(
            ToolCall.serializer(),
            Json.parseToJsonElement("""{"toolCallId":"t","title":"x","content":[{"type":"canvas","id":1},{"type":"terminal","terminalId":"term-1"}]}"""),
        )
        assertTrue(tool.content!![0] is ToolCallContent.Unknown)
        assertEquals(ToolCallContent.Terminal("term-1"), tool.content!![1])
        assertEquals(ToolKind.Other, tool.effectiveKind)
        assertEquals(ToolCallStatus.Pending, tool.effectiveStatus)
    }

    @Test
    fun groupedAndBooleanConfigOptions() {
        val options = TroupeJson.decodeFromJsonElement(
            ListSerializer(SessionConfigOption.serializer()),
            Json.parseToJsonElement(
                """[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"a",
                     "options":[{"group":"p1","name":"Provider 1","options":[{"value":"a","name":"A"}]},
                                {"group":"p2","name":"Provider 2","options":[{"value":"b","name":"B"}]}]},
                    {"id":"fast","name":"Fast","type":"boolean","currentValue":true}]""",
            ),
        )
        assertEquals(listOf("a", "b"), options[0].flatOptions.map { it.value })
        assertTrue(options[0].options!!.all { it is ConfigSelectEntry.Group })
        assertEquals(JsonPrimitive(true), options[1].currentValue)
        assertEquals(SessionConfigOption.TYPE_BOOLEAN, options[1].type)
    }
}
