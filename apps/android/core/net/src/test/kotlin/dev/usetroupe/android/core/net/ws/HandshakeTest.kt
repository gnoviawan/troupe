package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.DeviceId
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** authChallenge -> signed authenticate -> Connected / PendingApproval / Refused (protocol.md §2.2; connect-relay §1.3). */
@OptIn(ExperimentalCoroutinesApi::class)
class HandshakeTest {
    @Test
    fun signs_the_challenge_with_the_stored_credential_and_connects() = runTest {
        val h = Harness(this).start()
        val connected = h.connected()
        assertTrue(connected.write)
        assertEquals("host-fixture", connected.session.host.id)
        assertEquals(listOf(ConnectionState.Offline, ConnectionState.Connecting, ConnectionState.Authenticating), h.states.take(3))

        val payload = h.host.authPayloads.single()
        assertTrue("the fake host verified the P1363 signature over the transcript", h.host.signatureFailures.isEmpty())
        assertEquals(7, payload.protocolVersion)
        assertEquals(2, payload.version)
        assertEquals(DeviceId("device-approved"), payload.deviceId)
        assertEquals("cred-0", payload.credential)
        assertEquals(h.signer.publicSpki, payload.publicSpki)
        assertEquals("client-1", payload.clientInstanceId)
        assertEquals("android", payload.platform)
        assertEquals("Pixel 8", payload.name)
        assertNull(payload.connectGrant)
        assertEquals(listOf("wss://host.example/ws" to emptyMap<String, String>()), h.sockets.opened)
        h.finish()
    }

    @Test
    fun enrolls_with_a_connect_grant_and_persists_the_issued_credential() = runTest {
        val store = RecordingCredentialStore(initial = null)
        val host = FakeHost().apply { issueCredential = "cred-new" }
        val h = Harness(this, host, store, enrollment = { EnrollmentSecret.ConnectGrant("grant-1") }).start()
        h.connected()
        val payload = host.authPayloads.single()
        assertEquals("grant-1", payload.connectGrant)
        assertNull(payload.credential)
        assertEquals("the install id stands in until the host assigns one", DeviceId("install-1"), payload.deviceId)
        assertEquals(listOf(HostCredential(DeviceId("device-approved"), "cred-new")), store.saved)
        h.finish()
    }

    @Test
    fun no_credential_and_no_enrollment_secret_is_refused() = runTest {
        val h = Harness(this, store = RecordingCredentialStore(initial = null)).start()
        h.assertState(ConnectionState.Refused(RefusalReason.NoCredential))
        assertTrue(h.host.authPayloads.isEmpty())
        h.finish()
    }

    @Test
    fun revoked_refusal_clears_trust_and_stops() = runTest {
        val host = FakeHost().apply { refuseAuth = "AUTH_REVOKED" }
        val h = Harness(this, host).start()
        h.assertState(ConnectionState.Refused(RefusalReason.Revoked("AUTH_REVOKED")))
        assertEquals(listOf<RefusalReason>(RefusalReason.Revoked("AUTH_REVOKED")), h.store.cleared)
        h.settle(60_000)
        assertEquals("no reconnect after a terminal refusal", 1, host.connections.size)
        h.finish()
    }

    @Test
    fun unknown_credential_asks_for_a_re_pair() = runTest {
        val host = FakeHost().apply { refuseAuth = "AUTH_UNKNOWN_CREDENTIAL" }
        val h = Harness(this, host).start()
        h.assertState(ConnectionState.Refused(RefusalReason.RePair("AUTH_UNKNOWN_CREDENTIAL")))
        assertEquals(1, h.store.cleared.size)
        h.finish()
    }

    @Test
    fun protocol_mismatch_and_remote_policy_off_are_terminal_without_clearing_trust() = runTest {
        val host = FakeHost().apply { refuseAuth = "protocol_version_mismatch" }
        val h = Harness(this, host).start()
        h.assertState(ConnectionState.Refused(RefusalReason.ProtocolMismatch("protocol_version_mismatch")))
        assertTrue(h.store.cleared.isEmpty())
        h.finish()

        val off = FakeHost().apply { refuseAuth = "REMOTE_POLICY_OFF" }
        val h2 = Harness(this, off).start()
        h2.assertState(ConnectionState.Refused(RefusalReason.RemotePolicyOff))
        assertTrue(h2.store.cleared.isEmpty())
        h2.finish()
    }

    @Test
    fun expired_nonce_retries_on_a_fresh_socket() = runTest {
        val host = FakeHost().apply { refuseAuth = "AUTH_EXPIRED" }
        val h = Harness(this, host).start()
        val reconnecting = h.state as ConnectionState.Reconnecting
        assertEquals(DisconnectReason.AuthRetry("AUTH_EXPIRED"), reconnecting.reason)
        host.refuseAuth = null
        h.settle(1_000)
        h.connected()
        assertEquals(2, host.connections.size)
        h.finish()
    }

    @Test
    fun a_challenge_for_another_host_key_is_refused_before_signing() = runTest {
        val host = FakeHost().apply { claimedSpki = FakeHost().identity.publicSpki }
        val h = Harness(this, host).start()
        h.assertState(ConnectionState.Refused(RefusalReason.HostKeyChanged))
        assertTrue("no credential left the device", host.authPayloads.isEmpty())
        assertTrue(h.store.cleared.isEmpty())
        h.finish()
    }

