package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ComputerDevice
import dev.usetroupe.android.core.data.domain.DeviceAsk
import dev.usetroupe.android.core.data.domain.DevicesState
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.session.InMemoryAppearanceSettings
import dev.usetroupe.android.core.data.session.InMemoryConnectionSettings
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.fakes.FakeDevices
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.FakeWorkspaceApi
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.settings.SettingsLink
import dev.usetroupe.android.feature.settings.SettingsRow
import dev.usetroupe.android.nav.computerRows
import dev.usetroupe.android.nav.linkedPages
import dev.usetroupe.android.nav.phoneRows
import dev.usetroupe.android.notifications.NotificationsState
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

/** What the rows of Settings say at their end, and when there is no row at all. */
@OptIn(ExperimentalCoroutinesApi::class)
class SettingsRowsTest {
    @get:Rule
    val main = MainDispatcherRule()

    private fun TestScope.shown(
        sessions: FakeSessions,
        rows: Map<SettingsLink, ComputerRowSource> = computerRows,
        phoneRows: Map<SettingsLink, Flow<SettingsRow?>> = emptyMap(),
    ): () -> Map<SettingsLink, SettingsRow> {
        val vm = SettingsViewModel(
            InMemoryConnectionSettings(), FakeHostsPort(), sessions, InMemoryAppearanceSettings(), AboutThisPhone("Pixel 9", "0.7.2"),
            rows = rows, phoneRows = phoneRows, connectionReport = { "" },
        )
        backgroundScope.launch { vm.rows.collect {} }
        runCurrent()
        return { runCurrent(); vm.rows.value }
    }

    private fun skill(name: String, scope: String = "global") = AgentSkill(name, "", scope, "/skills/$name/SKILL.md")

    @Test
    fun everyRowHasASourceForWhatItSays() {
        linkedPages.forEach { (link, page) -> assertEquals(link.name, link.onThisPhone, page.row == null) }
        val ofThisPhone = linkedPages.filterValues { it.row == null }.keys
        assertEquals(setOf(SettingsLink.Notifications), ofThisPhone)
        assertEquals(ofThisPhone, phoneRows(flowOf(NotificationsState())).keys)
    }

    @Test
    fun skillsAndProjectsCountWhatTheirPagesList() = runTest(main.dispatcher) {
        val rows = shown(FakeSessions(FakeWorkspace(files = FakeWorkspaceApi().apply { skillList = listOf(skill("a"), skill("b", "project")) })))
        assertEquals(SettingsRow("2"), rows()[SettingsLink.Skills])
        assertEquals(SettingsRow("2"), rows()[SettingsLink.Projects])
    }

    @Test
    fun nothingIsSaidBeforeTheComputerHasAnswered() = runTest(main.dispatcher) {
        val computer = FakeWorkspace(projects = ProjectsState())
        val rows = shown(FakeSessions(computer))
        assertEquals(mapOf(SettingsLink.Agents to SettingsRow.Nothing, SettingsLink.Skills to SettingsRow(), SettingsLink.Projects to SettingsRow()), rows())

        computer.projects.value = ProjectsState(loaded = true)
        assertEquals(mapOf(SettingsLink.Agents to SettingsRow.Nothing, SettingsLink.Skills to SettingsRow("None"), SettingsLink.Projects to SettingsRow("0")), rows())
    }

    @Test
    fun aComputerFromBeforeTheSkillsRouteHasNoSkillsRowAndAFailedReadHasNoValue() = runTest(main.dispatcher) {
        val files = FakeWorkspaceApi().apply { skillsFailure = WorkspaceResult.Failed("HTTP_INVOKE_ROUTE_REFUSED", "not a route a phone may use") }
        val old = shown(FakeSessions(FakeWorkspace(files = files)))
        assertFalse(SettingsLink.Skills in old())

        files.skillsFailure = WorkspaceResult.Failed("not_implemented", "unknown request type")
        assertFalse("v0.7.0 has no http.invoke at all", SettingsLink.Skills in shown(FakeSessions(FakeWorkspace(files = files)))())

        files.skillsFailure = WorkspaceResult.Failed("TIMEOUT", "no answer")
        assertEquals(SettingsRow(), shown(FakeSessions(FakeWorkspace(files = files)))()[SettingsLink.Skills])
    }

