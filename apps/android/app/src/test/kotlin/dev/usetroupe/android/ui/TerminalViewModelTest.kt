package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.terminal.TerminalKey
import dev.usetroupe.android.core.terminal.TerminalLinkState
import dev.usetroupe.android.core.terminal.TerminalStatus
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.feature.projects.shell.HostEntry
import dev.usetroupe.android.feature.projects.shell.HostLink
import dev.usetroupe.android.feature.projects.shell.ProjectEntry
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.terminal.SessionSheet
import dev.usetroupe.android.feature.projects.terminal.SnapshotsEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalListEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalListPhase
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalStatusUi
import dev.usetroupe.android.terminal.InMemoryTerminalNotes
import java.time.ZoneOffset
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class TerminalViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val project = ProjectEntry(id = "p-alpha", name = "alpha-app")
    private val shell = MutableStateFlow(ShellUiState(project = project, host = HostEntry(id = "host-a", name = "Studio")))
    private val hub = FakeTerminalHub()
    private val notes = InMemoryTerminalNotes()
    private val workspace = FakeWorkspace()
    private val sessions = FakeSessions(workspace)
    private var now = NOW

    private fun TestScope.vm(port: FakeTerminalPort = FakeTerminalPort(hub)): TerminalViewModel {
        val vm = TerminalViewModel(sessions, port, notes, shell, clock = { now }, zone = ZoneOffset.UTC, locale = Locale.UK)
        backgroundScope.launch { vm.list.collect {} }
        backgroundScope.launch { vm.session.collect {} }
        backgroundScope.launch { vm.snapshots.collect {} }
        runCurrent()
        return vm
    }

    private fun TestScope.navs(vm: TerminalViewModel): List<TerminalNav> {
        val seen = mutableListOf<TerminalNav>()
        backgroundScope.launch { vm.nav.collect { seen += it } }
        return seen
    }

    @Test
    fun theListLoadsUntilTheHostsSetArrivesThenShowsIt() = runTest(main.dispatcher) {
        val vm = vm()
        assertEquals(TerminalListPhase.Loading, vm.list.value.phase)

        hub.sets.value = mapOf(project.id to listOf(FakeTerminalHub.entry("t-1", project.id, attached = true)))
        runCurrent()

        val state = vm.list.value
        assertEquals(TerminalListPhase.Ready, state.phase)
        assertEquals("Studio", state.computerName)
        assertEquals(listOf("Terminal 1"), state.rows.map { it.name })
        assertEquals(TerminalStatusUi.NotOpen(elsewhere = true), state.rows.single().status)
    }

    @Test
    fun withoutAProjectOrAComputerTheListSaysWhy() = runTest(main.dispatcher) {
        val noHub = vm(FakeTerminalPort(null))
        assertEquals(TerminalListPhase.Unavailable("Terminals show here once Studio is connected."), noHub.list.value.phase)

        shell.value = shell.value.copy(project = null)
        runCurrent()
        assertEquals(TerminalListPhase.NoProject, noHub.list.value.phase)
    }

    @Test
    fun aViewOnlyDeviceCannotStartTerminals() = runTest(main.dispatcher) {
        val vm = vm()
        hub.link.value = TerminalLinkState.Live(write = false)
        runCurrent()
        assertTrue(vm.list.value.readOnly)
    }

    @Test
    fun newTerminalRunsThePickedCommandTakesItsNameAndOpens() = runTest(main.dispatcher) {
        hub.sets.value = mapOf(project.id to emptyList())
        val vm = vm()
        val nav = navs(vm)

        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewRun("bun test"))
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()

        assertEquals(listOf(TerminalNav.OpenSession("terminal-1")), nav)
        assertNull(vm.list.value.newTerminal)
        assertEquals("bun test", vm.list.value.rows.single().name)
        assertEquals(listOf("bun test\r"), hub.handle("terminal-1").sent)
        assertEquals(listOf("bun test"), notes.load(sessions.activeHostId.value!!, project.id).history.map { it.command })
        assertEquals(null, hub.spawned.single().second)
    }

    @Test
    fun newTerminalStartsInTheProjectsFolder() = runTest(main.dispatcher) {
        workspace.projects.value = ProjectsState(
            projects = listOf(Project(ProjectId(project.id), project.name, color = "blue", path = "/work/alpha-app")),
            loaded = true,
        )
        hub.sets.value = mapOf(project.id to emptyList())
        val vm = vm()

        vm.onList(TerminalListEvent.NewTerminal)
        assertEquals("/work/alpha-app", vm.list.value.newTerminal?.folder)
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()

        assertEquals("/work/alpha-app", hub.spawned.single().second)
    }

    @Test
    fun aRefusedSpawnKeepsTheSheetWithTheReason() = runTest(main.dispatcher) {
        hub.refuse = "Terminal limit reached"
        val vm = vm()
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()

        val sheet = vm.list.value.newTerminal!!
        assertEquals("Terminal limit reached", sheet.error)
        assertFalse(sheet.opening)
    }

    @Test
    fun theSessionSendsTypingAndKeysAndLearnsCommands() = runTest(main.dispatcher) {
        val vm = vm()
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()
        vm.show("terminal-1")
        runCurrent()
        val handle = hub.handle("terminal-1")

        vm.onSession(TerminalSessionEvent.Input("echo hello"))
        vm.onSession(TerminalSessionEvent.Key(TerminalKey.Enter))
        vm.onSession(TerminalSessionEvent.Control('c'))
        vm.onSession(TerminalSessionEvent.Input("ls\n"))
        runCurrent()

        assertEquals(listOf("echo hello", "^c", "ls\r"), handle.sent)
        assertEquals(listOf(TerminalKey.Enter), handle.keys)
        assertEquals(listOf("ls", "echo hello"), notes.load(sessions.activeHostId.value!!, project.id).history.map { it.command })
        assertEquals("Terminal 1", vm.session.value!!.name)
        assertEquals("zsh · alpha-app", vm.session.value!!.detail)
    }

    @Test
    fun scrolledBackTheViewHoldsItsLinesAndCountsNewOnes() = runTest(main.dispatcher) {
        val vm = vm()
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()
        vm.show("terminal-1")
        runCurrent()
        val handle = hub.handle("terminal-1")
        handle.scrollback = (1..10).map { line("h$it") }
        handle.screen.value = screen("terminal-1", listOf("s1", "s2", "s3", "s4"), scrollback = 10)
        runCurrent()

        vm.onSession(TerminalSessionEvent.Scroll(2))
        runCurrent()
        assertEquals(listOf("h9", "h10", "s1", "s2"), vm.session.value!!.lines.map { it.text })
        assertNull(vm.session.value!!.cursor)

        // Three lines scroll in: the view stays on the same lines and counts them.
        handle.scrollback = (1..13).map { line("h$it") }
        handle.screen.value = screen("terminal-1", listOf("s4", "n1", "n2", "n3"), scrollback = 13)
        runCurrent()
        val held = vm.session.value!!
        assertEquals(5, held.scrolledBack)
        assertEquals(3, held.newLines)
        assertEquals(listOf("h9", "h10", "h11", "h12"), held.lines.map { it.text })

        vm.onSession(TerminalSessionEvent.JumpToLatest)
        runCurrent()
        assertEquals(0, vm.session.value!!.scrolledBack)
        assertEquals(0, vm.session.value!!.newLines)
        assertEquals("n3", vm.session.value!!.lines.last().text)
    }

    @Test
    fun renameIsKeptOnThisPhone() = runTest(main.dispatcher) {
        val vm = vm()
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()
        vm.show("terminal-1")
        runCurrent()

        vm.onSession(TerminalSessionEvent.StartRename)
        runCurrent()
        assertEquals(SessionSheet.Rename("Terminal 1"), vm.session.value!!.sheet)
        vm.onSession(TerminalSessionEvent.RenameDraft("dev server"))
        vm.onSession(TerminalSessionEvent.RenameSave)
        runCurrent()

        assertEquals("dev server", vm.session.value!!.name)
        assertNull(vm.session.value!!.sheet)
        assertEquals("dev server", notes.load(sessions.activeHostId.value!!, project.id).names["terminal-1"])
    }

    @Test
    fun closingARunningTerminalAsksThenKillsItAndItLeavesTheList() = runTest(main.dispatcher) {
        val vm = vm()
        val nav = navs(vm)
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()
        vm.show("terminal-1")
        runCurrent()
        val handle = hub.handle("terminal-1")

        vm.onSession(TerminalSessionEvent.CloseTerminal)
        runCurrent()
        assertEquals(SessionSheet.ConfirmClose, vm.session.value!!.sheet)
        vm.onSession(TerminalSessionEvent.ConfirmClose)
        runCurrent()

        assertTrue(handle.killed)
        assertEquals(TerminalNav.Back, nav.last())
        assertTrue(vm.list.value.rows.isEmpty())
    }

    private fun TestScope.openedAndShown(vm: TerminalViewModel): FakeHandle {
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewName("dev server"))
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()
        vm.show("terminal-1")
        runCurrent()
        return hub.handle("terminal-1")
    }

    @Test
    fun aTerminalStaysInTheListUntilTheComputerHasEndedIt() = runTest(main.dispatcher) {
        val vm = vm()
        val nav = navs(vm)
        val handle = openedAndShown(vm)
        val opened = nav.toList()
        handle.killAnswer = CompletableDeferred()
        hub.link.value = TerminalLinkState.Connecting

        vm.onSession(TerminalSessionEvent.ConfirmClose)
        runCurrent()
        assertEquals(listOf("dev server"), vm.list.value.rows.map { it.name })
        assertEquals("Closes once Studio is connected.", vm.session.value?.toast?.text)
        assertEquals(TerminalStatusUi.Closing, vm.list.value.rows.single().status)
        assertEquals(TerminalStatusUi.Closing, vm.session.value?.status)
        assertEquals(opened, nav)

        handle.killAnswer.complete(true)
        runCurrent()
        assertEquals(emptyList<String>(), vm.list.value.rows.map { it.name })
        assertEquals(opened + TerminalNav.Back, nav)
    }

    @Test
    fun aCloseTheComputerDidNotDoSaysSoAndKeepsTheTerminal() = runTest(main.dispatcher) {
        val vm = vm()
        val handle = openedAndShown(vm)
        shell.value = shell.value.copy(link = HostLink(ScopeLink.Offline))
        runCurrent()
        vm.onSession(TerminalSessionEvent.ConfirmClose)
        runCurrent()
        assertFalse(handle.killed)
        assertEquals("Studio is not connected.", vm.session.value?.toast?.text)

        shell.value = shell.value.copy(link = HostLink(ScopeLink.Online))
        handle.killAnswer = CompletableDeferred(false)
        runCurrent()
        vm.onSession(TerminalSessionEvent.ConfirmClose)
        runCurrent()
        assertEquals("Studio did not close this terminal. Try again.", vm.session.value?.toast?.text)
        assertEquals(listOf("dev server"), vm.list.value.rows.map { it.name })
    }

    @Test
    fun aCloseThatWaitsEndsWhenTheComputerCountsAsAway() = runTest(main.dispatcher) {
        val vm = vm()
        val handle = openedAndShown(vm)
        handle.killAnswer = CompletableDeferred()
        hub.link.value = TerminalLinkState.Connecting
        vm.onSession(TerminalSessionEvent.ConfirmClose)
        runCurrent()

        shell.value = shell.value.copy(link = HostLink(ScopeLink.Offline))
        runCurrent()
        assertEquals("Studio is not connected. This terminal was not closed.", vm.session.value?.toast?.text)
        assertEquals(TerminalStatusUi.Live, vm.list.value.rows.single().status)

        shell.value = shell.value.copy(link = HostLink(ScopeLink.Online))
        hub.link.value = TerminalLinkState.Live(write = true)
        handle.killAnswer.complete(true)
        runCurrent()
        assertFalse(handle.killed)
        assertEquals(listOf("dev server"), vm.list.value.rows.map { it.name })
    }

    @Test
    fun aTerminalThatLostItsClaimMayStillRun() = runTest(main.dispatcher) {
        val vm = vm()
        val nav = navs(vm)
        val lost = openedAndShown(vm)
        lost.screen.value = screen("terminal-1", status = TerminalStatus.Lost("UNAUTHORIZED", "Unauthorized"))
        runCurrent()
        assertEquals(TerminalStatusUi.NotOpen(elsewhere = false), vm.list.value.rows.single().status)

        vm.onSession(TerminalSessionEvent.CloseTerminal)
        runCurrent()
        assertEquals("its shell may still run", SessionSheet.ConfirmClose, vm.session.value?.sheet)

        vm.show(null)
        vm.onList(TerminalListEvent.Open("terminal-1"))
        runCurrent()
        assertEquals(TerminalStatusUi.Live, vm.list.value.rows.single().status)
        assertTrue(lost.closed)
        assertEquals(TerminalNav.OpenSession("terminal-1"), nav.last())
    }

    @Test
    fun aRestartSaysWhenTheOldTerminalWasNotClosed() = runTest(main.dispatcher) {
        val vm = vm()
        val handle = openedAndShown(vm)
        handle.screen.value = screen("terminal-1", status = TerminalStatus.Exited(1, null))
        handle.killAnswer = CompletableDeferred(false)
        runCurrent()

        vm.onSession(TerminalSessionEvent.Restart)
        runCurrent()
        assertEquals("The old “dev server” was not closed.", vm.session.value?.toast?.text)
        assertEquals(listOf("dev server", "dev server"), vm.list.value.rows.map { it.name })
    }

    @Test
    fun anExitedTerminalRestartsInItsFolderUnderItsName() = runTest(main.dispatcher) {
        val vm = vm()
        val nav = navs(vm)
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewName("migrate"))
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()
        vm.show("terminal-1")
        runCurrent()
        hub.handle("terminal-1").screen.value =
            screen("terminal-1", listOf("error: relation exists"), status = TerminalStatus.Exited(1, null), cwd = "/work/alpha-app/db")
        runCurrent()
        assertEquals("relation exists", vm.session.value!!.exited!!.lastError)

        vm.onSession(TerminalSessionEvent.Restart)
        runCurrent()

        assertEquals(TerminalNav.ReplaceSession("terminal-2"), nav.last())
        assertEquals("/work/alpha-app/db", hub.spawned.last().second)
        assertEquals(listOf("migrate"), vm.list.value.rows.map { it.name })
    }

    @Test
    fun aSnapshotSavesTheTerminalsAndARestoreBringsThemBack() = runTest(main.dispatcher) {
        val vm = vm()
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewName("dev server"))
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()
        hub.handle("terminal-1").screen.value = screen("terminal-1", listOf("$ bun run dev", "ready in 412 ms"))
        runCurrent()

        vm.onSnapshots(SnapshotsEvent.StartSave)
        vm.onSnapshots(SnapshotsEvent.SaveDraft("Before the migration"))
        vm.onSnapshots(SnapshotsEvent.Save)
        runCurrent()

        val saved = vm.snapshots.value.snapshots.single()
        assertEquals("Before the migration", saved.name)
        assertEquals(listOf("dev server"), saved.terminalNames)
        assertEquals("now", saved.whenLabel)
        assertEquals(1, vm.snapshots.value.openTerminals)
        assertEquals(listOf("dev server"), vm.snapshots.value.runningNames)

        vm.onSnapshots(SnapshotsEvent.SaveFirst(false))
        vm.onSnapshots(SnapshotsEvent.Restore(saved.id))
        runCurrent()

        assertTrue(hub.handle("terminal-2").screen.value.lines.isNotEmpty())
        assertEquals("\$ bun run dev\r\nready in 412 ms\r\n", hub.spawned.last().third)
        assertEquals(listOf("dev server"), vm.list.value.rows.map { it.name })
        assertEquals(1, vm.snapshots.value.snapshots.size)
    }

    @Test
    fun aTimeOnTheScreenFollowsTheClockSettingWhenItChanges() = runTest(main.dispatcher) {
        val vm = vm()
        openedAndShown(vm).screen.value = screen("terminal-1", status = TerminalStatus.Exited(0, null))
        runCurrent()
        assertEquals("now", vm.session.value?.exited?.whenLabel)
        now += 24 * 60 * 60 * 1000L // An end from yesterday shows its time of day.
        try {
            PhoneClock.set(hours24 = false)
            runCurrent()
            assertEquals("12:00 pm", vm.session.value?.exited?.whenLabel?.lowercase())
            PhoneClock.set(hours24 = true)
            runCurrent()
            assertEquals("12:00", vm.session.value?.exited?.whenLabel)
        } finally {
            PhoneClock.set(hours24 = true)
        }
    }

    /** Two terminals, saved as "Two", with nothing saved before a restore. */
    private fun TestScope.savedTwo(vm: TerminalViewModel): String {
        listOf("dev server", "tests").forEach { name ->
            vm.onList(TerminalListEvent.NewTerminal)
            vm.onList(TerminalListEvent.NewName(name))
            vm.onList(TerminalListEvent.NewOpen)
            runCurrent()
        }
        vm.onSnapshots(SnapshotsEvent.StartSave)
        vm.onSnapshots(SnapshotsEvent.SaveDraft("Two"))
        vm.onSnapshots(SnapshotsEvent.Save)
        runCurrent()
        vm.onSnapshots(SnapshotsEvent.ToastShown)
        vm.onSnapshots(SnapshotsEvent.SaveFirst(false))
        return vm.snapshots.value.snapshots.single().id
    }

    @Test
    fun aRestoreSaysHowManyTerminalsItStarted() = runTest(main.dispatcher) {
        val vm = vm()
        val nav = navs(vm)
        val id = savedTwo(vm)
        val before = nav.toList()
        hub.refuse = "Too many terminals."

        hub.refuseAfter = 2
        vm.onSnapshots(SnapshotsEvent.Restore(id))
        runCurrent()
        assertEquals("Nothing was restored, and 2 open terminals were closed. Too many terminals.", vm.snapshots.value.toast?.text)
        assertNull(vm.list.value.toast)
        assertEquals(before, nav)

        hub.refuseAfter = 3
        vm.onSnapshots(SnapshotsEvent.Restore(id))
        runCurrent()
        assertEquals("Restored 1 of 2 terminals of “Two”", vm.list.value.toast?.text)
        assertEquals(before + TerminalNav.Back, nav)
    }

    @Test
    fun aRestoreSaysWhichOpenTerminalsItDidNotClose() = runTest(main.dispatcher) {
        val vm = vm()
        val id = savedTwo(vm)
        hub.handle("terminal-1").killAnswer = CompletableDeferred(false)
        vm.onSnapshots(SnapshotsEvent.Restore(id))
        runCurrent()
        assertEquals("Restored “Two”. 1 open terminal was not closed.", vm.list.value.toast?.text)
        assertEquals(listOf("dev server", "dev server", "tests"), vm.list.value.rows.map { it.name })
    }

    @Test
    fun aRestoreWithoutItsComputerStartsNothing() = runTest(main.dispatcher) {
        val vm = vm()
        val id = savedTwo(vm)
        hub.handle("terminal-1").killAnswer = CompletableDeferred()
        vm.onSnapshots(SnapshotsEvent.Restore(id))
        runCurrent()
        shell.value = shell.value.copy(link = HostLink(ScopeLink.Offline))
        runCurrent()
        assertEquals("Nothing was restored, and 1 open terminal was closed. Studio is not connected.", vm.snapshots.value.toast?.text)
        assertEquals(2, hub.spawned.size)
    }

    @Test
    fun aRestoreDoesNotStartTwiceWhenTheProjectChangesThereAndBack() = runTest(main.dispatcher) {
        val vm = vm()
        val id = savedTwo(vm)
        val hold = CompletableDeferred<Unit>()
        hub.hold = hold
        vm.onSnapshots(SnapshotsEvent.Restore(id))
        runCurrent()
        shell.value = shell.value.copy(project = ProjectEntry(id = "p-beta", name = "beta-app"))
        runCurrent()
        assertFalse(vm.snapshots.value.busy)
        shell.value = shell.value.copy(project = project)
        runCurrent()
        assertTrue(vm.snapshots.value.busy)
        vm.onSnapshots(SnapshotsEvent.SaveFirst(false))
        vm.onSnapshots(SnapshotsEvent.Restore(id))
        runCurrent()
        hold.complete(Unit)
        runCurrent()
        assertEquals(4, hub.spawned.size)
        assertFalse(vm.snapshots.value.busy)
    }

    private companion object {
        const val NOW = 1_797_768_000_000L
    }
}
