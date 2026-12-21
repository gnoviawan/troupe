package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.DeviceAccess
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The request to make changes rides the signed `authenticate` reply (`payloads.rs`
 * `DeviceAuthenticateReply`), and the owner's answer reaches the phone as a `1012` close
 * followed by a fresh sign-in (`src-tauri/src/web/auth/devices.rs` `approve_device`,
 * `cancel_device_sockets_except`).
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ChangesRequestAuthTest {
    @Test
    fun a_view_only_sign_in_keeps_the_open_request_and_its_code() = runTest {
        val host = FakeHost().apply {
            write = false
            access = "view-only"
            changesRequested = true
            approvalCode = "482913"
        }
        val h = Harness(this, host).start()
        val connected = h.connected()
        assertEquals(ChangesRequestAuth(requested = true, canRequest = false, code = "482913"), connected.session.changes)
        assertFalse("the code stays out of the state's text", "482913" in connected.toString())
        h.finish()
    }

    @Test
    fun a_device_that_may_ask_says_so_and_carries_no_code() = runTest {
        val host = FakeHost().apply {
            write = false
            access = "view-only"
            canRequestChanges = true
        }
        val h = Harness(this, host).start()
        assertEquals(ChangesRequestAuth(requested = false, canRequest = true, code = null), h.connected().session.changes)
        h.finish()
    }

    @Test
    fun approval_arrives_as_a_1012_and_a_full_control_sign_in() = runTest {
        val host = FakeHost().apply {
            write = false
            access = "view-only"
            changesRequested = true
        }
        val h = Harness(this, host).start()
        assertEquals(DeviceAccess.ViewOnly, h.connected().session.device.access)

        host.write = true
        host.access = "full-control"
        host.changesRequested = false
        h.conn().close(1012, "device access changed")
        h.settle()
        assertEquals(DisconnectReason.AccessChanged, (h.state as ConnectionState.Reconnecting).reason)
        h.settle(1_000)

        val approved = h.connected()
        assertTrue(approved.write)
        assertEquals(DeviceAccess.FullControl, approved.session.device.access)
        assertEquals(ChangesRequestAuth.None, approved.session.changes)
        h.finish()
    }
}
