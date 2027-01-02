package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.data.session.HostSessionState
import dev.usetroupe.android.core.data.session.HostStatus
import dev.usetroupe.android.core.model.AuthDevice
import dev.usetroupe.android.core.model.AuthHost
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceApproval
import dev.usetroupe.android.core.model.DeviceAuthCapabilities
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.crypto.E2eeFailure
import dev.usetroupe.android.core.net.ws.AuthenticatedSession
import dev.usetroupe.android.core.net.ws.ChangesRequestAuth
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.ui.ShellMapping
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkStateTest {
    private fun state(status: HostStatus, write: Boolean = true, code: String? = null) =
        HostSessionState(hostId = "h", status = status, route = null, write = write, approvalCode = code)

    @Test
    fun mapsTheQuietStates() {
        assertEquals(LinkState.Offline, LinkState.of(null))
        assertEquals(LinkState.Offline, LinkState.of(state(HostStatus.Offline)))
        assertEquals(LinkState.Connecting, LinkState.of(state(HostStatus.Connecting)))
        assertEquals(LinkState.Reconnecting(3), LinkState.of(state(HostStatus.Reconnecting(3, null))))
        assertEquals(LinkState.Pending("K7Q2"), LinkState.of(state(HostStatus.PendingApproval(null), code = "K7Q2")))
    }

    @Test
    fun aPhoneThatMayOnlyLookMayNotDoMoreWhileTheConnectionComesBack() = runTest {
        fun host(status: HostStatus, write: Boolean = false) = mapOf("h" to state(status, write))
        val dropped = HostStatus.Reconnecting(1, null)
        val links = LinkState.follow(
            flowOf(
                host(HostStatus.Connecting),
                host(HostStatus.Connected(session)),
                host(dropped),
                host(HostStatus.Reconnecting(2, null)),
                host(HostStatus.Connected(session), write = true),
                host(dropped),
            ),
        ).toList().map { it["h"] }

        assertEquals(listOf(true, true, false, false, false, true, true), links.map(ShellMapping::canWrite))
        assertEquals(LinkState.Reconnecting(2, write = false), links[4])
    }

    private val session = AuthenticatedSession(
        host = AuthHost("h", "Studio", "spki", 1),
        device = AuthDevice(DeviceId("phone"), DeviceApproval.Approved, DeviceAccess.ViewOnly),
        capabilities = DeviceAuthCapabilities(write = false, hostLocal = false),
        historyMode = null,
        runtimePolicy = null,
        routes = emptyList(),
        changes = ChangesRequestAuth(requested = false, canRequest = false, code = null),
    )

    @Test
    fun credentialRefusalsRouteToPairing() {
        assertEquals(LinkState.NeedsPairing(false), LinkState.of(state(HostStatus.Refused(RefusalReason.NoCredential))))
        assertEquals(LinkState.NeedsPairing(false), LinkState.of(state(HostStatus.Refused(RefusalReason.Revoked("revoked")))))
        assertEquals(LinkState.NeedsPairing(true), LinkState.of(state(HostStatus.Refused(RefusalReason.Rejected("rejected")))))
        assertEquals(LinkState.NeedsPairing(false), LinkState.of(state(HostStatus.NeedsPairing(RefusalReason.RePair("re_pair")))))
    }

    @Test
    fun policyOffAndHardRefusalsAreTheirOwnStates() {
        assertEquals(LinkState.PolicyOff, LinkState.of(state(HostStatus.Refused(RefusalReason.RemotePolicyOff))))
        assertTrue(LinkState.of(state(HostStatus.Refused(RefusalReason.HostKeyChanged))) is LinkState.Refused)
        assertTrue(LinkState.of(state(HostStatus.Refused(RefusalReason.InsecureRoute))) is LinkState.Refused)
    }

    @Test
    fun aRetryCarriesTheLastFailureAndItsRoute() {
        val relay = StoredRoute(url = "https://connect.example.dev", kind = ConnectRouteKind.RELAY)
        val tunnel = StoredRoute(url = "https://studio.example.dev", kind = ConnectRouteKind.TUNNEL)
        fun of(reason: DisconnectReason, route: StoredRoute?) =
            LinkState.of(HostSessionState("h", HostStatus.Reconnecting(2, reason), route, write = false, approvalCode = null))

        assertEquals(
            LinkState.Reconnecting(2, "Relay refused (503 computer offline)"),
            of(DisconnectReason.HttpRefused(503, retryAfterMs = null), relay),
        )
        assertEquals(
            LinkState.Reconnecting(2, "Tunnel refused (530 address unreachable)"),
            of(DisconnectReason.HttpRefused(530, retryAfterMs = null), tunnel),
        )
        assertEquals(
            LinkState.Reconnecting(2, "Handshake failed: the computer's key does not match · Relay"),
            of(DisconnectReason.E2ee(E2eeFailure.HostKeyMismatch), relay),
        )
        assertEquals(LinkState.Reconnecting(2, "Handshake timed out"), of(DisconnectReason.HandshakeTimeout, null))
    }

    @Test
    fun aRetryNamesTheKindsOfPlainRouteItSkips() {
        val relay = StoredRoute(url = "https://connect.example.dev", kind = ConnectRouteKind.RELAY)
        val off = listOf(
            StoredRoute(url = "http://100.100.118.254:8080", kind = ConnectRouteKind.TAILNET),
            StoredRoute(url = "http://172.17.0.1:8080", kind = ConnectRouteKind.LAN),
            StoredRoute(url = "http://45.8.133.206:8080", kind = ConnectRouteKind.LAN),
        )
        val state = HostSessionState(
            "h", HostStatus.Reconnecting(5, DisconnectReason.HttpRefused(503, retryAfterMs = null)), relay,
            write = false, approvalCode = null, plainRoutesOff = off,
        )

        assertEquals(LinkState.Reconnecting(5, "Relay refused (503 computer offline)", listOf("Tailnet", "LAN")), LinkState.of(state))
    }
}
