package dev.usetroupe.android.ui

import dev.usetroupe.android.core.terminal.TerminalStatus
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.feature.projects.shell.HostEntry
import dev.usetroupe.android.feature.projects.shell.HostLink
import dev.usetroupe.android.feature.projects.shell.ProjectEntry
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.terminal.SnapshotsEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalListEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalListPhase
import dev.usetroupe.android.feature.projects.terminal.TerminalListUiState
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalStatusUi
import dev.usetroupe.android.terminal.InMemoryTerminalNotes
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.datetime.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The Terminal tab's list next to a busy program, without its computer, and across a project switch. */
@OptIn(ExperimentalCoroutinesApi::class)
class TerminalListTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val alpha = ProjectEntry(id = "p-alpha", name = "alpha-app")
    private val beta = ProjectEntry(id = "p-beta", name = "beta-app")
    private val shell = MutableStateFlow(ShellUiState(project = alpha, host = HostEntry(id = "host-a", name = "Studio")))
    private val hub = FakeTerminalHub()
    private val notes = InMemoryTerminalNotes()
    private val sessions = FakeSessions(FakeWorkspace())
    private val seen = mutableListOf<TerminalListUiState>()
    private val nav = mutableListOf<TerminalNav>()

    private fun TestScope.vm(): TerminalViewModel {
        val vm = TerminalViewModel(sessions, FakeTerminalPort(hub), notes, shell, clock = { NOW }, zone = TimeZone.UTC, locale = Locale.UK)
        backgroundScope.launch { vm.list.collect { seen += it } }
        backgroundScope.launch { vm.session.collect {} }
        backgroundScope.launch { vm.snapshots.collect {} }
        backgroundScope.launch { vm.nav.collect { nav += it } }
        runCurrent()
        return vm
    }

    private fun TestScope.open(vm: TerminalViewModel, name: String = "") {
        vm.onList(TerminalListEvent.NewTerminal)
        vm.onList(TerminalListEvent.NewName(name))
        vm.onList(TerminalListEvent.NewOpen)
        runCurrent()
    }

    private fun link(state: ScopeLink) {
        shell.value = shell.value.copy(link = HostLink(state))
    }

    private suspend fun names(project: ProjectEntry) = notes.load(sessions.activeHostId.value!!, project.id).names

    @Test
    fun aBusyProgramChangesItsRowOnceASecond() = runTest(main.dispatcher) {
        val vm = vm()
        open(vm)
        advanceTimeBy(1_100)
        seen.clear()
        repeat(500) { i ->
            hub.handle("terminal-1").screen.value = screen("terminal-1", listOf("line $i"), lastOutputAtMs = NOW)
            advanceTimeBy(10)
        }
        advanceTimeBy(1_100)

        assertTrue("5 seconds of output drew the list ${seen.size} times", seen.size in 4..7)
        assertEquals("line 499", vm.list.value.rows.single().lastLine)
        assertEquals("now", vm.list.value.rows.single().time)
    }

    @Test
    fun anEndShowsAtOnceAlsoInTheMiddleOfOutput() = runTest(main.dispatcher) {
        val vm = vm()
        open(vm)
        hub.handle("terminal-1").screen.value = screen("terminal-1", listOf("building"))
        runCurrent()
        hub.handle("terminal-1").screen.value = screen("terminal-1", listOf("building"), status = TerminalStatus.Exited(1, null))
        runCurrent()
        assertEquals(TerminalStatusUi.Exited(1, null), vm.list.value.rows.single().status)
    }

    @Test
    fun awayTheListStaysAndNothingCanBeStarted() = runTest(main.dispatcher) {
        hub.sets.value = mapOf(alpha.id to listOf(FakeTerminalHub.entry("t-other", alpha.id)))
        val vm = vm()
        open(vm, "dev server")
        vm.onList(TerminalListEvent.NewTerminal)
        nav.clear()
        link(ScopeLink.Offline)
        runCurrent()

        val away = vm.list.value
        assertEquals(TerminalListPhase.Ready, away.phase)
        assertEquals(listOf("Terminal 1", "dev server"), away.rows.map { it.name })
        assertEquals("This is what the phone read before Studio went offline.", away.away)
        assertEquals("Studio is not connected.", away.newTerminal?.blocked)

        vm.onList(TerminalListEvent.NewOpen)
        vm.onList(TerminalListEvent.Open("t-other"))
        runCurrent()
        assertEquals("nothing went to the computer", 1, hub.spawned.size)
        assertFalse(hub.open.value.containsKey("t-other"))
        assertEquals("Studio is not connected.", vm.list.value.toast?.text)

        // What this phone holds can still be read.
        vm.onList(TerminalListEvent.Open("terminal-1"))
        runCurrent()
        assertEquals(listOf<TerminalNav>(TerminalNav.OpenSession("terminal-1")), nav)

        link(ScopeLink.Online)
        runCurrent()
        assertNull(vm.list.value.away)
        assertNull(vm.list.value.newTerminal?.blocked)
    }

    @Test
    fun awayBeforeAnythingWasReadOneSentenceSaysSo() = runTest(main.dispatcher) {
        link(ScopeLink.Offline)
        val vm = vm()
        assertEquals(TerminalListPhase.Unavailable("Terminals show here once Studio is connected."), vm.list.value.phase)
    }

    @Test
    fun aShortDropChangesNothing() = runTest(main.dispatcher) {
        val vm = vm()
        open(vm)
        link(ScopeLink.Reconnecting)
        runCurrent()
        assertNull(vm.list.value.away)
        assertEquals(1, vm.list.value.rows.size)
    }

    @Test
    fun aTerminalThatStartsAfterTheProjectChangedStaysInItsOwnProject() = runTest(main.dispatcher) {
        val vm = vm()
        val answer = CompletableDeferred<Unit>()
        hub.hold = answer
        open(vm, "dev server")
        shell.value = shell.value.copy(project = beta)
        runCurrent()
        assertNull("the sheet was for the other project", vm.list.value.newTerminal)
        answer.complete(Unit)
        runCurrent()

        assertEquals(emptyList<TerminalNav>(), nav)
        assertEquals(emptyList<String>(), vm.list.value.rows.map { it.name })
        assertEquals("dev server", names(alpha)["terminal-1"])
        assertEquals(emptyMap<String, String>(), names(beta))

        shell.value = shell.value.copy(project = alpha)
        runCurrent()
        assertEquals(listOf("dev server"), vm.list.value.rows.map { it.name })
    }

    @Test
    fun aRestoreLeavesTheTerminalsOfAnotherProjectAlone() = runTest(main.dispatcher) {
        val vm = vm()
        open(vm, "alpha server")
        vm.onSnapshots(SnapshotsEvent.StartSave)
        vm.onSnapshots(SnapshotsEvent.Save)
        runCurrent()
        shell.value = shell.value.copy(project = beta)
        runCurrent()
        open(vm, "beta server")
        shell.value = shell.value.copy(project = alpha)
        runCurrent()

        val answer = CompletableDeferred<Unit>()
        hub.hold = answer
        val saved = vm.snapshots.value.snapshots.single()
        vm.onSnapshots(SnapshotsEvent.Restore(saved.id))
        runCurrent()
        shell.value = shell.value.copy(project = beta)
        runCurrent()
        answer.complete(Unit)
        runCurrent()

        assertFalse(hub.handle("terminal-2").killed)
        assertEquals(listOf("beta server"), vm.list.value.rows.map { it.name })
    }

    @Test
    fun theNewestSavedScreensAreUnderTheListAndOpenOnTheirPage() = runTest(main.dispatcher) {
        val vm = vm()
        open(vm)
        for (name in listOf("one", "two", "three")) {
            vm.onSnapshots(SnapshotsEvent.StartSave)
            vm.onSnapshots(SnapshotsEvent.SaveDraft(name))
            vm.onSnapshots(SnapshotsEvent.Save)
            runCurrent()
        }
        assertEquals(3, vm.list.value.savedCount)
        assertEquals(listOf("three" to "now", "two" to "now"), vm.list.value.saved.map { it.name to it.time })

        val two = vm.list.value.saved[1].id
        vm.onList(TerminalListEvent.OpenSaved(two))
        runCurrent()
        assertEquals(TerminalNav.OpenSnapshots, nav.last())
        assertEquals(two, vm.snapshots.value.expandedId)
    }

    @Test
    fun aDeletedSavedScreenComesBackWhereItWas() = runTest(main.dispatcher) {
        val vm = vm()
        open(vm)
        for (name in listOf("one", "two", "three")) {
            vm.onSnapshots(SnapshotsEvent.StartSave)
            vm.onSnapshots(SnapshotsEvent.SaveDraft(name))
            vm.onSnapshots(SnapshotsEvent.Save)
            runCurrent()
        }
        vm.onSnapshots(SnapshotsEvent.Delete(vm.snapshots.value.snapshots[1].id))
        runCurrent()
        assertEquals(listOf("three", "one"), vm.snapshots.value.snapshots.map { it.name })
        assertEquals("Undo", vm.snapshots.value.toast?.action)

        // The toast says it is gone first, and then what was tapped on it.
        vm.onSnapshots(SnapshotsEvent.ToastShown)
        vm.onSnapshots(SnapshotsEvent.UndoDelete)
        runCurrent()
        assertEquals(listOf("three", "two", "one"), vm.snapshots.value.snapshots.map { it.name })
    }

    @Test
    fun aSignInRunsItsCommandInANewTerminal() = runTest(main.dispatcher) {
        val vm = vm()
        vm.openHere(cwd = null, run = "gh auth login")
        runCurrent()
        assertEquals(listOf("gh auth login\r"), hub.handle("terminal-1").sent)
        assertEquals(listOf<TerminalNav>(TerminalNav.OpenSession("terminal-1")), nav)
        assertEquals("gh auth login", vm.list.value.rows.single().name)
    }

    @Test
    fun outputGoesToAChatOfTheTerminalsProject() = runTest(main.dispatcher) {
        val vm = vm()
        open(vm)
        vm.show("terminal-1")
        hub.handle("terminal-1").screen.value = screen("terminal-1", listOf("error: no such table"))
        runCurrent()
        vm.onSession(TerminalSessionEvent.SendToChat)
        runCurrent()
        assertEquals(TerminalNav.NewChat(alpha.id, "```\nerror: no such table\n```\n"), nav.last())
    }

    private companion object {
        /** 2026-12-20 12:00 UTC. */
        const val NOW = 1_797_768_000_000L
    }
}