    @Test
    fun aRowKeepsWhatItSaidWhileTheComputerIsAwayAndIsReadAgainAfter() = runTest(main.dispatcher) {
        var reads = 0
        val answers = MutableSharedFlow<SettingsRow?>()
        val sessions = FakeSessions(FakeWorkspace())
        val rows = shown(sessions, mapOf(SettingsLink.Agents to { flow { reads++; answers.collect { emit(it) } } }))
        assertEquals(SettingsRow(), rows()[SettingsLink.Agents])
        answers.emit(SettingsRow("1 needs sign-in", needsYou = true))
        assertEquals("1 needs sign-in", rows()[SettingsLink.Agents]?.value)

        sessions.setLink(LinkState.Connecting)
        assertEquals("1 needs sign-in", rows()[SettingsLink.Agents]?.value)
        assertEquals(1, reads)

        sessions.setLink(LinkState.Connected(write = true))
        assertEquals("1 needs sign-in", rows()[SettingsLink.Agents]?.value)
        assertEquals(2, reads)
        answers.emit(null)
        assertFalse(SettingsLink.Agents in rows())
    }

    @Test
    fun anAgentThatSignedInTakesItsWarningAway() = runTest(main.dispatcher) {
        val answers = MutableSharedFlow<SettingsRow?>()
        val rows = shown(FakeSessions(FakeWorkspace()), mapOf(SettingsLink.Agents to { answers }))
        rows()
        answers.emit(SettingsRow("1 needs sign-in", needsYou = true))
        assertEquals("1 needs sign-in", rows()[SettingsLink.Agents]?.value)
        answers.emit(SettingsRow.Nothing)
        assertNull(rows()[SettingsLink.Agents]?.value)
    }

    @Test
    fun aRowTheComputerCannotDoStaysAwayWhileItIsAwayAndUntilItSaysOtherwise() = runTest(main.dispatcher) {
        val answers = MutableSharedFlow<SettingsRow?>()
        val sessions = FakeSessions(FakeWorkspace())
        val rows = shown(sessions, mapOf(SettingsLink.Agents to { answers }))
        rows()
        answers.emit(null)
        assertFalse(SettingsLink.Agents in rows())

        sessions.setLink(LinkState.Connecting)
        assertFalse("away", SettingsLink.Agents in rows())
        sessions.setLink(LinkState.Connected(write = true))
        assertFalse("asked again, no answer yet", SettingsLink.Agents in rows())
        answers.emit(SettingsRow())
        assertFalse("the read failed", SettingsLink.Agents in rows())

        answers.emit(SettingsRow("3"))
        assertEquals("the computer was updated", SettingsRow("3"), rows()[SettingsLink.Agents])
    }

    @Test
    fun aReadThatFailsLeavesWhatTheComputerSaidLast() = runTest(main.dispatcher) {
        val files = FakeWorkspaceApi().apply { skillList = listOf(skill("a"), skill("b")) }
        val sessions = FakeSessions(FakeWorkspace(files = files))
        val rows = shown(sessions)
        assertEquals(SettingsRow("2"), rows()[SettingsLink.Skills])

        files.skillsFailure = WorkspaceResult.Failed("TIMEOUT", "no answer")
        sessions.setLink(LinkState.Connecting)
        rows()
        sessions.setLink(LinkState.Connected(write = true))
        assertEquals("the read failed", SettingsRow("2"), rows()[SettingsLink.Skills])

        sessions.setLink(LinkState.Connecting)
        assertEquals("away again", SettingsRow("2"), rows()[SettingsLink.Skills])
    }

