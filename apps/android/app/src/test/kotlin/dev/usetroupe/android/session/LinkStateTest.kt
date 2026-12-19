package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.data.session.HostSessionState
import dev.usetroupe.android.core.data.session.HostStatus
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.crypto.E2eeFailure
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.RefusalReason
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
            LinkState.Reconnecting(2, "Handshake failed: host key mismatch · Relay"),
            of(DisconnectReason.E2ee(E2eeFailure.HostKeyMismatch), relay),
        )
        assertEquals(LinkState.Reconnecting(2, "Handshake timed out"), of(DisconnectReason.HandshakeTimeout, null))
    }
}
