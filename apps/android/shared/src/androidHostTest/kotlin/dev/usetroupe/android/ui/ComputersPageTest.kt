package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeSignIn
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.hosts.HostStatusWord
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import java.time.ZoneOffset
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.datetime.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** Settings › Computers (mockup `s-pcs`) over the hosts model's picker state and events. */
@OptIn(ExperimentalCoroutinesApi::class)
class ComputersPageTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val studio = Fixtures.host(Fixtures.HOST_A, "Studio")
    private val laptop = Fixtures.host(Fixtures.HOST_B, "Laptop", relay = false)

    private fun hostsVm(hosts: FakeHostsPort) =
        HostsViewModel(hosts, FakeSessions(FakeWorkspace(), LinkState.Connected(write = true)), FakeSignIn(), InMemoryLastPlaceStore(), clock = { Fixtures.NOW })

    @Test
    fun eachComputerHasItsRouteLastSeenAndPairedDate() = runTest(main.dispatcher) {
        val vm = hostsVm(FakeHostsPort(saved = listOf(studio, laptop), signedIn = true))
        backgroundScope.launch { vm.picker.collect {} }
        runCurrent()

        val rows = vm.picker.value.hosts.associateBy { it.name }
        val inUse = rows.getValue("Studio")
        assertEquals(HostStatusWord.Online, inUse.status)
        assertTrue(inUse.isActive)
        assertEquals("Relay", inUse.routeDetail)
        val other = rows.getValue("Laptop")
        assertTrue(other.routeDetail!!.startsWith("${Fixtures.HOST_B}.example.com"))
        assertTrue(other.pairedLabel!!.isNotEmpty())
        assertEquals(ComputerStatus.Online, ShellMapping.settingsComputer(inUse).status)
    }

    @Test
    fun theLongFormsReadAsTheMockupDoes() {
        val now = Fixtures.NOW
        assertNull(ShellMapping.lastSeenLong(0, now))
        val dec2 = java.time.LocalDate.of(2026, 12, 2).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
        val dec21 = java.time.LocalDate.of(2026, 12, 21).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
        assertEquals("2 Dec", ShellMapping.shortDate(dec2, dec21, TimeZone.UTC))
        assertEquals("2 Dec 2026", ShellMapping.shortDate(dec2, dec21 + 365L * 86_400_000, TimeZone.UTC))
        val hour = 3_600_000L
        val evening = dec21 + 20 * hour
        assertEquals("today, 09:12", ShellMapping.lastSeenLong(dec21 + 9 * hour + 12 * 60_000, evening, TimeZone.UTC))
        assertEquals("yesterday, 18:40", ShellMapping.lastSeenLong(dec21 - 6 * hour + 40 * 60_000, evening, TimeZone.UTC))
        assertEquals("2 Dec", ShellMapping.lastSeenLong(dec2, evening, TimeZone.UTC))
        assertEquals("2h", ShellMapping.lastSeenShort(evening - 2 * hour, evening, TimeZone.UTC))
        assertEquals("2 Dec", ShellMapping.lastSeenShort(dec2, evening, TimeZone.UTC))
    }

    @Test
    fun renameTurnsTheNameIntoAFieldAndSavesIt() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort(saved = listOf(studio, laptop), signedIn = true)
        val vm = hostsVm(hosts)
        backgroundScope.launch { vm.picker.collect {} }
        runCurrent()

        vm.onPicker(HostPickerEvent.StartRename(Fixtures.HOST_B))
        runCurrent()
        assertEquals(Fixtures.HOST_B, vm.picker.value.renamingId)
        assertEquals("Laptop", vm.picker.value.renameValue)

        vm.onPicker(HostPickerEvent.RenameValueChange(" "))
        vm.onPicker(HostPickerEvent.SaveRename)
        runCurrent()
        assertTrue(vm.picker.value.renameError != null)

        vm.onPicker(HostPickerEvent.RenameValueChange("Work laptop"))
        vm.onPicker(HostPickerEvent.SaveRename)
        runCurrent()
        assertNull(vm.picker.value.renamingId)
        assertEquals("Work laptop", hosts.hosts.value!!.single { it.hostId == Fixtures.HOST_B }.name)
    }

    @Test
    fun removeAsksFirstThenForgetsTheComputer() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort(saved = listOf(studio, laptop), signedIn = true)
        val vm = hostsVm(hosts)
        backgroundScope.launch { vm.picker.collect {} }
        runCurrent()

        vm.onPicker(HostPickerEvent.RequestRemove(Fixtures.HOST_B))
        runCurrent()
        assertEquals("Laptop", vm.picker.value.removeTarget?.name)
        assertEquals(2, hosts.hosts.value!!.size)

        vm.onPicker(HostPickerEvent.ConfirmRemove)
        runCurrent()
        assertNull(vm.picker.value.removeTarget)
        assertEquals(listOf(Fixtures.HOST_A), hosts.hosts.value!!.map { it.hostId })
    }

    @Test
    fun theGearOfTheSheetOpensThePage() = runTest(main.dispatcher) {
        val ws = FakeWorkspace()
        val shell = ShellViewModel(FakeSessions(ws), FakeHostsPort(saved = listOf(studio)), InMemoryLastPlaceStore(), clock = { Fixtures.NOW })
        val nav = mutableListOf<ShellNav>()
        backgroundScope.launch { shell.nav.collect { nav += it } }
        backgroundScope.launch { shell.state.collect {} }
        runCurrent()

        shell.onEvent(ShellEvent.OpenScope())
        shell.onEvent(ShellEvent.OpenManageComputers)
        runCurrent()

        assertNull(shell.state.value.sheet)
        assertEquals(listOf<ShellNav>(ShellNav.OpenComputers), nav)
    }
}
