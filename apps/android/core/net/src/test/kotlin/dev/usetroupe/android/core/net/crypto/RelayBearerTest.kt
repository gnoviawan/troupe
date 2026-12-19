package dev.usetroupe.android.core.net.crypto

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

/** Ports of Rune `apps/rune/crates/client/src/relay_bearer_tests.rs`. */
class RelayBearerTest {
    private val issuer = "https://connect.example.com"

    private fun bearer(token: String, connectUrl: String = issuer) = RelayBearer(token, connectUrl)

    @Test
    fun rune_relay_bearer_tests_a_relay_socket_on_the_issuer_origin_offers_the_session() {
        val b = bearer("tcs_abc.DEF-1~_")
        assertEquals(
            listOf("troupe-relay.v1", "troupe-connect-bearer.tcs_abc.DEF-1~_"),
            RelayBearer.subprotocols("wss://connect.example.com/v1/relay/host-b/ws", b),
        )
        assertNotNull(
            "case and the default port do not change the origin",
            RelayBearer.subprotocols("wss://Connect.Example.com:443/v1/relay/host-b/terminal/ws", b),
        )
        assertEquals(
            "Bearer tcs_abc.DEF-1~_",
            RelayBearer.authorizationHeader("wss://connect.example.com/v1/relay/host-b/ws", b),
        )
    }

    @Test
    fun rune_relay_bearer_tests_no_session_offers_nothing() {
        assertNull(RelayBearer.subprotocols("wss://connect.example.com/v1/relay/host-b/ws", null))
        assertNull(RelayBearer.subprotocols("wss://connect.example.com/v1/relay/host-b/ws", bearer("")))
        assertNull(RelayBearer.authorizationHeader("wss://connect.example.com/v1/relay/host-b/ws", null))
        assertNull(RelayBearer.authorizationHeader("wss://connect.example.com/v1/relay/host-b/ws", bearer("")))
    }

    @Test
    fun rune_relay_bearer_tests_a_socket_off_the_issuer_origin_never_gets_the_token() {
        val b = bearer("tcs_abc")
        for (url in listOf(
            "wss://other-connect.example.com/v1/relay/host-b/ws",
            "wss://connect.example.com:8443/v1/relay/host-b/ws",
            "ws://connect.example.com/v1/relay/host-b/ws",
            "wss://user@connect.example.com/v1/relay/host-b/ws",
        )) {
            assertNull(url, RelayBearer.subprotocols(url, b))
            assertNull(url, RelayBearer.authorizationHeader(url, b))
        }
    }

    @Test
    fun rune_relay_bearer_tests_a_direct_socket_never_gets_the_token() {
        val b = bearer("tcs_abc")
        assertNull(RelayBearer.subprotocols("wss://connect.example.com/ws", b))
        assertNull(RelayBearer.subprotocols("ws://192.168.1.20:4317/ws", b))
        assertNull(RelayBearer.authorizationHeader("wss://connect.example.com/ws", b))
        val local = bearer("tcs_abc", "http://localhost:8787")
        assertNull("the same host, not a relay path", RelayBearer.subprotocols("ws://localhost:4317/ws", local))
    }

    @Test
    fun rune_relay_bearer_tests_a_loopback_issuer_over_http_works_for_local_development() {
        val b = bearer("tcs_abc", "http://localhost:8787")
        assertNotNull(RelayBearer.subprotocols("ws://localhost:8787/v1/relay/host-b/ws", b))
        val plain = bearer("tcs_abc", "http://connect.example.com")
        assertNull(RelayBearer.subprotocols("ws://connect.example.com/v1/relay/host-b/ws", plain))
    }

    @Test
    fun rune_relay_bearer_tests_a_token_a_subprotocol_cannot_carry_is_not_sent() {
        for (token in listOf("tcs abc", "tcs,abc", "tcs/abc", "tcs=abc", "tcs\r\nX-Evil: 1")) {
            val b = bearer(token)
            assertNull(token, RelayBearer.subprotocols("wss://connect.example.com/v1/relay/host-b/ws", b))
            assertNull(token, RelayBearer.authorizationHeader("wss://connect.example.com/v1/relay/host-b/ws", b))
        }
    }

    @Test
    fun rune_relay_bearer_tests_debug_hides_the_token() {
        val shown = bearer("tcs_secret").toString()
        assertFalse(shown, shown.contains("tcs_secret"))
    }
}
