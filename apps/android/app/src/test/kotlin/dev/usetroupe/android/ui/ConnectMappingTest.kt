package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.hosts.DevicePendingStatus
import dev.usetroupe.android.feature.hosts.HostRowUi
import dev.usetroupe.android.feature.hosts.HostStatusWord
import dev.usetroupe.android.feature.hosts.OfflineWhy
import dev.usetroupe.android.feature.hosts.PairedUiState
import dev.usetroupe.android.feature.hosts.ReconnectEscalation
import dev.usetroupe.android.feature.hosts.ReconnectEscalation.Stage
import dev.usetroupe.android.feature.hosts.ReconnectStripUi
import dev.usetroupe.android.session.LinkState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Each connect screen's state, from the link state and the reconnect clock (mockup flow A). */
class ConnectMappingTest {
    private val studio = Fixtures.host(Fixtures.HOST_A, "Studio")
    private val laptopRow = HostRowUi(id = Fixtures.HOST_B, name = "Laptop", status = HostStatusWord.Online)

    private fun shown(link: LinkState?, stage: Stage = Stage.Quiet, rows: List<HostRowUi> = emptyList(), local: ConnectMapping.CoverLocal = ConnectMapping.CoverLocal()) =
        ConnectMapping.Shown(host = studio, link = link, stage = stage, rows = rows, deviceName = "Pixel 8", pendingSinceMs = 1_000L, local = local)

    @Test
    fun theEscalationIsQuietThenTheStripFrom10sThenOfflineFrom30s() {
        assertEquals(Stage.Quiet, ReconnectEscalation.stage(0))
        assertEquals(Stage.Quiet, ReconnectEscalation.stage(9_999))
        assertEquals(Stage.Strip, ReconnectEscalation.stage(10_000))
        assertEquals(Stage.Strip, ReconnectEscalation.stage(29_999))
        assertEquals(Stage.Offline, ReconnectEscalation.stage(30_000))
    }

    @Test
    fun theStripShowsOnlyBetween10And30sForTheShownHost() {
        val label = { _: Long -> "9:40" }
        assertNull(ConnectMapping.strip(studio, ReconnectClock(Fixtures.HOST_A, 5L, 9_000), label))
        assertEquals(
            ReconnectStripUi(hostName = "Studio", seconds = 15, staleSince = "9:40"),
            ConnectMapping.strip(studio, ReconnectClock(Fixtures.HOST_A, 5L, 15_000), label),
        )
        assertNull(ConnectMapping.strip(studio, ReconnectClock(Fixtures.HOST_A, 5L, 30_000), label))
        assertNull("another host's clock", ConnectMapping.strip(studio, ReconnectClock(Fixtures.HOST_B, 5L, 15_000), label))
        assertNull(ConnectMapping.strip(studio, null, label))
    }

    @Test
    fun reconnectingKeepsTheShellUntil30sThenShowsTheSavedChats() {
        assertEquals(HostCover.None, ConnectMapping.cover(shown(LinkState.Reconnecting(2), Stage.Quiet)))
        assertEquals(HostCover.None, ConnectMapping.cover(shown(LinkState.Reconnecting(2), Stage.Strip)))
        val offline = ConnectMapping.cover(shown(LinkState.Reconnecting(2, detail = "Relay refused (503)"), Stage.Offline)) as HostCover.Offline
        assertEquals(OfflineWhy.CantReach("Relay refused (503)"), offline.state.why)
        assertTrue(offline.state.chats.reconnecting)
        assertNull("archive is in the picker now", offline.state.chats.archived)
    }

    @Test
    fun unreachableWithPlainRoutesSkippedSaysHowToTryThem() {
        val link = LinkState.Reconnecting(5, detail = "Relay refused (503 computer offline)", plainRoutesOff = listOf("Tailnet", "LAN"))
        val cover = ConnectMapping.cover(shown(link, Stage.Offline, rows = listOf(laptopRow))) as HostCover.Offline

        val reason = (cover.state.why as OfflineWhy.CantReach).reason.orEmpty()
        assertTrue(reason, reason.startsWith("Relay refused (503 computer offline)"))
        assertTrue(reason, "Tailnet, LAN" in reason && "Allow plain LAN connections" in reason)
    }

