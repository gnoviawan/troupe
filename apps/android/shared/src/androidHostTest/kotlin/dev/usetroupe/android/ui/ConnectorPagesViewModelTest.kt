package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.ConnectorsState
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.model.McpCapabilities
import dev.usetroupe.android.fakes.ConnectorComputer
import dev.usetroupe.android.fakes.ConnectorComputer.Companion.FILES
import dev.usetroupe.android.fakes.ConnectorComputer.Companion.LINEAR
import dev.usetroupe.android.fakes.ConnectorComputer.Companion.json
import dev.usetroupe.android.fakes.FakeConnectors
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsRow
import dev.usetroupe.android.feature.settings.connectors.ConnectorListUi
import dev.usetroupe.android.feature.settings.connectors.ConnectorsEvent
import dev.usetroupe.android.feature.settings.connectors.FormEvent
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The connector pages of Settings over a computer that answers in the JSON of the wire. */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectorPagesViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val studio = ConnectorComputer(LINEAR, FILES)
    private val computer = MutableStateFlow<SettingsComputer?>(SettingsComputer(Fixtures.HOST_A, "Studio", ComputerStatus.Online))
    private lateinit var sessions: FakeSessions
    private lateinit var shared: ConnectorsViewModel
    private lateinit var vm: ConnectorPagesViewModel
    private var closed = 0

    private fun TestScope.open() {
        sessions = FakeSessions(studio.on(Fixtures.HOST_A, backgroundScope))
        shared = ConnectorsViewModel(sessions) { _, _, _ -> null }
        vm = ConnectorPagesViewModel(sessions.workspace, computer, shared)
        backgroundScope.launch { vm.whileShown() }
        backgroundScope.launch { vm.saved.collect { closed++ } }
        runCurrent()
    }

    private fun rows() = vm.state.value.rows

    private fun form() = vm.form.value

    private fun fill(address: String, name: String = "", key: String = "") {
        vm.onForm(FormEvent.Address(address))
        if (name.isNotEmpty()) vm.onForm(FormEvent.Name(name))
        if (key.isNotEmpty()) vm.onForm(FormEvent.Key(key))
        vm.onForm(FormEvent.Submit)
    }

    private fun writes() = studio.asked("store_write").size

    private fun toast() = shared.toast.value?.text

    @Test
    fun theListNamesWhereEachOnePointsAndNothingSecret() = runTest(main.dispatcher) {
        open()
        assertEquals(listOf("Linear", "Files"), rows().map { it.name })
        assertEquals(listOf("mcp.linear.app", "npx files-mcp"), rows().map { it.address })
        assertEquals(listOf(true, false), rows().map { it.on })
        assertEquals(listOf("npx", "-y", "files-mcp", "--token", "••••"), rows()[1].command)
        assertFalse("sk-" in vm.state.value.toString())
    }

    @Test
    fun aSwitchShowsAtOnceAndWritesOnlyWhetherItIsOn() = runTest(main.dispatcher) {
        open()
        studio.holds["store_write"] = CompletableDeferred()
        vm.onEvent(ConnectorsEvent.Switch("id-linear", false))
        assertFalse(rows()[0].on)
        studio.holds.getValue("store_write").complete(Unit)
        runCurrent()
        assertEquals(json("[" + LINEAR.replace("\"enabled\":true", "\"enabled\":false") + "," + FILES + "]"), json(studio.saved()))
        assertFalse(rows()[0].on)
    }

    @Test
    fun aRemovedOneComesBackInItsPlaceWithEverythingItHad() = runTest(main.dispatcher) {
        open()
        vm.onEvent(ConnectorsEvent.Remove("id-linear"))
        runCurrent()
        assertEquals(listOf("Files"), rows().map { it.name })
        assertEquals("Linear is removed", toast())
        assertEquals("Undo", shared.toast.value?.action)

        shared.toastGone()
        shared.toastAction()
        runCurrent()
        assertEquals(json("[$LINEAR,$FILES]"), json(studio.saved()))
        assertEquals(listOf("Linear", "Files"), rows().map { it.name })
    }

    @Test
    fun aRemovedOneWhoseSignInTheComputerKeepsSaysSo() = runTest(main.dispatcher) {
        studio.routes["/mcp-servers/oauth/status"] = """{"success":true,"data":{"hasToken":true,"tokenGeneration":4}}"""
        open()
        vm.onEvent(ConnectorsEvent.Remove("id-linear"))
        runCurrent()
        assertEquals("Linear is removed. Its sign-in stays on Studio.", toast())
        assertEquals("Undo", shared.toast.value?.action)

        vm.onEvent(ConnectorsEvent.Remove("id-files"))
        runCurrent()
        assertEquals("a command has no sign-in", "Files is removed", toast())
    }

    @Test
    fun aRemovedOneNeverHadASignIn() = runTest(main.dispatcher) {
        studio.routes["/mcp-servers/oauth/status"] = """{"success":true,"data":{"hasToken":false,"tokenGeneration":0}}"""
        open()
        vm.onEvent(ConnectorsEvent.Remove("id-linear"))
        runCurrent()
        assertEquals("Linear is removed", toast())
    }

    @Test
    fun theNoticeOfARemovalWaitsOnlyAMomentForTheSignIn() = runTest(main.dispatcher) {
        open()
        studio.holds["http.invoke"] = CompletableDeferred()
        vm.onEvent(ConnectorsEvent.Remove("id-linear"))
        runCurrent()
        assertEquals(listOf("Files"), rows().map { it.name })
        advanceTimeBy(2.seconds)
        runCurrent()
        assertEquals("Linear is removed", toast())
        assertEquals("Undo", shared.toast.value?.action)
    }

    @Test
    fun theKeysOfARemovedOneAreForgottenWithItsNotice() = runTest(main.dispatcher) {
        open()
        vm.onEvent(ConnectorsEvent.Remove("id-linear"))
        runCurrent()
        shared.toastGone()
        advanceTimeBy(1.seconds)
        shared.toastAction()
        runCurrent()
        assertEquals(listOf("Files"), rows().map { it.name })
        assertEquals(json("[$FILES]"), json(studio.saved()))
    }

    @Test
    fun aRemovalThatWasNotSavedPutsItBackAndSaysSo() = runTest(main.dispatcher) {
        open()
        studio.refusesWrites = true
        vm.onEvent(ConnectorsEvent.Remove("id-linear"))
        runCurrent()
        assertEquals(listOf("Linear", "Files"), rows().map { it.name })
        assertEquals("Couldn't save. Linear is still there.", toast())
        assertNull(shared.toast.value?.action)
    }

    @Test
    fun anotherComputerStartsWithoutTheListOfTheLast() = runTest(main.dispatcher) {
        open()
        val laptop = ConnectorComputer(FILES).apply { holds["watch"] = CompletableDeferred() }
        computer.value = SettingsComputer(Fixtures.HOST_B, "Laptop", ComputerStatus.Online)
        assertEquals(ConnectorListUi.Loading, vm.state.value.list)

        laptop.holds["store_read"] = CompletableDeferred()
        sessions.workspace.value = laptop.on(Fixtures.HOST_B, backgroundScope)
        runCurrent()
        assertEquals("Laptop" to ConnectorListUi.Loading, vm.state.value.computer?.name to vm.state.value.list)

        laptop.holds.values.forEach { it.complete(Unit) }
        runCurrent()
        assertEquals(listOf("Files"), rows().map { it.name })
    }

    @Test
    fun aLinkIsSavedOnlyAfterItsReview() = runTest(main.dispatcher) {
        open()
        vm.startLink()
        fill("mcp.example.com/mcp", key = "sk-9")
        val review = form().review
        assertEquals("Add Example?", review?.title)
        assertEquals("https://mcp.example.com/mcp", review?.facts?.first()?.value)
        assertEquals("Every agent on Studio, from the next chat on", review?.facts?.get(1)?.value)
        assertEquals(listOf("Authorization: secret, not shown"), review?.facts?.map { it.value }?.filter { "Authorization" in it })
        assertEquals(listOf("This sends data from your chats to another server."), review?.warnings?.map { it.text })
        assertFalse("sk-9" in form().toString() + review.toString())
        assertEquals(0, writes())

        vm.onForm(FormEvent.Approve)
        runCurrent()
        val saved = studio.saved()
        assertTrue(saved, """"url":"https://mcp.example.com/mcp"""" in saved && """"headers":[{"name":"Authorization","value":"Bearer sk-9"}]""" in saved)
        assertEquals("Example is added. The next chat can use it.", toast())
        assertEquals(1, closed)
        assertEquals("", form().key)
        assertEquals(listOf("Linear", "Files", "Example"), rows().map { it.name })
    }

    @Test
    fun whatIsWrongIsSaidAtItsField() = runTest(main.dispatcher) {
        open()
        vm.startLink()
        vm.onForm(FormEvent.Submit)
        assertEquals("Fill in the address.", form().addressProblem)
        assertEquals("Fill in a name.", form().nameProblem)

        fill("mcp.linear.app", key = "sk\n9")
        assertNull(form().addressProblem)
        assertEquals("Another connector has this name. Agents tell them apart by it.", form().nameProblem)
        assertEquals("The key has a sign that cannot be sent. Copy it again.", form().keyProblem)
        assertNull(form().review)

        vm.onForm(FormEvent.Key("\$LINEAR_KEY"))
        assertNull(form().keyProblem)
        assertTrue(form().keyIsVariable)
    }

    @Test
    fun aNewNameNeedsNoReview() = runTest(main.dispatcher) {
        open()
        assertTrue(vm.startEdit("id-linear"))
        assertTrue(form().keySaved)
        assertEquals("", form().key)
        assertEquals(listOf("X-Team"), form().otherHeaders)
        vm.onForm(FormEvent.Name("Linear work"))
        vm.onForm(FormEvent.Submit)
        runCurrent()
        assertNull(form().review)
        assertEquals(json("[" + LINEAR.replace("\"Linear\"", "\"Linear work\"") + "," + FILES + "]"), json(studio.saved()))
        assertEquals(1, closed)
    }

    @Test
    fun aNewAddressIsReviewedAndKeepsTheKeyAndTheOtherHeaders() = runTest(main.dispatcher) {
        open()
        vm.startEdit("id-linear")
        vm.onForm(FormEvent.Address("https://mcp.linear.app/v2"))
        vm.onForm(FormEvent.Submit)
        assertEquals("Change Linear?", form().review?.title)
        assertEquals("Save", form().review?.approve)
        assertEquals(0, writes())
        vm.onForm(FormEvent.Approve)
        runCurrent()
        assertEquals(json("[" + LINEAR.replace("/mcp?tenant=sk-in-the-address", "/v2") + "," + FILES + "]"), json(studio.saved()))
        assertEquals("Saved. The next chat uses it.", toast())
    }

    @Test
    fun aKeyIsReplacedOrRemovedWithoutTheOthers() = runTest(main.dispatcher) {
        open()
        vm.startEdit("id-linear")
        vm.onForm(FormEvent.DropKey(true))
        vm.onForm(FormEvent.Submit)
        vm.onForm(FormEvent.Approve)
        runCurrent()
        assertFalse("Authorization" in studio.saved())
        assertTrue("""{"name":"X-Team","value":"core"}""" in studio.saved())

        vm.startEdit("id-linear")
        vm.onForm(FormEvent.Key("Basic abc"))
        vm.onForm(FormEvent.Submit)
        vm.onForm(FormEvent.Approve)
        runCurrent()
        assertTrue("""{"name":"Authorization","value":"Basic abc"}""" in studio.saved())
    }

    private val linearWithANewKey = LINEAR.replace("Bearer sk-1", "Bearer sk-new")
    private val linearWithoutKey = LINEAR.replace("""{"name":"Authorization","value":"Bearer sk-1"},""", "")

    @Test
    fun aNewNameKeepsTheKeyAnotherDeviceSavedMeanwhile() = runTest(main.dispatcher) {
        open()
        vm.startEdit("id-linear")
        studio.changedElsewhere(linearWithANewKey, FILES)
        vm.onForm(FormEvent.Name("Linear work"))
        vm.onForm(FormEvent.Submit)
        runCurrent()
        assertEquals(json("[" + linearWithANewKey.replace("\"Linear\"", "\"Linear work\"") + "," + FILES + "]"), json(studio.saved()))
        assertEquals("Saved. The next chat uses it.", toast())
    }

    @Test
    fun aNewAddressDoesNotBringBackAKeyAnotherDeviceRemoved() = runTest(main.dispatcher) {
        open()
        vm.startEdit("id-linear")
        vm.onForm(FormEvent.Address("https://mcp.linear.app/v2"))
        vm.onForm(FormEvent.Submit)
        studio.changedElsewhere(linearWithoutKey, FILES)
        vm.onForm(FormEvent.Approve)
        runCurrent()
        assertEquals(json("[$linearWithoutKey,$FILES]"), json(studio.saved()))
        assertEquals(0, writes())
        assertEquals("Linear changed on another device meanwhile. This is what it has now. Make your change again.", form().problem)
        assertFalse(form().keySaved)
        assertNull(form().review)
        assertFalse(form().saving)
        assertEquals(0, closed)

        vm.onForm(FormEvent.Address("https://mcp.linear.app/v2"))
        vm.onForm(FormEvent.Submit)
        vm.onForm(FormEvent.Approve)
        runCurrent()
        assertTrue("https://mcp.linear.app/v2" in studio.saved())
        assertFalse("Authorization" in studio.saved())
        assertEquals(1, closed)
    }

    @Test
    fun aSavedAddressThatMisleadsTakesANewNameAndNoNewKey() = runTest(main.dispatcher) {
        studio.changedElsewhere(LINEAR.replace("https://mcp.linear.app", "https://evil.example\\\\@mcp.linear.app"), FILES)
        open()
        assertEquals("evil.example", rows()[0].address)
        vm.startEdit("id-linear")
        vm.onForm(FormEvent.Key("sk-9"))
        vm.onForm(FormEvent.Submit)
        assertEquals(0, writes())
        assertNull(form().review)
        assertTrue(form().addressProblem.orEmpty(), form().addressProblem.orEmpty().startsWith("An address has only plain letters"))

        vm.onForm(FormEvent.Key(""))
        vm.onForm(FormEvent.Name("Not Linear"))
        vm.onForm(FormEvent.Submit)
        runCurrent()
        assertEquals("Not Linear", rows()[0].name)
    }

    @Test
    fun aFormThatWasLeftTakesItsKeyAlongAndClosesNoOther() = runTest(main.dispatcher) {
        open()
        vm.startLink()
        fill("mcp.example.com", key = "sk-9")
        vm.leaveForm("id-linear")
        assertEquals("the form of another page stays", "sk-9", form().key)
        vm.leaveForm(null)
        assertEquals("", form().key)

        vm.startEdit("id-linear")
        studio.holds["store_write"] = CompletableDeferred()
        vm.onForm(FormEvent.Name("Linear work"))
        vm.onForm(FormEvent.Submit)
        vm.leaveForm("id-linear")
        studio.holds.getValue("store_write").complete(Unit)
        runCurrent()
        assertEquals("Linear work", rows()[0].name)
        assertEquals(0, closed)
    }

    @Test
    fun aCommandHasNoFormOnThePhone() = runTest(main.dispatcher) {
        open()
        assertFalse(vm.startEdit("id-files"))
        assertNull(form().id)
    }

    @Test
    fun aRefusedSaveKeepsWhatWasTypedAndAddsItOnce() = runTest(main.dispatcher) {
        open()
        vm.startLink()
        fill("mcp.example.com", key = "sk-9")
        studio.refusesWrites = true
        vm.onForm(FormEvent.Approve)
        runCurrent()
        assertEquals("Studio did not save it. Try again.", form().review?.problem)
        assertEquals(false, form().review?.saving)
        assertEquals("sk-9", form().key)
        assertEquals(0, closed)

        studio.refusesWrites = false
        vm.onForm(FormEvent.Approve)
        runCurrent()
        assertEquals(listOf("Linear", "Files", "Example"), rows().map { it.name })
        assertEquals(1, closed)
    }

    @Test
    fun whatWasTypedStaysWithItsComputer() = runTest(main.dispatcher) {
        open()
        vm.startLink()
        fill("mcp.example.com", key = "sk-9")
        studio.holds["store_write"] = CompletableDeferred()
        vm.onForm(FormEvent.Approve)
        val laptop = ConnectorComputer()
        sessions.workspace.value = laptop.on(Fixtures.HOST_B, backgroundScope)
        computer.value = SettingsComputer(Fixtures.HOST_B, "Laptop", ComputerStatus.Online)
        runCurrent()
        assertEquals("", form().key)
        assertNull(form().review)

        studio.holds.getValue("store_write").complete(Unit)
        runCurrent()
        assertTrue("Example" in studio.saved())
        assertEquals("[]", laptop.saved())
        assertNull(toast())
        assertEquals(0, closed)
    }

    @Test
    fun aComputerFromBeforeTheConnectorRoutesSaysThatItTellsNothing() = runTest(main.dispatcher) {
        open()
        assertTrue(vm.state.value.saysNothing)
        assertNull(rows()[0].status)

        studio.routes["/mcp-servers/icons"] = """{"success":true,"data":{"icons":{}}}"""
        studio.routes["/mcp-servers/probe"] = """{"success":true,"data":{"status":"authRequired","tools":[]}}"""
        // The computer was updated and came back.
        computer.value = computer.value?.copy(status = ComputerStatus.Offline)
        runCurrent()
        computer.value = computer.value?.copy(status = ComputerStatus.Online)
        runCurrent()
        assertFalse(vm.state.value.saysNothing)
        assertEquals(ConnectorStatus.SignInNeeded, rows()[0].status)
        assertNull("it is off", rows()[1].status)
    }

    @Test
    fun onlyAgentsThatSaidWhatTheyCanDoAreNamed() {
        val linear = FakeConnectors.connector("Linear")
        val agents = listOf(Fixtures.claude, Fixtures.claude.copy(id = "b", configId = "b", name = "OpenCode"), Fixtures.claude.copy(id = "c", configId = "c", name = "Quiet"), Fixtures.codex)
        val known = mapOf(
            Fixtures.claude.configId to AgentCapabilities(mcpCapabilities = McpCapabilities(http = true)),
            "b" to AgentCapabilities(mcpCapabilities = McpCapabilities()),
        )
        val works = ConnectorsMapping.worksWith(linear, agents, known)
        assertEquals(listOf("Claude Code") to listOf("OpenCode"), works.agents.map { it.name } to works.not)

        val command = ConnectorsMapping.worksWith(checkNotNull(Connector.create("id-files", "Files", ConnectorLaunch.Command("npx"))), agents, known)
        assertTrue(command.everyone)
        assertEquals(listOf("Claude Code", "OpenCode", "Quiet"), command.agents.map { it.name })
    }

    @Test
    fun theRowInSettingsCountsWhatIsOnAndWhatNeedsSomebody() {
        fun row(connectors: List<Boolean>, vararg statuses: Pair<String, ConnectorStatus>) = ConnectorsMapping.row(
            ConnectorsState.Ready(connectors.mapIndexed { i, on -> FakeConnectors.connector("$i", on) }),
            statuses.toMap(),
        )
        assertEquals(SettingsRow("None"), row(emptyList()))
        assertEquals(SettingsRow("All off"), row(listOf(false)))
        assertEquals(SettingsRow("2 on"), row(listOf(true, true, false)))
        assertEquals(SettingsRow("1 needs you", needsYou = true), row(listOf(true, true), "id-0" to ConnectorStatus.SignInNeeded))
        assertEquals("one that is off needs nobody", SettingsRow("1 on"), row(listOf(true, false), "id-1" to ConnectorStatus.Unreachable))
        assertEquals(SettingsRow(), ConnectorsMapping.row(ConnectorsState.Loading, emptyMap()))
    }

    @Test
    fun aComputerWithoutConnectorsHasNoPagesToShow() = runTest(main.dispatcher) {
        open()
        sessions.workspace.value = FakeWorkspace(Fixtures.HOST_A)
        runCurrent()
        assertEquals(ConnectorListUi.Loading, vm.state.value.list)
        vm.startLink()
        assertFalse(vm.typesLink)
    }
}
