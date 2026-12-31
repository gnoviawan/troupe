package dev.usetroupe.android.core.net

import dev.usetroupe.android.core.model.platform.parseUri
import dev.usetroupe.android.core.net.ws.HostRoute
import dev.usetroupe.android.core.net.ws.RouteTarget
import dev.usetroupe.android.core.net.ws.RouteTargets
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import platform.Foundation.*

/** The computer the app checks is the one Foundation reads in the address that `NSURLSession` gets. */
class CheckedAddressTest {
    private val random = Random(16)
    private val parts = listOf("a", "evil.com", "good.com", "7", "10.0.0.1", "[::1]", ".", ".", "-", "_", ":", ":80", ":443", "@", "%2F", "%40", "%", "/", "\\", "?", "#", "\t", "\n", " ", "é", "x")

    @Test
    fun theSocketGoesToTheCheckedComputer() {
        var sockets = 0
        repeat(100_000) {
            val scheme = listOf("https", "http").random(random)
            val raw = "$scheme://" + List(random.nextInt(7)) { parts.random(random) }.joinToString("")
            val target = RouteTargets.resolve(HostRoute.Direct(raw, allowInsecureLan = true))
            if (target is RouteTarget.Socket) {
                sockets++
                val checked = assertNotNull(parseUri(raw.trim()), raw)
                val address = assertNotNull(NSURL.URLWithString(target.url), raw)
                assertEquals(checked.host?.removeSurrounding("[", "]"), address.host, raw)
                assertEquals(checked.port.takeUnless { it == -1 || it == if (scheme == "https") 443 else 80 }, address.port?.intValue, raw)
                assertEquals("/ws", address.path, raw)
                assertNull(address.user, raw)
            }
        }
        // Else the parts are too wild to prove a thing.
        assertTrue(sockets > 5_000, "$sockets")
    }
}