    @Test
    fun aComputerConnectSaysIsOfflineReadsOfflineWithItsLastSeenAndOffersAnOnlineOne() {
        val studioRow = HostRowUi(id = Fixtures.HOST_A, name = "Studio", status = HostStatusWord.Offline, lastSeenLabel = "2m")
        val cover = ConnectMapping.cover(shown(LinkState.Reconnecting(5), Stage.Offline, rows = listOf(studioRow, laptopRow))) as HostCover.Offline
        assertEquals(OfflineWhy.Offline("2m"), cover.state.why)
        assertEquals(laptopRow, cover.state.switchTo)
    }

    @Test
    fun anArchivedOrOfflineComputerIsNeverTheSwitchTarget() {
        val rows = listOf(laptopRow.copy(archived = true), laptopRow.copy(id = "h-c", status = HostStatusWord.Offline))
        val cover = ConnectMapping.cover(shown(LinkState.Refused("This computer's key changed."), rows = rows)) as HostCover.Offline
        assertNull(cover.state.switchTo)
        assertEquals(OfflineWhy.Refused("This computer's key changed."), cover.state.why)
    }

    @Test
    fun pairingAgainIsTheOnlyNeedsYouCase() {
        val cover = ConnectMapping.cover(shown(LinkState.NeedsPairing(rejected = false))) as HostCover.Offline
        assertEquals(OfflineWhy.NeedsPairing, cover.state.why)
        assertTrue(cover.state.chats.needsPairing)
    }

    @Test
    fun theApprovalWaitNamesTheComputerThePhoneAndTheCode() {
        val pending = (ConnectMapping.cover(shown(LinkState.Pending("482 913"))) as HostCover.Pending).state
        assertEquals(DevicePendingStatus.Waiting, pending.status)
        assertEquals("Studio", pending.hostName)
        assertEquals("Pixel 8", pending.deviceName)
        assertEquals("482913", pending.approvalCode)
        assertEquals(1_000L, pending.waitingSinceMs)
        assertFalse(pending.otherWayOpen)
        val open = (ConnectMapping.cover(shown(LinkState.Pending("482913"), local = ConnectMapping.CoverLocal(otherWayOpen = true))) as HostCover.Pending).state
        assertTrue(open.otherWayOpen)
    }

    @Test
    fun aRejectedPhoneGetsTheRejectedWaitWithNoTimer() {
        val rejected = (ConnectMapping.cover(shown(LinkState.NeedsPairing(rejected = true))) as HostCover.Pending).state
        assertEquals(DevicePendingStatus.Rejected, rejected.status)
        assertNull(rejected.waitingSinceMs)
    }

    @Test
    fun policyOffNamesTheComputer() {
        val off = (ConnectMapping.cover(shown(LinkState.PolicyOff, local = ConnectMapping.CoverLocal(checking = true))) as HostCover.PolicyOff).state
        assertEquals("Studio", off.hostName)
        assertTrue(off.checking)
    }

    @Test
    fun aConnectedHostHasNoCover() {
        assertEquals(HostCover.None, ConnectMapping.cover(shown(LinkState.Connected(write = true))))
        assertEquals(HostCover.None, ConnectMapping.cover(shown(LinkState.Connecting)))
        assertEquals(HostCover.None, ConnectMapping.cover(shown(LinkState.Connected(write = true)).copy(host = null)))
    }

    @Test
    fun theConnectedScreenFollowsTheLinkUntilItIsUp() {
        assertEquals(PairedUiState.Connecting("Studio"), ConnectMapping.paired(shown(LinkState.Connecting), "x"))
        assertEquals(PairedUiState.Connecting("Studio"), ConnectMapping.paired(shown(LinkState.Reconnecting(1)), "x"))
        val waiting = ConnectMapping.paired(shown(LinkState.Pending("482913")), "x") as PairedUiState.Waiting
        assertEquals("482913", waiting.pending.approvalCode)
        assertEquals(PairedUiState.Connected("Studio", viewOnly = false), ConnectMapping.paired(shown(LinkState.Connected(write = true)), "x"))
        assertEquals(PairedUiState.Connected("Studio", viewOnly = true), ConnectMapping.paired(shown(LinkState.Connected(write = false)), "x"))
        assertEquals("no host picked yet", PairedUiState.Connecting("Laptop"), ConnectMapping.paired(shown(null).copy(host = null), "Laptop"))
    }

    @Test
    fun theConnectedScreenStepsAsideWhenTheLinkNeedsTheUser() {
        assertNull(ConnectMapping.paired(shown(LinkState.PolicyOff), "x"))
        assertNull(ConnectMapping.paired(shown(LinkState.Refused("no")), "x"))
        assertNull(ConnectMapping.paired(shown(LinkState.NeedsPairing(rejected = false)), "x"))
    }
}
