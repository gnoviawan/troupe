package dev.usetroupe.android.core.net.log

import dev.usetroupe.android.core.net.crypto.E2eeFailure
import dev.usetroupe.android.core.net.ws.ConnectionText
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.RefusalReason
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class ConnectionLogTest {
    private val sunk = mutableListOf<String>()

    @Before
    fun setUp() {
        ConnectionLog.clear()
        ConnectionLog.sink = { sunk += it }
        ConnectionLog.clock = { 3_723_004L }
    }

    @After
    fun tearDown() {
        ConnectionLog.clear()
    }

    @Test
    fun linesBelongToTheirHostAndCarryTheirTime() {
        ConnectionLog.record("host-a", "session#1 open relay wss://connect.example.dev/v1/relay/0f8d3c52-6a0e-4c43-9a51-8f5b3c7f2e11/ws")
        ConnectionLog.record("host-b", "session#2 open direct wss://studio.example.dev/ws")
        ConnectionLog.record(null, "fleet failed: 503")

        val lines = ConnectionLog.lines("host-a")
        assertEquals(
            listOf(
                "01:02:03.004 [host-a] session#1 open relay wss://connect.example.dev/v1/relay/0f8d3c52-6a0e-4c43-9a51-8f5b3c7f2e11/ws",
                "01:02:03.004 fleet failed: 503",
            ),
            lines,
        )
        assertEquals(3, sunk.size)
    }

    @Test
    fun onlyTheNewestLinesAreKept() {
        repeat(ConnectionLog.CAPACITY + 10) { ConnectionLog.record("host-a", "step $it") }
        val lines = ConnectionLog.lines("host-a", limit = ConnectionLog.CAPACITY + 50)
        assertEquals(ConnectionLog.CAPACITY, lines.size)
        assertTrue(lines.last().endsWith("step ${ConnectionLog.CAPACITY + 9}"))
        assertEquals(200, ConnectionLog.lines("host-a").size)
    }

    @Test
    fun secretsNeverReachTheLog() {
        val token = "tcs_" + "A".repeat(43)
        val key = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE" + "b".repeat(60)
        ConnectionLog.record("host-a", "header Bearer $token key=$key")

        val line = ConnectionLog.lines("host-a").single()
        assertFalse(line, line.contains(token))
        assertFalse(line, line.contains(key))
        assertFalse(sunk.single(), sunk.single().contains("AAAAAAAAAA"))
        assertTrue(line, line.contains("<redacted>"))
    }

    @Test
    fun failuresReadAsShortSentences() {
        assertEquals("Relay refused (503 computer offline)", ConnectionText.reason(DisconnectReason.HttpRefused(503, null), via = "Relay"))
        assertEquals("Server refused (401)", ConnectionText.reason(DisconnectReason.HttpRefused(401, null)))
        assertEquals("Closed (1008 e2ee) · Relay", ConnectionText.reason(DisconnectReason.Closed(1008, "e2ee"), via = "Relay"))
        assertEquals("Handshake failed: bad signature from the computer", ConnectionText.reason(DisconnectReason.E2ee(E2eeFailure.InvalidSignature)))
        assertEquals("Not paired and no Connect grant", ConnectionText.refusal(RefusalReason.NoCredential))
    }
}
