package dev.usetroupe.android.core.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Every recorded frame, v1 or not, decodes to the envelope its file names and encodes back
 * to the same JSON (key order aside), so no host frame can fail the socket.
 */
class EnvelopeGoldenTest {
    @Test
    fun everyRequestFrameRoundTrips() {
        val frames = Fixtures.frames(REQUESTS)
        assertTrue("ws-request.json is empty", frames.isNotEmpty())
        for ((label, frame) in frames) {
            val request = WsCodec.decodeRequest(frame)
            assertEquals("ws-request $label type", label, request.type.value)
            assertSameJson("ws-request $label", frame, WsCodec.encodeRequest(request))
        }
    }

    @Test
    fun everyReplyFrameRoundTrips() {
        for ((label, frame) in Fixtures.frames(REPLIES)) {
            val decoded = WsCodec.decodeServerFrame(frame)
            assertTrue("ws-reply $label is a reply, got $decoded", decoded is WsReply)
            assertSameJson("ws-reply $label", frame, WsCodec.encodeServerFrame(decoded))
        }
    }

    @Test
    fun everyEventFrameRoundTrips() {
        for ((label, frame) in Fixtures.frames(EVENTS)) {
            val decoded = WsCodec.decodeServerFrame(frame)
            assertTrue("ws-event $label is an event, got $decoded", decoded is WsEvent)
            assertEquals("ws-event $label type", label, (decoded as WsEvent).type.value)
            assertSameJson("ws-event $label", frame, WsCodec.encodeServerFrame(decoded))
        }
    }

    @Test
    fun everyDeliveryFrameRoundTrips() {
        val frames = Fixtures.frames(FRAMES)
        for ((label, frame) in frames) {
            val decoded = WsCodec.decodeServerFrame(frame)
            val expected = when (label) {
                "events" -> WsEventBatch::class
                "gap" -> WsGap::class
                "heartbeat" -> WsHeartbeat::class
                "canvas_call", "canvas_lease_lost" -> WsCanvasFrame::class
                else -> error("unexpected ws-frame fixture $label")
            }
            assertEquals("ws-frame $label", expected, decoded::class)
            assertSameJson("ws-frame $label", frame, WsCodec.encodeServerFrame(decoded))
        }
        val batch = WsCodec.decodeServerFrame(frames.getValue("events")) as WsEventBatch
        assertTrue("the events fixture holds several events", batch.events.size > 1)
        assertEquals(SessionId("sess-fixture"), (WsCodec.decodeServerFrame(frames.getValue("gap")) as WsGap).sid)
    }

    @Test
    fun everyWatchFrameRoundTrips() {
        for ((label, frame) in Fixtures.frames(WATCHES)) {
            val decoded = WsCodec.decodeServerFrame(frame)
            when {
                label.endsWith(".state") -> assertTrue("ws-watch $label is a state frame", decoded is WsWatchFrame.State)
                label.contains(".delta") -> assertTrue("ws-watch $label is a delta frame", decoded is WsWatchFrame.Delta)
                else -> error("unexpected ws-watch fixture $label")
            }
            assertEquals("ws-watch $label watch", label.substringBefore('.'), (decoded as WsWatchFrame).watch.value)
            assertSameJson("ws-watch $label", frame, WsCodec.encodeServerFrame(decoded))
        }
    }

    @Test
    fun replyEnvelopeFieldsHoldTheFixtureValues() {
        val created = WsCodec.decodeServerFrame(Fixtures.frame(REPLIES, "create_session")) as WsReply.Ok
        assertEquals("req-19", created.id)
        assertEquals(1L, created.visibleAt)

        val refused = WsCodec.decodeServerFrame(Fixtures.frame(REPLIES, "respond_permission")) as WsReply.Err
        assertEquals("req-23", refused.id)
        assertEquals(WsErrorCode.AlreadyResolved, refused.error.code)
        assertEquals(null, refused.visibleAt)

        val sent = WsCodec.decodeRequest(Fixtures.frame(REQUESTS, "send_prompt"))
        assertEquals(CommandId("fixture-turn-1"), sent.commandId)
        assertEquals(WsRequestType.SendPrompt, sent.type)
    }

    @Test
    fun eventEnvelopeFieldsHoldTheFixtureValues() {
        val auth = WsCodec.decodeServerFrame(Fixtures.frame(EVENTS, "auth_required")) as WsEvent
        assertEquals(null, auth.sid)
        assertEquals(0L, auth.seq)

        val chunk = WsCodec.decodeServerFrame(Fixtures.frame(EVENTS, "message_chunk")) as WsEvent
        assertEquals(SessionId("sess-b9ac9edb"), chunk.sid)
        assertEquals(10L, chunk.seq)
        assertEquals(ReliabilityTier.Lossy, chunk.type.tier)
        assertEquals(ReliabilityTier.Idempotent, WsEventType.PromptComplete.tier)
        assertEquals(ReliabilityTier.Reliable, WsEventType.UserPrompt.tier)
    }

    @Test
    fun lifecycleFramesAreIdLess() {
        assertEquals("""{"type":"background"}""", WsCodec.lifecycleFrame(WsLifecycleSignal.Background))
        assertEquals("""{"type":"foreground"}""", WsCodec.lifecycleFrame(WsLifecycleSignal.Foreground))
    }
}
