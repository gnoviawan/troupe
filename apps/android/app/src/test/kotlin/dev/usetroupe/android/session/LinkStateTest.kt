package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.session.HostSessionState
import dev.usetroupe.android.core.data.session.HostStatus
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
}
