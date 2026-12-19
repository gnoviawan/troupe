package dev.usetroupe.android.core.net.connect

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class ConnectUrlTest {
    @Test
    fun stripsTrailingSlashesAndPathsToTheOrigin() {
        assertEquals(
            "https://connect.usetroupe.dev",
            normalizeConnectBaseUrl("https://connect.usetroupe.dev/"),
        )
        assertEquals(
            "https://connect.usetroupe.dev",
            normalizeConnectBaseUrl("https://Connect.UseTroupe.dev/some/path?x=1"),
        )
        assertEquals(
            "https://connect.usetroupe.dev:8443",
            normalizeConnectBaseUrl("https://connect.usetroupe.dev:8443"),
        )
    }

    @Test
    fun allowsPlainHttpOnlyOnLoopback() {
        assertEquals("http://127.0.0.1:8080", normalizeConnectBaseUrl("http://127.0.0.1:8080/"))
        assertEquals("http://localhost:8080", normalizeConnectBaseUrl("http://localhost:8080"))
        assertThrows(IllegalArgumentException::class.java) {
            normalizeConnectBaseUrl("http://connect.example.com")
        }
    }

    @Test
    fun rejectsCredentialsAndNonHttpSchemes() {
        assertThrows(IllegalArgumentException::class.java) {
            normalizeConnectBaseUrl("https://user:pass@connect.example.com")
        }
        assertThrows(IllegalArgumentException::class.java) {
            normalizeConnectBaseUrl("ftp://connect.example.com")
        }
        assertThrows(IllegalArgumentException::class.java) { normalizeConnectBaseUrl("  ") }
    }
}