    @Test
    fun theSkillsCountIsNeverTheOneOfAnotherProject() = runTest(main.dispatcher) {
        val files = FakeWorkspaceApi().apply { skillList = listOf(skill("a"), skill("b", "project")) }
        val computer = FakeWorkspace(files = files)
        val sessions = FakeSessions(computer)
        val rows = shown(sessions)
        assertEquals(SettingsRow("2"), rows()[SettingsLink.Skills])

        sessions.setLink(LinkState.Connecting)
        computer.projects.value = Fixtures.projects.copy(activeProjectId = ProjectId("p-api"))
        assertEquals(SettingsRow(), rows()[SettingsLink.Skills])
        assertEquals(SettingsRow("2"), rows()[SettingsLink.Projects])

        files.skillList = listOf(skill("a"))
        sessions.setLink(LinkState.Connected(write = true))
        assertEquals(SettingsRow("1"), rows()[SettingsLink.Skills])

        sessions.setLink(LinkState.Connecting)
        computer.projects.value = Fixtures.projects
        assertEquals("what it said for this project", SettingsRow("2"), rows()[SettingsLink.Skills])
    }

    @Test
    fun anotherComputerNeverShowsTheValuesOfTheLast() = runTest(main.dispatcher) {
        val sessions = FakeSessions(FakeWorkspace())
        val rows = shown(sessions, mapOf(SettingsLink.Agents to { ws -> if (ws.hostId == Fixtures.HOST_A) flowOf(SettingsRow("3")) else MutableSharedFlow() }))
        assertEquals("3", rows()[SettingsLink.Agents]?.value)
        sessions.links.value += Fixtures.HOST_B to LinkState.Connected(write = true)
        sessions.workspace.value = FakeWorkspace(hostId = Fixtures.HOST_B)
        assertEquals(SettingsRow(), rows()[SettingsLink.Agents])
    }

    @Test
    fun aSourceThatBreaksLeavesItsRowWithoutAValueAndTheOthersAlone() = runTest(main.dispatcher) {
        val rows = shown(
            FakeSessions(FakeWorkspace()),
            mapOf(SettingsLink.Agents to { error("bad reply") }, SettingsLink.Devices to { flowOf(SettingsRow("2")) }),
        )
        assertEquals(mapOf(SettingsLink.Agents to SettingsRow(), SettingsLink.Devices to SettingsRow("2")), rows())
    }

    @Test
    fun devicesSaysHowManyWaitAndElseHowManyThereAre() = runTest(main.dispatcher) {
        val devices = FakeDevices()
        val phone = ComputerDevice(DeviceId("phone"), "Pixel 9", "android", lastSeen = 0, access = DeviceAccess.FullControl)
        val browser = ComputerDevice(DeviceId("browser"), "Firefox on Linux", "web", lastSeen = 0, access = DeviceAccess.ViewOnly, ask = DeviceAsk.Connect)
        val rows = shown(FakeSessions(FakeWorkspace().apply { this.devices = devices }))

        devices.show(phone, browser)
        assertEquals(SettingsRow("1 waiting", needsYou = true), rows()[SettingsLink.Devices])
        devices.show(phone, browser.copy(ask = null))
        assertEquals(SettingsRow("2"), rows()[SettingsLink.Devices])
    }

    @Test
    fun aPhoneThatMayNotManageDevicesHasNoDevicesRow() = runTest(main.dispatcher) {
        val devices = FakeDevices().apply { state.value = DevicesState.NotAllowed }
        assertFalse(SettingsLink.Devices in shown(FakeSessions(FakeWorkspace().apply { this.devices = devices }))())
        devices.state.value = DevicesState.Unsupported
        assertFalse(SettingsLink.Devices in shown(FakeSessions(FakeWorkspace().apply { this.devices = devices }))())
    }

    @Test
    fun aRowOfThisPhoneNeedsNoComputer() = runTest(main.dispatcher) {
        val summary = MutableStateFlow<SettingsRow?>(SettingsRow("Needs you, failed"))
        val rows = shown(FakeSessions(), phoneRows = mapOf(SettingsLink.Notifications to summary))
        assertEquals(mapOf(SettingsLink.Notifications to SettingsRow("Needs you, failed")), rows())
    }
}
