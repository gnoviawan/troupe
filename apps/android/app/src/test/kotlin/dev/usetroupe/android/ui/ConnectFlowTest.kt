package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeSignIn
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.hosts.AddComputerTab
import dev.usetroupe.android.feature.hosts.AddHostEvent
import dev.usetroupe.android.feature.hosts.ConnectSignInEvent
import dev.usetroupe.android.feature.hosts.DevicePendingEvent
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.hosts.OfflineHostEvent
import dev.usetroupe.android.feature.hosts.NoComputersEvent
import dev.usetroupe.android.feature.hosts.OfflineWhy
import dev.usetroupe.android.feature.hosts.PairedEvent
import dev.usetroupe.android.feature.hosts.PairedUiState
import dev.usetroupe.android.feature.hosts.PairingCodeEvent
import dev.usetroupe.android.feature.hosts.ReconnectStripEvent
import dev.usetroupe.android.feature.hosts.ReconnectStripUi
import dev.usetroupe.android.feature.hosts.ScanQrEvent
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The connect flow through the hosts ViewModel: what each screen shows and where its taps go. */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectFlowTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val link = "troupe://pair#pair=ABCD&host=${Fixtures.HOST_A}&key=abc"

    private fun studio(link: LinkState = LinkState.Connected(write = true), signedIn: Boolean = false): Triple<HostsViewModel, FakeHostsPort, FakeSessions> {
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = signedIn)
        val sessions = FakeSessions(FakeWorkspace(), link)
        val vm = HostsViewModel(
            hosts,
            sessions,
            FakeSignIn(),
            InMemoryLastPlaceStore(),
            clock = { Fixtures.NOW },
            deviceName = "Pixel 8",
            timeLabel = { "9:40" },
        )
        return Triple(vm, hosts, sessions)
    }

    @Test
    fun aDropIsQuietFor10sThenTheStripCountsUntil30sThenTheSavedChatsShow() = runTest(main.dispatcher) {
        val (vm, hosts, sessions) = studio()
        backgroundScope.launch { vm.strip.collect {} }
        backgroundScope.launch { vm.cover.collect {} }
        sessions.setLink(LinkState.Reconnecting(attempt = 1, detail = "Relay refused (503)"))
        runCurrent()

        advanceTimeBy(9_500)
        assertNull("quiet for the first 10 s", vm.strip.value)
        assertEquals(HostCover.None, vm.cover.value)

        advanceTimeBy(1_000)
        assertEquals(ReconnectStripUi("Studio", seconds = 10, staleSince = "9:40"), vm.strip.value)
        advanceTimeBy(5_000)
        assertEquals(15, vm.strip.value?.seconds)

        vm.onStrip(ReconnectStripEvent.RetryNow)
        runCurrent()
        assertTrue("retry cuts the backoff short", Fixtures.HOST_A in hosts.opened)

        advanceTimeBy(15_000)
        assertNull("the strip hands over at 30 s", vm.strip.value)
        val offline = vm.cover.value as HostCover.Offline
        assertEquals(OfflineWhy.CantReach("Relay refused (503)"), offline.state.why)

        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertNull(vm.strip.value)
        assertEquals("recovered", HostCover.None, vm.cover.value)
    }

    @Test
    fun aDropThatHealsInsideTheQuietWindowShowsNothing() = runTest(main.dispatcher) {
        val (vm, _, sessions) = studio()
        val strips = mutableListOf<ReconnectStripUi?>()
        backgroundScope.launch { vm.strip.collect { strips += it } }
        sessions.setLink(LinkState.Reconnecting(attempt = 1))
        advanceTimeBy(6_000)
        sessions.setLink(LinkState.Connected(write = true))
        advanceTimeBy(20_000)
        assertEquals(listOf<ReconnectStripUi?>(null), strips.distinct())
    }

    @Test
    fun welcomeOffersPairingAndTheOwnServerSettings() = runTest(main.dispatcher) {
        val vm = HostsViewModel(FakeHostsPort(), FakeSessions(), FakeSignIn(), InMemoryLastPlaceStore())
        val navs = mutableListOf<HostsNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.onSignIn(ConnectSignInEvent.PairInstead)
        vm.onSignIn(ConnectSignInEvent.OwnServer)
        runCurrent()
        assertEquals(listOf(HostsNav.PairingCode, HostsNav.Settings), navs)
    }

    @Test
    fun yourComputersShowsTheAccountRestoresArchivedOnesAndSignsOut() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_B, "Laptop", archived = true)), signedIn = true)
        val vm = HostsViewModel(hosts, FakeSessions(), FakeSignIn(), InMemoryLastPlaceStore())
        backgroundScope.launch { vm.noComputers.collect {} }
        runCurrent()
        assertEquals("octo", vm.noComputers.value.login)
        assertTrue(vm.noComputers.value.watching)
        assertEquals(listOf("Laptop"), vm.noComputers.value.archived.map { it.name })

        vm.onNoComputers(NoComputersEvent.Restore(Fixtures.HOST_B))
        runCurrent()
        assertFalse(hosts.hosts.value!!.single().archived)

        vm.onNoComputers(NoComputersEvent.SignOut)
        runCurrent()
        assertFalse(hosts.account.value.signedIn)
    }

    @Test
    fun addAComputerOpensOnScreenWhenSignedInAndOnLinkOtherwise() = runTest(main.dispatcher) {
        val signedIn = HostsViewModel(FakeHostsPort(signedIn = true), FakeSessions(), FakeSignIn(), InMemoryLastPlaceStore())
        backgroundScope.launch { signedIn.addHost.collect {} }
        runCurrent()
        assertEquals(AddComputerTab.Screen, signedIn.addHost.value.tab)
        signedIn.onAddHost(AddHostEvent.SelectTab(AddComputerTab.Server))
        runCurrent()
        assertEquals(AddComputerTab.Server, signedIn.addHost.value.tab)

        val copied = mutableListOf<String>()
        backgroundScope.launch { signedIn.clipboard.collect { copied += it } }
        val shared = mutableListOf<String>()
        backgroundScope.launch { signedIn.share.collect { shared += it } }
        signedIn.onAddHost(AddHostEvent.CopyServerCommand)
        signedIn.onAddHost(AddHostEvent.ShareDownload)
        runCurrent()
        assertEquals(listOf("troupe-server connect request --for octo"), copied)
        assertEquals(listOf(ConnectText.DOWNLOAD_URL), shared)

        val signedOut = HostsViewModel(FakeHostsPort(), FakeSessions(), FakeSignIn(), InMemoryLastPlaceStore())
        backgroundScope.launch { signedOut.addHost.collect {} }
        runCurrent()
        assertEquals(AddComputerTab.Link, signedOut.addHost.value.tab)
    }

    @Test
    fun aBareCodeAsksForTheAddressAndALinkPairsThenLandsOnConnected() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort()
        val vm = HostsViewModel(hosts, FakeSessions(), FakeSignIn(), InMemoryLastPlaceStore())
        val navs = mutableListOf<HostsNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }

        vm.onPairingCode(PairingCodeEvent.ValueChange("A".repeat(43)))
        assertTrue(vm.code.value.askAddress)
        vm.onPairingCode(PairingCodeEvent.Submit)
        runCurrent()
        assertNotNull("one error, on the address field", vm.code.value.addressError)
        assertNull(vm.code.value.error)

        vm.onPairingCode(PairingCodeEvent.ValueChange(link))
        assertFalse(vm.code.value.askAddress)
        vm.onPairingCode(PairingCodeEvent.Submit)
        runCurrent()
        assertEquals(listOf(Fixtures.HOST_A), hosts.paired.map { it.hostId })
        assertEquals(listOf(HostsNav.Paired), navs)
        assertEquals("the form resets", "", vm.code.value.value)
    }

    @Test
    fun aBadScanShowsUntilAGoodOneConnects() = runTest(main.dispatcher) {
        val hosts = FakeHostsPort()
        val vm = HostsViewModel(hosts, FakeSessions(), FakeSignIn(), InMemoryLastPlaceStore())
        vm.onScan(ScanQrEvent.PermissionGranted)
        vm.onScan(ScanQrEvent.CodeScanned("not a pairing link"))
        assertNotNull(vm.scan.value.error)
        vm.onScan(ScanQrEvent.CodeScanned(link))
        runCurrent()
        assertNull(vm.scan.value.error)
        assertEquals(listOf(Fixtures.HOST_A), hosts.paired.map { it.hostId })
    }

    @Test
    fun theApprovalWaitCountsFromWhenItStartedAndOffersTheHeadlessCommand() = runTest(main.dispatcher) {
        val (vm, _, sessions) = studio(LinkState.Pending("482 913"))
        backgroundScope.launch { vm.cover.collect {} }
        val copied = mutableListOf<String>()
        backgroundScope.launch { vm.clipboard.collect { copied += it } }
        runCurrent()
        val waiting = (vm.cover.value as HostCover.Pending).state
        assertEquals(Fixtures.NOW, waiting.waitingSinceMs)
        assertEquals("Pixel 8", waiting.deviceName)

        vm.onPending(DevicePendingEvent.ApproveAnotherWay)
        runCurrent()
        assertTrue((vm.cover.value as HostCover.Pending).state.otherWayOpen)
        vm.onPending(DevicePendingEvent.CopyApproveCommand)
        runCurrent()
        assertEquals(listOf("troupe-server devices approve --code 482913"), copied)

        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertEquals(HostCover.None, vm.cover.value)
    }

    @Test
    fun theConnectedScreenReadsConnectingUntilTheLinkIsKnown() = runTest(main.dispatcher) {
        val (vm, _, _) = studio(LinkState.PolicyOff)
        // The route leaves on null, so the value it reads before the first emission is never null.
        assertEquals(PairedUiState.Connecting("Studio"), vm.paired.value)
        backgroundScope.launch { vm.paired.collect {} }
        runCurrent()
        assertNull(vm.paired.value)
    }

    @Test
    fun theConnectedScreenWaitsForApprovalThenOpensChats() = runTest(main.dispatcher) {
        val (vm, _, sessions) = studio(LinkState.Connecting)
        backgroundScope.launch { vm.paired.collect {} }
        val navs = mutableListOf<HostsNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        runCurrent()
        assertEquals(PairedUiState.Connecting("Studio"), vm.paired.value)
        sessions.setLink(LinkState.Pending("482913"))
        runCurrent()
        assertTrue(vm.paired.value is PairedUiState.Waiting)
        sessions.setLink(LinkState.Connected(write = false))
        runCurrent()
        assertEquals(PairedUiState.Connected("Studio", viewOnly = true), vm.paired.value)

        vm.onPaired(PairedEvent.OpenChats)
        vm.onPaired(PairedEvent.AddAnother)
        runCurrent()
        assertEquals(listOf(HostsNav.BackToShell, HostsNav.AddAnother), navs)
    }

    @Test
    fun switchComputerOpensThePickerOverACoverAndTheShellPickerOtherwise() = runTest(main.dispatcher) {
        val (vm, _, sessions) = studio(LinkState.Refused("This computer's key changed."))
        backgroundScope.launch { vm.cover.collect {} }
        val navs = mutableListOf<HostsNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        runCurrent()
        vm.onOffline(OfflineHostEvent.SwitchComputer)
        assertTrue("the cover hides the shell's picker", vm.coverPicker.value)
        assertTrue(vm.onPicker(HostPickerEvent.Close))
        assertFalse(vm.coverPicker.value)

        sessions.setLink(LinkState.Reconnecting(attempt = 1))
        runCurrent()
        vm.onStrip(ReconnectStripEvent.SwitchComputer)
        runCurrent()
        assertFalse(vm.coverPicker.value)
        assertEquals(listOf(HostsNav.SwitchComputer), navs)
        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
    }
}
