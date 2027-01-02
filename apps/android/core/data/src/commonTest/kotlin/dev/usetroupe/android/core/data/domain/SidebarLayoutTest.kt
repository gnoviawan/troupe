package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.StoreWriteReply
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Pins and the archive over the record every device shares, and what they do to the chat list. */
@OptIn(ExperimentalCoroutinesApi::class)
class SidebarLayoutTest : PlatformTest() {
    private class Host(val link: FakeHostLink, val chats: ChatsRepository, val places: SidebarLayoutRepository) {
        suspend fun layout(value: String) = link.watchFlow(WsWatchName.Store, "shared/cas/sidebar/layout").emit(
            Fixtures.watch(
                """{"type":"watch","watch":"store","scope":"shared/cas/sidebar/layout","revision":{"hostEpoch":"e","n":1},"reset":true,"state":$value}""",
            ),
        )

        fun row(id: String) = chats.chats.value.first { it.id.value == id }

        /** The value of each `store_write`, in order. */
        fun written() = link.callsOf(WsRequestType.StoreWrite).map { it.payload as StoreWritePayload }
    }

    /** A host that lists [index] and stores what it is sent. */
    private suspend fun TestScope.host(index: String = CHATS): Host {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListPersistedSessions, Fixtures.sessions(index))
        link.on(WsRequestType.StoreWrite) { WsResult.Ok(StoreWriteReply(revision = 2, value = (it as StoreWritePayload).value, merged = false)) }
        var command = 0
        val places = SidebarLayoutRepository(link, backgroundScope) { "cmd-${++command}" }
        val chats = ChatsRepository(link, backgroundScope, places, clock = { 1_798_390_000_000 })
        runCurrent()
        return Host(link, chats, places)
    }

    @Test
    fun `an archived chat leaves the lists but keeps its row and its pin`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{"a":{"pinKey":"V","archivedAt":1797780454787.0},"b":{"pinKey":"l"}}}}}""")

        assertEquals(1_797_780_454_787, host.row("a").archivedAt)
        assertTrue(host.row("a").pinned)
        assertTrue(host.row("b").pinned)
        assertEquals(listOf("b", "c"), host.chats.chatsOf(ProjectId("p")).first().map { it.id.value })
    }

    @Test
    fun `a pin goes below the last pin of its project and keeps every field this app does not know`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        val stored = """{"_version":1,"data":{"version":1,"groups":{"g":{"name":"Work","key":"V"}},"focusMode":false,"later":[1.0],""" +
            """"chats":{"a":{"pinKey":"V"},"elsewhere":{"pinKey":"z"},"b":{"orderKey":"k","folderId":"f","colour":"red"}}}}"""
        host.layout("""{"exists":true,"value":$stored}""")

        assertEquals(PlaceResult.Saved, host.chats.setPinned(SessionId("b"), true))

        val sent = host.written().single()
        assertEquals(Fixtures.json(stored), sent.expected)
        assertEquals("cmd-1", sent.commandId)
        assertNull(sent.baseRevision)
        assertEquals(
            Fixtures.json(
                """{"_version":1,"data":{"version":1,"groups":{"g":{"name":"Work","key":"V"}},"focusMode":false,"later":[1.0],""" +
                    """"chats":{"a":{"pinKey":"V"},"elsewhere":{"pinKey":"z"},"b":{"orderKey":"k","folderId":"f","colour":"red","pinKey":"l"}}}}""",
            ),
            sent.value,
        )
        assertTrue(host.row("b").pinned)
    }

    @Test
    fun `the first pin of a project takes the middle key`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{"other":{"pinKey":"l"}}}}}""")

        host.chats.setPinned(SessionId("a"), true)
        host.chats.setPinned(SessionId("other"), false)

        assertEquals(
            listOf(
                Fixtures.json("""{"other":{"pinKey":"l"},"a":{"pinKey":"V"}}"""),
                Fixtures.json("""{"a":{"pinKey":"V"}}"""),
            ),
            host.written().map { Fixtures.obj(Fixtures.obj(Fixtures.obj(it.value)["data"]!!))["chats"] },
        )
    }

    @Test
    fun `archive and bring back write the time and take it away again`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{"a":{"pinKey":"V"}}}}}""")

        assertEquals(PlaceResult.Saved, host.chats.setArchived(SessionId("a"), true))
        assertTrue(host.row("a").archived)
        assertEquals(PlaceResult.Saved, host.chats.setArchived(SessionId("a"), false))
        assertFalse(host.row("a").archived)
        assertTrue(host.row("a").pinned)

        assertEquals(
            listOf(
                Fixtures.json("""{"_version":1,"data":{"version":1,"chats":{"a":{"pinKey":"V","archivedAt":1798390000000}}}}"""),
                Fixtures.json("""{"_version":1,"data":{"version":1,"chats":{"a":{"pinKey":"V"}}}}"""),
            ),
            host.written().map { it.value },
        )
    }

    @Test
    fun `asking for what is already so writes nothing`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{"a":{"pinKey":"V","archivedAt":5}}}}}""")

        assertEquals(PlaceResult.Saved, host.chats.setPinned(SessionId("a"), true))
        assertEquals(PlaceResult.Saved, host.chats.setArchived(SessionId("a"), true))
        assertEquals(PlaceResult.Saved, host.chats.setArchived(SessionId("b"), false))

        assertTrue(host.written().isEmpty())
    }

    @Test
    fun `when another device wrote first the change is applied to what it wrote`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{}}}}""")
        val theirs = """{"_version":1,"data":{"version":1,"chats":{"b":{"archivedAt":7}}}}"""
        var writes = 0
        host.link.on(WsRequestType.StoreWrite) {
            if (++writes == 1) CAS_FAILED else WsResult.Ok(StoreWriteReply(revision = 9, value = (it as StoreWritePayload).value, merged = false))
        }
        host.link.respond(WsRequestType.StoreRead, StoreReadReply(Fixtures.json(theirs), revision = 8))

        assertEquals(PlaceResult.Saved, host.chats.setArchived(SessionId("a"), true))

        val second = host.written()[1]
        assertEquals(Fixtures.json(theirs), second.expected)
        assertEquals("cmd-2", second.commandId)
        assertEquals(
            Fixtures.json("""{"_version":1,"data":{"version":1,"chats":{"b":{"archivedAt":7},"a":{"archivedAt":1798390000000}}}}"""),
            second.value,
        )
        assertEquals(listOf("a", "b"), host.chats.chats.value.filter { it.archived }.map { it.id.value }.sorted())
    }

    @Test
    fun `a race lost three times gives up and shows what the host holds`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{}}}}""")
        host.link.on(WsRequestType.StoreWrite) { CAS_FAILED }
        host.link.respond(WsRequestType.StoreRead, StoreReadReply(Fixtures.json("""{"_version":1,"data":{"version":1,"chats":{}}}"""), revision = 8))

        assertEquals("STORE_CAS_FAILED", (host.chats.setArchived(SessionId("a"), true) as PlaceResult.Failed).code)
        assertEquals(3, host.written().size)
        assertFalse(host.row("a").archived)
    }

    @Test
    fun `an archive shows at once and goes back when the computer refuses a view-only device`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{}}}}""")
        host.link.refuse(WsRequestType.StoreWrite, "forbidden", "this connection is view-only")
        val gate = host.link.hold(WsRequestType.StoreWrite)

        val result = async { host.chats.setArchived(SessionId("a"), true) }
        runCurrent()
        assertTrue(host.row("a").archived)
        gate.complete(Unit)

        assertEquals(PlaceResult.NotAllowed, result.await())
        assertFalse(host.row("a").archived)
    }

    @Test
    fun `no answer is a failure and the next frame tells the truth`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{}}}}""")
        host.link.failWith(WsRequestType.StoreWrite, RequestFailure.Closed)

        assertNull((host.chats.setArchived(SessionId("a"), true) as PlaceResult.Failed).code)
        assertFalse(host.row("a").archived)
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{"a":{"archivedAt":1798390000000}}}}}""")
        assertTrue(host.row("a").archived)
    }

    @Test
    fun `without a layout on the computer nothing is written and nothing moves`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        assertFalse(host.chats.noLayoutYet.value)
        host.layout("""{"exists":false}""")
        assertTrue(host.chats.noLayoutYet.value)
        host.link.respond(WsRequestType.StoreRead, NO_LAYOUT)
        val gate = host.link.hold(WsRequestType.StoreRead)

        val pin = async { host.chats.setPinned(SessionId("a"), true) }
        runCurrent()
        assertFalse(host.row("a").pinned)
        gate.complete(Unit)

        assertEquals(PlaceResult.NoLayoutYet, pin.await())
        assertEquals(PlaceResult.NoLayoutYet, host.chats.setArchived(SessionId("a"), true))
        assertTrue(host.written().isEmpty())
        assertFalse(host.row("a").pinned)
        assertFalse(host.row("a").archived)
    }

    @Test
    fun `a layout that is gone after a lost race is not made again`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        val stored = """{"_version":1,"data":{"version":1,"groups":{"g":{"name":"Work","key":"V"}},"chats":{}}}"""
        host.layout("""{"exists":true,"value":$stored}""")
        assertFalse(host.chats.noLayoutYet.value)
        host.link.on(WsRequestType.StoreWrite) { CAS_FAILED }
        host.link.respond(WsRequestType.StoreRead, NO_LAYOUT)

        assertEquals(PlaceResult.NoLayoutYet, host.chats.setArchived(SessionId("a"), true))

        assertEquals(Fixtures.json(stored), host.written().single().expected)
        assertFalse(host.row("a").archived)
        assertTrue(host.chats.noLayoutYet.value)
    }

    @Test
    fun `a layout the watch missed is read and written over`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":false}""")
        val stored = """{"_version":1,"data":{"version":1,"groups":{"g":{"name":"Work","key":"V"}},"chats":{}}}"""
        host.link.respond(WsRequestType.StoreRead, StoreReadReply(Fixtures.json(stored), revision = 8))

        assertEquals(PlaceResult.Saved, host.chats.setPinned(SessionId("a"), true))

        val sent = host.written().single()
        assertEquals(Fixtures.json(stored), sent.expected)
        assertEquals(
            Fixtures.json("""{"_version":1,"data":{"version":1,"groups":{"g":{"name":"Work","key":"V"}},"chats":{"a":{"pinKey":"V"}}}}"""),
            sent.value,
        )
        assertFalse(host.chats.noLayoutYet.value)
    }

    @Test
    fun `a computer that cannot read its store is a failure and not a missing layout`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":false}""")
        host.link.refuse(WsRequestType.StoreRead, "STORE_UNAVAILABLE", "the store is not available")

        assertEquals(
            PlaceResult.Failed("STORE_UNAVAILABLE", "the store is not available"),
            host.chats.setPinned(SessionId("a"), true),
        )
        assertTrue(host.written().isEmpty())
    }

    @Test
    fun `an undo while the archive is still being written shows at once and is written after it`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{"a":{"pinKey":"V"}}}}}""")
        val gate = host.link.hold(WsRequestType.StoreWrite)

        val archive = async { host.chats.setArchived(SessionId("a"), true) }
        runCurrent()
        assertTrue(host.row("a").archived)
        val undo = async { host.chats.setArchived(SessionId("a"), false) }
        runCurrent()
        assertFalse(host.row("a").archived)
        gate.complete(Unit)

        assertEquals(listOf<PlaceResult>(PlaceResult.Saved, PlaceResult.Saved), listOf(archive.await(), undo.await()))
        assertFalse(host.row("a").archived)
        assertEquals(
            listOf(
                Fixtures.json("""{"_version":1,"data":{"version":1,"chats":{"a":{"pinKey":"V","archivedAt":1798390000000}}}}"""),
                Fixtures.json("""{"_version":1,"data":{"version":1,"chats":{"a":{"pinKey":"V"}}}}"""),
            ),
            host.written().map { it.value },
        )
    }

    @Test
    fun `what another device writes while a write is out stays on screen`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{}}}}""")
        val gate = host.link.hold(WsRequestType.StoreWrite)

        val result = async { host.chats.setArchived(SessionId("a"), true) }
        runCurrent()
        // The computer took this write, then another device's on top of it, and both came before the reply.
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{"a":{"archivedAt":1798390000000},"b":{"pinKey":"V"}}}}}""")
        gate.complete(Unit)

        assertEquals(PlaceResult.Saved, result.await())
        assertTrue(host.row("a").archived)
        assertTrue(host.row("b").pinned)
    }

    @Test
    fun `a pin made before the computer's first answer shows at once`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.places.seed(SidebarLayout(mapOf("b" to ChatPlace(pinKey = "V", archivedAt = 5))))
        val gate = host.link.hold(WsRequestType.StoreRead)
        host.link.respond(WsRequestType.StoreRead, StoreReadReply(Fixtures.json("""{"_version":1,"data":{"version":1,"chats":{}}}"""), revision = 3))

        val pin = async { host.chats.setPinned(SessionId("a"), true) }
        val back = async { host.chats.setArchived(SessionId("b"), false) }
        runCurrent()
        assertTrue(host.row("a").pinned)
        assertFalse(host.row("b").archived)
        assertTrue(host.row("b").pinned)
        gate.complete(Unit)

        assertEquals(PlaceResult.Saved, pin.await())
        assertEquals(PlaceResult.Saved, back.await())
        assertTrue(host.row("a").pinned)
    }

    @Test
    fun `a change made before the computer's first answer goes back when the read fails`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.places.seed(SidebarLayout(mapOf("b" to ChatPlace(pinKey = "V"))))
        host.link.failWith(WsRequestType.StoreRead, RequestFailure.Closed)

        assertTrue(host.chats.setPinned(SessionId("a"), true) is PlaceResult.Failed)

        assertFalse(host.row("a").pinned)
        assertTrue(host.row("b").pinned)
    }

    @Test
    fun `a layout the desktop makes while the phone reads is not taken for a missing one`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.layout("""{"exists":false}""")
        host.link.respond(WsRequestType.StoreRead, NO_LAYOUT)
        val gate = host.link.hold(WsRequestType.StoreRead)

        val pin = async { host.chats.setPinned(SessionId("a"), true) }
        runCurrent()
        val made = """{"_version":1,"data":{"version":1,"groups":{"g":{"name":"Work","key":"V"}},"chats":{}}}"""
        host.layout("""{"exists":true,"value":$made}""")
        gate.complete(Unit)

        assertEquals(PlaceResult.Saved, pin.await())
        assertEquals(Fixtures.json(made), host.written().single().expected)
        assertFalse(host.chats.noLayoutYet.value)
        assertTrue(host.row("a").pinned)
    }

    @Test
    fun `the reply to a read of a key the store does not have says there is no layout`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        host.link.respond(WsRequestType.StoreRead, NO_LAYOUT)
        assertFalse(host.chats.noLayoutYet.value)

        assertEquals(PlaceResult.NoLayoutYet, host.chats.setPinned(SessionId("a"), true))
        assertTrue(host.chats.noLayoutYet.value)
        assertTrue(host.written().isEmpty())
    }

    @Test
    fun `a newer layout is neither shown nor written over`() = runTest(UnconfinedTestDispatcher()) {
        val host = host()
        assertFalse(host.chats.newerLayout.value)
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":2,"chats":{"a":{"archivedAt":5}}}}}""")
        assertTrue(host.chats.newerLayout.value)

        assertFalse(host.row("a").archived)
        assertEquals("LAYOUT_UNSUPPORTED", (host.chats.setArchived(SessionId("a"), true) as PlaceResult.Failed).code)
        assertTrue(host.written().isEmpty())
    }

    @Test
    fun `a chat that switched agents keeps the place written under its old id`() = runTest(UnconfinedTestDispatcher()) {
        val host = host("[${chat("old", at = 1)},${chat("new", at = 2, more = ""","continuedFrom":"old"""")}]")
        host.layout("""{"exists":true,"value":{"_version":1,"data":{"version":1,"chats":{"old":{"archivedAt":5}}}}}""")

        assertTrue(host.row("new").archived)
        host.chats.setArchived(SessionId("new"), false)

        assertEquals(Fixtures.json("""{"_version":1,"data":{"version":1,"chats":{}}}"""), host.written().single().value)
        assertFalse(host.row("new").archived)
    }

    private companion object {
        /** `store_read` of a key the store does not have (`ws/store.rs` `handle_store_read`). */
        val NO_LAYOUT: StoreReadReply =
            TroupeJson.decodeFromString(StoreReadReply.serializer(), """{"value":null,"revision":0,"clientInstanceId":null}""")

        val CAS_FAILED = WsResult.Err(WsError(WsErrorCode("STORE_CAS_FAILED"), "store write rejected: value changed concurrently"))

        fun chat(id: String, at: Long, project: String = "p", more: String = "") =
            """{"storageKey":"$id","sessionId":"$id","projectId":"$project","cwd":"/$project","title":"$id","createdAt":$at,"lastActivityAt":$at,""" +
                """"status":"active","messageCount":1,"toolCount":0,"lastSeq":1,"resumeEligible":true$more}"""

        val CHATS = "[${chat("a", at = 3)},${chat("b", at = 2)},${chat("c", at = 1)},${chat("other", at = 4, project = "q")}]"
    }
}
