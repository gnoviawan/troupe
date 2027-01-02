package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.API
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.EVENTS
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.FILES
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.STRANGE
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.list
import dev.usetroupe.android.core.data.domain.FakeHostLink
import dev.usetroupe.android.core.data.domain.Fixtures
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.model.ConnectorTransport
import dev.usetroupe.android.core.model.McpCapabilities
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.StoreWriteReply
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class ConnectorsRepositoryTest : PlatformTest() {
    private val link = FakeHostLink()

    private var ids = 0

    private fun TestScope.repository() = ConnectorsRepository(link, backgroundScope, idFactory = { "new-${++ids}" }).also { runCurrent() }

    private fun ConnectorsRepository.shown() = assertIs<ConnectorsState.Ready>(state.value).connectors.map { "${it.name} ${if (it.enabled) "on" else "off"}" }

    private fun writes() = link.callsOf(WsRequestType.StoreWrite).map { it.payload as StoreWritePayload }

    @Test
    fun `the list follows the watch and leaves out what it cannot start`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, STRANGE, EVENTS, FILES.replace("Files", "Second with this id"), """{"id":"canvas-mcp-1","name":"Old canvas","command":"x"}"""))
        val repository = repository()
        assertEquals(ConnectorsState.Loading, repository.state.value)

        store.watch()

        assertEquals(listOf("Files on", "Events off"), repository.shown())
    }

    @Test
    fun `a switch writes the whole list with every field it does not know`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, STRANGE, API))
        val repository = repository()
        store.watch()

        val saved = assertIs<ConnectorSave.Saved>(repository.setEnabled("stdio", false))

        assertEquals(false, saved.connector?.enabled)
        val expected = Fixtures.json(list(FILES.replace("\"enabled\":true", "\"enabled\":false"), STRANGE, API))
        assertEquals(StoreWritePayload("shared/lww/acp/mcp-servers", expected, baseRevision = 7), writes().single())
        assertEquals(listOf("Files off", "HTTP API on"), repository.shown())
    }

    @Test
    fun `a write the host dropped for another device is made again over that list`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, API))
        val repository = repository()
        store.watch()
        store.others += list(FILES, API, EVENTS)

        assertIs<ConnectorSave.Saved>(repository.setEnabled("http", false))

        assertEquals(listOf(7L, 8L), writes().map { it.baseRevision })
        assertEquals(Fixtures.json(list(FILES, API.replace("true", "false"), EVENTS)), store.value)
        assertEquals(listOf("Files on", "HTTP API off", "Events off"), repository.shown())
    }

    @Test
    fun `a connector another device removed meanwhile is gone and not brought back`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, API))
        val repository = repository()
        store.watch()
        store.others += list(API)

        assertEquals(ConnectorSave.Gone, repository.setEnabled("stdio", false))

        assertEquals(Fixtures.json(list(API)), store.value)
        assertEquals(listOf("HTTP API on"), repository.shown())
    }

    @Test
    fun `a list that never stops changing ends in a failure that shows the list as it is`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val repository = repository()
        store.watch()
        repeat(9) { store.others += list(FILES, API.replace("HTTP API", "Round $it")) }

        assertIs<ConnectorSave.Failed>(repository.setEnabled("stdio", false))

        assertEquals(5, writes().size)
        assertEquals(listOf("Files on", "Round 4 on"), repository.shown())
    }

    @Test
    fun `a switch shows at once and goes back when the host refuses`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val repository = repository()
        store.watch()
        var during: List<String>? = null
        link.on(WsRequestType.StoreWrite) {
            during = repository.shown()
            WsResult.Err(WsError(WsErrorCode("STORE_VALUE_TOO_LARGE"), "too large"))
        }

        assertEquals(ConnectorSave.Failed("STORE_VALUE_TOO_LARGE", "too large"), repository.setEnabled("stdio", false))

        assertEquals(listOf("Files off"), during)
        assertEquals(listOf("Files on"), repository.shown())
    }

    @Test
    fun `a removed connector goes back to its place`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, STRANGE, API))
        val repository = repository()
        store.watch()

        val undo = assertNotNull(assertIs<ConnectorRemoval.Removed>(repository.remove("stdio")).undo)
        assertEquals(Fixtures.json(list(STRANGE, API)), store.value)
        assertIs<ConnectorSave.Saved>(repository.putBack(undo))
        assertEquals(Fixtures.json(list(FILES, STRANGE, API)), store.value)

        val before = writes().size
        assertIs<ConnectorSave.Saved>(repository.putBack(undo))
        assertEquals(before, writes().size, "a second undo has nothing to do")
    }

    @Test
    fun `an added connector is on and an edit keeps what the app does not know`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val repository = repository()
        store.watch()

        assertIs<ConnectorSave.Saved>(repository.add(" Docs ", ConnectorLaunch.Remote("https://docs.example/mcp")))
        val before = (repository.state.value as ConnectorsState.Ready).connectors.first { it.id == "stdio" }.launch
        assertIs<ConnectorSave.Saved>(repository.edit("stdio", "Notes", LaunchEdit(before, ConnectorLaunch.Command("notes"))))

        assertEquals(
            Fixtures.json(
                list(
                    """{"id":"stdio","type":"stdio","name":"Notes","command":"notes","args":[],"env":[],"enabled":true,"color":"teal"}""",
                    """{"id":"new-1","type":"http","name":"Docs","url":"https://docs.example/mcp","headers":[],"enabled":true}""",
                ),
            ),
            store.value,
        )
        assertTrue(repository.nameTaken("Docs"))
        assertFalse(repository.nameTaken("Docs", except = "new-1"))
        assertIs<ConnectorSave.Failed>(repository.add("Docs", ConnectorLaunch.Remote("docs.example")))
    }

    @Test
    fun `the same add after a lost answer is one entry`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val repository = repository()
        store.watch()
        val docs = ConnectorLaunch.Remote("https://docs.example/mcp")
        store.lostAnswers = 1

        assertIs<ConnectorSave.Failed>(repository.add("Docs", docs))
        assertEquals("Docs", assertIs<ConnectorSave.Saved>(repository.add(" Docs", docs)).connector?.name)
        assertEquals(listOf("Files on", "Docs on"), repository.shown())

        assertIs<ConnectorSave.Saved>(repository.add("Docs", docs))
        assertEquals(listOf("Files on", "Docs on", "Docs on"), repository.shown(), "a later add is a new one")
    }

    @Test
    fun `a change goes on when the screen that made it is left`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, API))
        val repository = repository()
        store.watch()
        val answer = link.hold(WsRequestType.StoreRead)

        val screen = launch { repository.setEnabled("stdio", false) }
        screen.cancel()
        answer.complete(Unit)
        runCurrent()

        assertEquals(Fixtures.json(list(FILES.replace("\"enabled\":true", "\"enabled\":false"), API)), store.value)
        assertEquals(listOf("Files off", "HTTP API on"), repository.shown())
    }

    @Test
    fun `an answer that comes after a newer list does not bring the older one back`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, API))
        val repository = repository()
        store.watch()
        val answer = link.hold(WsRequestType.StoreWrite)
        val mine = Fixtures.json(list(FILES.replace("\"enabled\":true", "\"enabled\":false"), API))
        link.on(WsRequestType.StoreWrite) { WsResult.Ok(StoreWriteReply(8, mine, merged = false)) }

        val saved = async { repository.setEnabled("stdio", false) }
        store.value = Fixtures.json(list(FILES.replace("\"enabled\":true", "\"enabled\":false"), API.replace("true", "false")))
        store.watch()
        answer.complete(Unit)

        assertIs<ConnectorSave.Saved>(saved.await())
        assertEquals(listOf("Files off", "HTTP API off"), repository.shown())
    }

    @Test
    fun `the second of two quick switches shows at once too`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, API))
        val repository = repository()
        store.watch()
        val answer = link.hold(WsRequestType.StoreRead)

        launch { repository.setEnabled("stdio", false) }
        launch { repository.setEnabled("http", false) }
        assertEquals(listOf("Files off", "HTTP API off"), repository.shown())

        answer.complete(Unit)
        runCurrent()
        assertEquals(listOf("Files off", "HTTP API off"), repository.shown())
        assertEquals(Fixtures.json(list(FILES.replace("\"enabled\":true", "\"enabled\":false"), API.replace("true", "false"))), store.value)
    }

    @Test
    fun `a switch shows at once while the list is read`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, API))
        val repository = repository()
        store.watch()
        link.hold(WsRequestType.StoreRead)

        backgroundScope.launch { repository.refresh() }
        backgroundScope.launch { repository.setEnabled("stdio", false) }

        assertEquals(listOf("Files off", "HTTP API on"), repository.shown())
    }

    @Test
    fun `a read that ends after the watch told a newer list does not show the older one`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val repository = repository()
        store.watch()
        val answer = link.hold(WsRequestType.StoreRead)
        var reads = 0
        val newer = Fixtures.json(list(FILES, API))
        link.on(WsRequestType.StoreRead) { WsResult.Ok(if (reads++ == 0) StoreReadReply(Fixtures.json(list(FILES)), 7) else StoreReadReply(newer, 8)) }

        val refreshed = async { repository.refresh() }
        store.value = newer
        store.watch()
        answer.complete(Unit)
        refreshed.await()

        assertEquals(listOf("Files on", "HTTP API on"), repository.shown())
    }

    @Test
    fun `a change on a computer that is removed fails and does not hang its screen`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val computer = CoroutineScope(backgroundScope.coroutineContext + Job())
        val repository = ConnectorsRepository(link, computer) { "new" }
        store.watch()
        link.hold(WsRequestType.StoreRead)

        val saved = async { repository.setEnabled("stdio", false) }
        computer.cancel()

        assertIs<ConnectorSave.Failed>(saved.await())
    }

    @Test
    fun `an old list that is a bare array stays one`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, "[$FILES]")
        val repository = repository()
        store.watch()
        repository.setEnabled("stdio", false)
        assertEquals(Fixtures.json("[${FILES.replace("\"enabled\":true", "\"enabled\":false")}]"), store.value)
    }

    @Test
    fun `a list in an unknown form is never written over`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, """{"_version":9,"data":{"servers":[]}}""")
        val repository = repository()
        store.watch()

        assertEquals(ConnectorsState.Unreadable, repository.state.value)
        assertIs<ConnectorSave.Failed>(repository.add("Docs", ConnectorLaunch.Remote("https://docs.example/mcp")))
        assertTrue(writes().isEmpty())
        assertTrue(repository.forLaunch(null).listUnread)
    }

    /** The host saves an agent's install without a watch frame (`acp/host_mcp/mcp_install.rs` `update_as_host`). */
    @Test
    fun `a chat gets a connector the watch did not tell about`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val repository = repository()
        store.watch()
        store.value = Fixtures.json(list(FILES, API))

        assertEquals(listOf("stdio", "http"), repository.forLaunch(null).ids)
        assertEquals(listOf("Files on", "HTTP API on"), repository.shown())
    }

    @Test
    fun `a chat gets the list the watch told when the computer does not answer`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES))
        val repository = repository()
        store.watch()
        link.failWith(WsRequestType.StoreRead, RequestFailure.Timeout)

        val launch = repository.forLaunch(null)

        assertEquals(listOf("stdio"), launch.ids)
        assertFalse(launch.listUnread)
    }

    @Test
    fun `a chat that starts while a switch is on its way starts with the switch`() = runTest(UnconfinedTestDispatcher()) {
        val store = StoreScript(link, list(FILES, API))
        val repository = repository()
        store.watch()
        val answer = link.hold(WsRequestType.StoreRead)

        launch { repository.setEnabled("stdio", false) }
        val launch = async { repository.forLaunch(null) }
        answer.complete(Unit)

        assertEquals(listOf("http"), launch.await().ids)
    }

    @Test
    fun `a start that waits a while for a list nobody knows says so until it goes on`() = runTest {
        StoreScript(link, list(FILES))
        val repository = repository()
        val answer = link.hold(WsRequestType.StoreRead)
        val said = mutableListOf<Boolean>()
        backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) { repository.holdsStart.collect { said += it } }

        val launch = async { repository.forLaunch(null) }
        advanceTimeBy(3_900)
        runCurrent()
        assertEquals(listOf(false), said)
        advanceTimeBy(200)
        runCurrent()
        assertEquals(listOf(false, true), said)

        answer.complete(Unit)
        assertEquals(listOf("stdio"), launch.await().ids)
        runCurrent()
        assertEquals(listOf(false, true, false), said)
    }

    @Test
    fun `a computer that does not answer holds a start for five seconds when the list is known`() = runTest {
        val store = StoreScript(link, list(FILES, API))
        val repository = repository()
        store.watch()
        runCurrent()
        link.hold(WsRequestType.StoreRead)
        val before = testScheduler.currentTime

        val launch = repository.forLaunch(null)

        assertEquals(5_000, testScheduler.currentTime - before)
        assertEquals(listOf("stdio", "http"), launch.ids)
        assertFalse(launch.listUnread)
    }

    @Test
    fun `a connector that was just turned off stays out while its change waits for the computer`() = runTest {
        val store = StoreScript(link, list(FILES, API))
        val repository = repository()
        store.watch()
        runCurrent()
        link.hold(WsRequestType.StoreRead)
        backgroundScope.launch { repository.setEnabled("stdio", false) }
        runCurrent()

        assertEquals(listOf("http"), repository.forLaunch(null).ids)
    }

    /** `acp-mcp-persistence.test.ts` `selects enabled supported transports and reports unsupported servers`. */
    @Test
    fun `a chat gets what is on and its agent can use`() = runTest(UnconfinedTestDispatcher()) {
        StoreScript(link, list(FILES, API, EVENTS.replace("false", "true"), FILES.replace("stdio\",\"type", "off\",\"type").replace("\"enabled\":true", "\"enabled\":false")))
        val repository = repository()

        val http = repository.forLaunch(AgentCapabilities(mcpCapabilities = McpCapabilities(http = true)))
        assertEquals(listOf("stdio", "http"), http.ids)
        assertEquals(listOf(SkippedConnector("sse", "Events", ConnectorTransport.Sse)), http.skipped)
        assertEquals(
            listOf(
                Fixtures.json("""{"type":"stdio","name":"Files","command":"npx","args":["-y","files"],"env":[{"name":"KEY","value":"sk-1"}]}"""),
                Fixtures.json("""{"type":"http","name":"HTTP API","url":"https://example.com/mcp","headers":[]}"""),
            ),
            http.servers,
        )
        assertFalse("sk-1" in http.toString())

        assertEquals(listOf("stdio"), repository.forLaunch(AgentCapabilities()).ids)
        assertEquals(listOf("stdio", "http", "sse"), repository.forLaunch(null).ids, "an agent that did not say gets them all")
    }
}
