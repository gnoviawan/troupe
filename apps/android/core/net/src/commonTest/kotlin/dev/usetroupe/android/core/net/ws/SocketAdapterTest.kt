package dev.usetroupe.android.core.net.ws

import kotlin.test.Test
import kotlin.test.assertEquals

/** The failure mapping both platform socket adapters share. */
class SocketAdapterTest {
    @Test
    fun a_refused_upgrade_carries_its_status_and_retry_after_in_milliseconds() {
        assertEquals(DisconnectReason.HttpRefused(429, 30_000), upgradeFailure(429, " 30 ", "ignored"))
        assertEquals(DisconnectReason.HttpRefused(503, null), upgradeFailure(503, "soon", "ignored"))
        assertEquals(DisconnectReason.HttpRefused(401, null), upgradeFailure(401, null, "ignored"))
    }

    @Test
    fun no_status_or_a_completed_upgrade_is_a_transport_failure() {
        assertEquals(DisconnectReason.Transport("connection reset"), upgradeFailure(null, null, "connection reset"))
        assertEquals(DisconnectReason.Transport("eof"), upgradeFailure(101, "30", "eof"))
    }
}
