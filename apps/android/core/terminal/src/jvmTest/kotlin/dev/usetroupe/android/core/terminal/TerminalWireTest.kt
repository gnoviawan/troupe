package dev.usetroupe.android.core.terminal

import dev.usetroupe.android.core.model.TroupeJson
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject

/** Every frame the core reads or writes, against the contract crate's recorded `/terminal/ws` fixtures. */
class TerminalWireTest {
    private fun fixture(file: String): JsonObject {
        val dir = System.getProperty("troupe.fixtures") ?: error("troupe.fixtures is not set (core/terminal/build.gradle.kts)")
        return TroupeJson.parseToJsonElement(File(dir, file).readText()).jsonObject
    }

    private fun frame(file: String, key: String): TerminalFrame =
        TerminalCodec.decode(fixture(file)[key].toString()) ?: error("$file $key did not decode")

    /** A request we write, compared with the recorded one minus the ids we mint ourselves. */
    private fun assertRequest(key: String, type: TerminalRequestType, payload: JsonElement, commandId: String? = null) {
        val recorded = fixture("terminal-request.json")[key]!!.jsonObject
        val ours = TroupeJson.parseToJsonElement(TerminalCodec.request(recorded["id"].toString().trim('"'), type, payload, commandId)).jsonObject
        assertEquals(recorded, ours, "request $key")
    }

    @Test
    fun requestsMatchTheRecordedFrames() {
        val terminal = "terminal-1795449248103-0"
        assertRequest(
            "attach",
            TerminalRequestType.Attach,
            TerminalCodec.payload(AttachPayload.serializer(), AttachPayload(terminal, "cde64440e88078d54a1efadd1152d4336b7d4c093a05a499eeaaa5b8bf9e97f4", 0)),
        )
        assertRequest(
            "write",
            TerminalRequestType.Write,
            TerminalCodec.payload(WritePayload.serializer(), WritePayload(terminal, "echo ok\r")),
            "fixture-term-write",
        )
        assertRequest("resize", TerminalRequestType.Resize, TerminalCodec.payload(ResizePayload.serializer(), ResizePayload(terminal, 100, 30)))
        assertRequest(
            "kill",
            TerminalRequestType.Kill,
            TerminalCodec.payload(TerminalIdPayload.serializer(), TerminalIdPayload("terminal-1795449249948-1")),
            "fixture-term-kill",
        )
        assertRequest("detach", TerminalRequestType.Detach, TerminalCodec.payload(TerminalIdPayload.serializer(), TerminalIdPayload(terminal)))
        assertRequest(
            "list_preserved",
            TerminalRequestType.ListPreserved,
            TerminalCodec.payload(ListPreservedPayload.serializer(), ListPreservedPayload("fixture-proj-a")),
        )
        assertRequest("set_visibility", TerminalRequestType.SetVisibility, TerminalCodec.payload(VisibilityPayload.serializer(), VisibilityPayload(false)))
    }

    @Test
    fun spawnCarriesTheRecordedOptions() {
        val recorded = fixture("terminal-request.json")["spawn"]!!.jsonObject["payload"]!!.jsonObject
        val ours = TerminalCodec.payload(SpawnPayload.serializer(), SpawnPayload("fixture-proj-a", 80, 24, cwd = "/fixture/work/proj-w", shell = "/bin/bash")).jsonObject
        assertEquals(recorded, ours)
    }

    @Test
    fun repliesDecode() {
        val spawn = assertIs<TerminalFrame.Ok>(frame("terminal-reply.json", "spawn"))
        val spawned = TroupeJson.decodeFromJsonElement(SpawnedTerminal.serializer(), spawn.data)
        assertEquals("terminal-1795449248103-0", spawned.id)
        assertEquals(64, spawned.claim.length)

        val attach = assertIs<TerminalFrame.Ok>(frame("terminal-reply.json", "attach"))
        val attached = TroupeJson.decodeFromJsonElement(TerminalAttachResult.serializer(), attach.data)
        assertEquals("17af201e-f292-4df9-8c7d-f6b61cca93ad", attached.logEpoch)
        assertEquals(TerminalStateSnapshot(cwd = "/fixture/work/proj-w"), attached.snapshot)

        val listed = assertIs<TerminalFrame.Ok>(frame("terminal-reply.json", "list_preserved"))
        val preserved = TroupeJson.decodeFromJsonElement(PreservedTerminals.serializer(), listed.data)
        assertEquals(false, preserved.terminals.single().hasLiveAttachment)

        val refused = assertIs<TerminalFrame.Err>(frame("terminal-reply.json", "revoke_claim"))
        assertEquals("UNAUTHORIZED", refused.code)
        assertEquals("Unauthorized", refused.error)
    }

    @Test
    fun outputAndLifecycleFramesDecode() {
        val data = assertIs<TerminalFrame.Data>(frame("terminal-frame.json", "data"))
        assertEquals(1L, data.seq)
        assertEquals("echo ok\r\n", data.bytes.decodeToString())

        val replay = assertIs<TerminalFrame.Replay>(frame("terminal-frame.json", "replay"))
        assertEquals(0L, replay.latestSeq)
        assertEquals(false, replay.reset)
        assertEquals("/fixture/work/proj-w", replay.snapshot.cwd)

        val exit = assertIs<TerminalFrame.Event>(frame("terminal-frame.json", "event.exit"))
        assertEquals(TerminalEvent.Exit("terminal-1795449249948-1", exitCode = null, signal = null), exit.event)
        val cwd = assertIs<TerminalFrame.Event>(frame("terminal-frame.json", "event.cwd_changed"))
        assertEquals(TerminalEvent.CwdChanged("terminal-1795449248103-0", "/tmp"), cwd.event)
        val lifecycle = assertIs<TerminalFrame.Event>(frame("terminal-frame.json", "event.session_lifecycle"))
        assertEquals(TerminalEvent.Other("terminal-1795449248103-0", "session_lifecycle"), lifecycle.event)
    }

    @Test
    fun anUnreadableFrameIsDropped() {
        assertNull(TerminalCodec.decode("not json"))
        assertNull(TerminalCodec.decode("""{"type":"data","terminalId":"t","seq":"x","data":[]}"""))
        assertIs<TerminalFrame.Ignored>(TerminalCodec.decode("""{"type":"routes.changed","payload":{"routes":[]}}"""))
    }
}
