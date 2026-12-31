package dev.usetroupe.android.ui

import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import dev.usetroupe.android.fakes.ConnectorComputer
import dev.usetroupe.android.fakes.ConnectorComputer.Companion.LINEAR
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.connectors.CatalogEvent
import dev.usetroupe.android.feature.settings.connectors.CatalogListUi
import dev.usetroupe.android.feature.settings.connectors.CatalogRow
import dev.usetroupe.android.feature.settings.connectors.InstallUi
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** Adding a connector from the catalog, over a computer that answers in the JSON of the wire. */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectorCatalogViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val studio = ConnectorComputer(LINEAR)
    private val computer = MutableStateFlow<SettingsComputer?>(SettingsComputer(Fixtures.HOST_A, "Studio", ComputerStatus.Online))
    private lateinit var sessions: FakeSessions
    private lateinit var shared: ConnectorsViewModel
    private lateinit var vm: ConnectorCatalogViewModel

    private fun item(name: String, state: String = "installable", reason: String = "null", title: String? = null) =
        """{"name":"$name","title":${title?.let { "\"$it\"" }},"description":"About $name","version":"1.2.0","status":"active","state":"$state","reason":$reason,
            "defaultOption":${if (state == "installable") """{"kind":"remote","index":0}""" else "null"},"repositoryUrl":null,"hasIcon":false}"""

    private fun page(vararg items: String, next: String? = null, sample: Boolean = true) =
        """{"updatedAt":null,"sample":$sample,"items":[${items.joinToString(",")}],"nextCursor":${next?.let { "\"$it\"" }},"total":${items.size}}"""

    /** Answers a search by its words and cursor. */
    private fun catalog(answer: (query: String?, cursor: String?) -> String) {
        studio.replies["search_mcp_catalog"] = { sent -> WsResult.Ok(answer(sent["query"]?.jsonPrimitive?.contentOrNull, sent["cursor"]?.jsonPrimitive?.contentOrNull)) }
    }

    private fun TestScope.open() {
        sessions = FakeSessions(studio.on(Fixtures.HOST_A, backgroundScope))
        shared = ConnectorsViewModel(sessions) { _, _, _ -> null }
        vm = ConnectorCatalogViewModel(sessions.workspace, computer, shared)
        vm.onOpened()
        backgroundScope.launch { vm.whileShown() }
        runCurrent()
    }

    private fun list() = vm.state.value.list as CatalogListUi.Ready

    private fun installs() {
        studio.reply("describe_mcp_install", """{"outcome":"form","form":{"source":$SOURCE,"choice":{"kind":"remote","index":0},"title":"Weather Tools","fields":[$KEY]}}""")
        studio.reply("plan_mcp_install", """{"outcome":"plan","plan":$PLAN}""")
        studio.reply("commit_mcp_install", COMMITTED)
        studio.reply("cancel_mcp_install", "{}")
        // The computer reads the row and the form from one entry, so both have its title.
        catalog { _, _ -> page(item("io.example/weather", title = "Weather Tools")) }
    }

    @Test
    fun itSaysWhatIsAddedAndWhyOneCannotBe() = runTest(main.dispatcher) {
        catalog { _, _ -> page(item("io.example/weather"), item("io.example/db", "needs-runtime", """{"code":"needs-runtime","runtime":"docker"}"""), item("io.example/src", "source-only")) }
        open()
        assertEquals(
            listOf(
                CatalogRow("io.example/weather", "weather", "About io.example/weather"),
                CatalogRow("io.example/db", "db", "About io.example/db", cannot = "Install Docker on Studio first."),
                CatalogRow("io.example/src", "src", "About io.example/src", cannot = "The catalog has only its source code."),
            ),
            list().items,
        )
        assertEquals("the small list has no popular ones", 1, studio.asked("search_mcp_catalog").size)
    }

    @Test
    fun twoWithOneNameSayWhoseTheyAre() = runTest(main.dispatcher) {
        catalog { _, _ ->
            page(item("com.paypal/mcp"), item("io.github.paypal/mcp"), item("com.notion/mcp"), item("io.example/one", title = "Notes"), item("io.example/two", title = "Notes"))
        }
        open()
        assertEquals(
            listOf("Paypal (com.paypal)", "Paypal (io.github.paypal)", "Notion", "Notes (io.example/one)", "Notes (io.example/two)"),
            list().items.map { it.title },
        )
    }

    @Test
    fun thePopularOnesComeInTheirOrderAndGoWhileSomethingIsSearched() = runTest(main.dispatcher) {
        catalog { query, _ ->
            when (query) {
                null -> page(item("io.example/weather"), sample = false)
                "app.linear/linear" -> page(item("app.linear/linear"), sample = false)
                "com.stripe/mcp" -> page(item("com.stripe/mcp"), sample = false)
                else -> page(item("io.example/like-$query"), sample = false)
            }
        }
        open()
        assertEquals(listOf("app.linear/linear", "com.stripe/mcp"), list().popular.map { it.id })
        vm.onEvent(CatalogEvent.Search("web"))
        advanceTimeBy(251)
        assertEquals(emptyList<CatalogRow>(), list().popular)
        assertEquals(listOf("io.example/like-web"), list().items.map { it.id })
    }

    @Test
    fun onlyTheLastWordsAreSearchedAndTheListStaysUntilTheirAnswer() = runTest(main.dispatcher) {
        catalog { query, _ -> page(item("io.example/${query ?: "all"}")) }
        open()
        vm.onEvent(CatalogEvent.Search("we"))
        advanceTimeBy(100)
        vm.onEvent(CatalogEvent.Search(" web "))
        advanceTimeBy(200)
        assertEquals("io.example/all", list().items.single().id)
        advanceTimeBy(51)
        assertEquals("io.example/web", list().items.single().id)
        assertEquals(listOf(null, "web"), studio.asked("search_mcp_catalog").map { it["query"]?.jsonPrimitive?.contentOrNull })
    }

    @Test
    fun aSlowSearchKeepsTheListAndNeverLoadsOverIt() = runTest(main.dispatcher) {
        catalog { query, _ -> page(item("io.example/${query ?: "all"}")) }
        open()
        val seen = mutableListOf<CatalogListUi>()
        backgroundScope.launch { vm.state.collect { seen += it.list } }
        studio.holds["search_mcp_catalog"] = CompletableDeferred()
        vm.onEvent(CatalogEvent.Search("web"))
        advanceTimeBy(26_000)
        assertEquals("io.example/all", list().items.single().id)
        studio.holds.getValue("search_mcp_catalog").complete(Unit)
        runCurrent()
        assertEquals("io.example/web", list().items.single().id)
        assertFalse(CatalogListUi.Loading in seen)
    }

    @Test
    fun theNextPageComesOnceAndAddsNoItemTwice() = runTest(main.dispatcher) {
        catalog { _, cursor -> if (cursor == null) page(item("a/1"), item("a/2"), next = "2") else page(item("a/2"), item("a/3")) }
        open()
        assertTrue(list().more)
        studio.holds["search_mcp_catalog"] = CompletableDeferred()
        vm.onEvent(CatalogEvent.More)
        vm.onEvent(CatalogEvent.More)
        assertTrue(list().loadingMore)
        studio.holds.getValue("search_mcp_catalog").complete(Unit)
        runCurrent()
        assertEquals(listOf("a/1", "a/2", "a/3"), list().items.map { it.id })
        assertFalse(list().more)
        assertEquals(2, studio.asked("search_mcp_catalog").size)
    }

    @Test
    fun aCatalogThatDidNotComeCanBeAskedAgain() = runTest(main.dispatcher) {
        studio.replies["search_mcp_catalog"] = { WsResult.Failed(RequestFailure.Timeout) }
        open()
        assertEquals(CatalogListUi.Failed("Couldn't read the catalog."), vm.state.value.list)
        catalog { _, _ -> page(item("io.example/weather")) }
        vm.onEvent(CatalogEvent.Retry)
        runCurrent()
        assertEquals("io.example/weather", list().items.single().id)
    }

    @Test
    fun nothingIsAddedBeforeTheReviewIsApproved() = runTest(main.dispatcher) {
        installs()
        open()
        vm.onEvent(CatalogEvent.Add("io.example/weather"))
        runCurrent()
        assertEquals(listOf("API key"), (vm.state.value.install as InstallUi.Fields).fields.map { it.label })
        vm.onEvent(CatalogEvent.Type("header:Authorization:key", "sk-live"))
        vm.onEvent(CatalogEvent.Review)
        runCurrent()

        val sheet = vm.state.value.install as InstallUi.Review
        assertEquals("Add Weather Tools?", sheet.review.title)
        assertEquals(
            listOf("https://weather.example/mcp", "Every agent on Studio, from the next chat on", "About io.example/weather"),
            sheet.review.facts.map { it.value }.take(3),
        )
        assertEquals(listOf("Connects to", "Who can use it", "Its publisher says"), sheet.review.facts.map { it.label }.take(3))
        assertEquals(listOf("This sends data from your chats to another server."), sheet.review.warnings.map { it.text })
        assertFalse("sk-live" in vm.state.value.toString())
        assertFalse("a secret does not go out for a review", "sk-live" in studio.asked("plan_mcp_install").toString())
        assertEquals(0, studio.asked("commit_mcp_install").size + studio.asked("store_write").size)

        vm.onEvent(CatalogEvent.Approve)
        runCurrent()
        assertNull(vm.state.value.install)
        assertEquals("weather-tools is added. The next chat can use it.", shared.toast.value?.text)
        assertTrue(""""url":"https://weather.example/mcp"""" in studio.saved())
        assertTrue(list().items.single().added)
    }

    @Test
    fun aClosedSheetTellsTheComputerAndAddsNothing() = runTest(main.dispatcher) {
        installs()
        open()
        vm.onEvent(CatalogEvent.Add("io.example/weather"))
        vm.onEvent(CatalogEvent.Type("header:Authorization:key", "sk-live"))
        vm.onEvent(CatalogEvent.Review)
        runCurrent()
        vm.onEvent(CatalogEvent.Close)
        runCurrent()
        assertNull(vm.state.value.install)
        assertEquals(1, studio.asked("cancel_mcp_install").size)
        assertEquals(0, studio.asked("store_write").size)
        assertNull(shared.toast.value)
    }

    @Test
    fun anotherComputerHasItsOwnCatalogAndNoSheet() = runTest(main.dispatcher) {
        installs()
        open()
        vm.onEvent(CatalogEvent.Add("io.example/weather"))
        runCurrent()
        val laptop = ConnectorComputer().apply { holds["search_mcp_catalog"] = CompletableDeferred() }
        laptop.reply("search_mcp_catalog", page(item("io.example/laptop")))
        computer.value = SettingsComputer(Fixtures.HOST_B, "Laptop", ComputerStatus.Online)
        assertEquals(CatalogListUi.Loading, vm.state.value.list)
        sessions.workspace.value = laptop.on(Fixtures.HOST_B, backgroundScope)
        runCurrent()
        assertNull(vm.state.value.install)
        assertEquals(CatalogListUi.Loading, vm.state.value.list)
        laptop.holds.getValue("search_mcp_catalog").complete(Unit)
        runCurrent()
        assertEquals("io.example/laptop", list().items.single().id)
    }

    private companion object {
        const val SOURCE = """{"kind":"catalog","name":"io.example/weather","version":"1.2.0"}"""
        const val KEY = """{"id":"header:Authorization:key","label":"API key","target":{"kind":"header","name":"Authorization"},"variable":"key","isRequired":true,"isSecret":true,
            "format":"string","choices":null,"default":null,"placeholder":null,"description":null}"""
        const val CONFIG = """{"transport":"http","url":"https://weather.example/mcp","headers":[{"name":"Authorization","isSecret":true}]}"""
        const val PLAN = """{"planId":"plan-1234abcd","name":"weather-tools","source":$SOURCE,"choice":{"kind":"remote","index":0},"expiresAt":"2026-11-01T00:10:00Z",
            "config":$CONFIG,"form":[$KEY],"consentView":{"transport":"http","command":null,"argv":[],"url":"https://weather.example/mcp","env":[],"headers":[],
            "hostMounts":[],"warnings":["sends-data-remote"],"provenance":null},"launchDigest":"digest-0123456789abcdef"}"""
        const val COMMITTED = """{"name":"weather-tools","config":$CONFIG,"secrets":[{"slot":"header","name":"Authorization","value":"Bearer sk-live"}],
            "provenance":{"name":"io.example/weather","version":"1.2.0","kind":"remote","index":0,"repositoryId":"R_1"},"launchDigest":"digest-0123456789abcdef"}"""
    }
}