    @Test
    fun a_challenge_for_another_host_id_is_refused() = runTest {
        val host = FakeHost(hostId = "host-other")
        val h = Harness(this, host = host)
        // Pin a different host id than the one the socket answers as.
        val pinned = HostConnection(
            pin = HostPin("host-fixture", host.identity.publicSpki),
            route = HostRoute.Direct("wss://host.example"),
            identity = DeviceIdentity(h.signer, DeviceId("install-1"), "client-1"),
            credentials = h.store,
            sockets = h.sockets,
            dispatcher = kotlinx.coroutines.test.StandardTestDispatcher(testScheduler),
            clock = { testScheduler.currentTime },
        )
        pinned.start()
        h.settle()
        assertEquals(ConnectionState.Refused(RefusalReason.HostIdMismatch("host-other")), pinned.state.value)
        pinned.close()
        h.finish()
    }

    @Test
    fun a_missing_challenge_fails_the_socket_after_two_seconds() = runTest {
        val host = FakeHost().apply { sendChallenge = false }
        val h = Harness(this, host).start()
        h.assertState(ConnectionState.Authenticating)
        h.settle(1_900)
        h.assertState(ConnectionState.Authenticating)
        h.settle(200)
        assertEquals(DisconnectReason.ChallengeMissing, (h.state as ConnectionState.Reconnecting).reason)
        assertTrue(host.authPayloads.isEmpty())
        h.finish()
    }

    @Test
    fun an_unanswered_authenticate_times_out_with_the_handshake_budget() = runTest {
        val host = FakeHost()
        host.handlers["authenticate"] = { _, _ -> }
        val h = Harness(this, host).start()
        h.settle(9_800)
        h.assertState(ConnectionState.Authenticating)
        h.settle(300)
        assertEquals(DisconnectReason.HandshakeTimeout, (h.state as ConnectionState.Reconnecting).reason)
        h.finish()
    }

    @Test
    fun close_4001_after_connect_is_revocation() = runTest {
        val h = Harness(this).start()
        h.connected()
        h.conn().close(4001, "device revoked")
        h.settle()
        h.assertState(ConnectionState.Refused(RefusalReason.Revoked("4001")))
        assertEquals(1, h.store.cleared.size)
        h.settle(30_000)
        assertEquals(1, h.host.connections.size)
        h.finish()
    }

    @Test
    fun close_1012_after_connect_reauthenticates() = runTest {
        val h = Harness(this).start()
        h.connected()
        h.conn().close(1012, "device access changed")
        h.settle()
        assertEquals(DisconnectReason.AccessChanged, (h.state as ConnectionState.Reconnecting).reason)
        h.settle(1_000)
        h.connected()
        assertEquals(2, h.host.authPayloads.size)
        assertTrue(h.store.cleared.isEmpty())
        h.finish()
    }

    @Test
    fun a_view_only_device_connects_without_write() = runTest {
        val host = FakeHost().apply { write = false }
        val h = Harness(this, host).start()
        assertEquals(false, h.connected().write)
        h.finish()
    }

    @Test
    fun pending_device_polls_auth_status_every_second_then_reconnects_when_approved() = runTest {
        val host = FakeHost().apply {
            approval = "pending"
            approvalCode = "482913"
            authStatuses += listOf("pending", "pending", "approved")
        }
        val h = Harness(this, host).start()
        h.assertState(ConnectionState.PendingApproval("482913"))
        h.settle(1_000)
        assertEquals(1, host.requests("get_auth_status").size)
        h.settle(1_000)
        assertEquals(2, host.requests("get_auth_status").size)
        host.approval = "approved"
        h.settle(1_000)
        // Approved: the socket closes and a fresh one signs in with the stored credential.
        assertEquals(2, host.connections.size)
        assertTrue(host.connections[0].closed)
        h.connected()
        assertTrue(h.states.none { it is ConnectionState.Reconnecting })
        h.finish()
    }

    @Test
    fun pending_device_that_is_rejected_clears_trust() = runTest {
        val host = FakeHost().apply {
            approval = "pending"
            authStatuses += "rejected"
        }
        val h = Harness(this, host).start()
        h.settle(1_000)
        h.assertState(ConnectionState.Refused(RefusalReason.Rejected("DEVICE_REJECTED")))
        assertEquals(1, h.store.cleared.size)
        h.finish()
    }

    @Test
    fun pending_poll_errors_that_are_not_terminal_keep_polling() = runTest {
        val host = FakeHost().apply { approval = "pending" }
        var calls = 0
        host.handlers["get_auth_status"] = { c, r ->
            calls++
            if (calls == 1) c.err(r.id, "rate_limited") else c.err(r.id, "DEVICE_REVOKED")
        }
        val h = Harness(this, host).start()
        h.settle(1_000)
        assertTrue(h.state is ConnectionState.PendingApproval)
        h.settle(1_000)
        h.assertState(ConnectionState.Refused(RefusalReason.Revoked("DEVICE_REVOKED")))
        h.finish()
    }
}
