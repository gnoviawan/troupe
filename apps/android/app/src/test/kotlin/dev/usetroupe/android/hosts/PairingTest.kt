package dev.usetroupe.android.hosts

import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.crypto.HostFingerprint
import dev.usetroupe.android.fakes.Fixtures
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.URLEncoder
import java.util.Base64

class PairingTest {
    private val spki = Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(91) { it.toByte() })
    private val key = HostFingerprint.of(spki)
    private val relay = "https://connect.usetroupe.dev/relay/host-a"
    private val fields = "pair=ABCD-1234&host=host-a&key=$key&spki=$spki&relay=${URLEncoder.encode(relay, "UTF-8")}"

    @Test
    fun parsesTheAppLink() {
        val link = PairingDeepLink.parse("https://app.usetroupe.dev/pair#$fields")!!
        assertEquals("ABCD-1234", link.pairingCode)
        assertEquals("host-a", link.hostId)
        assertEquals(spki, link.hostPublicSpki)
        assertEquals(relay, link.relayUrl)
        assertTrue(link.isRelay)
    }

    @Test
    fun parsesTheCustomSchemeInTheFragmentOrTheQuery() {
        val fromFragment = PairingDeepLink.parse("troupe://pair#$fields")
        val fromQuery = PairingDeepLink.parse("troupe://pair?$fields")
        assertEquals("host-a", fromFragment?.hostId)
        assertEquals("host-a", fromQuery?.hostId)
        assertEquals(fromFragment?.pairingCode, fromQuery?.pairingCode)
    }

    @Test
    fun rejectsLinksThatAreNotPairingLinks() {
        assertNull(PairingDeepLink.parse("troupe://settings#$fields"))
        assertNull(PairingDeepLink.parse("troupe://pair"))
        assertNull(PairingDeepLink.parse("https://app.usetroupe.dev/pair"))
        assertNull(PairingDeepLink.parse("https://app.usetroupe.dev/pair#pair=ABCD"))
        assertNull(PairingDeepLink.parse("not a link"))
    }

    @Test
    fun aRelayLinkWithAMatchingKeyEnrollsOverTheRelay() {
        val plan = PairingPlan.of(PairingDeepLink.parse("troupe://pair#$fields")!!, existing = null)
        plan as PairingPlan.Enroll
        assertEquals(ConnectRouteKind.RELAY, plan.routeKind)
        assertEquals(relay, plan.routeUrl)
        assertEquals(spki, plan.spki)
    }

    @Test
    fun aRelayLinkWhoseKeyDoesNotHashToTheFingerprintIsRefused() {
        val other = Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(91) { 7 })
        val link = PairingDeepLink.parse("troupe://pair#${fields.replace("spki=$spki", "spki=$other")}")!!
        assertEquals(PairingPlan.ERROR_UNTRUSTED, (PairingPlan.of(link, null) as PairingPlan.Refused).message)
    }

    @Test
    fun aRelayLinkForAHostPinnedToAnotherKeyIsRefused() {
        val link = PairingDeepLink.parse("troupe://pair#$fields")!!
        val saved = Fixtures.host("host-a", "Studio")
        assertEquals(PairingPlan.ERROR_KEY_CHANGED, (PairingPlan.of(link, saved) as PairingPlan.Refused).message)
    }

    @Test
    fun aDirectLinkNeedsAHostThisDeviceAlreadyPins() {
        val direct = PairingDeepLink.parse("https://studio.example.com/#pair=ABCD-1234&host=host-a&key=$key")!!
        assertEquals(PairingPlan.ERROR_DIRECT_UNKNOWN, (PairingPlan.of(direct, null) as PairingPlan.Refused).message)

        val pinned = Fixtures.host("host-a", "Studio").copy(pinnedPublicSpki = spki, fingerprint = key)
        val plan = PairingPlan.of(direct, pinned) as PairingPlan.Enroll
        assertEquals(ConnectRouteKind.CUSTOM, plan.routeKind)
        assertEquals("Studio", plan.name)
    }

    @Test
    fun aDirectLinkToANewHostPinsTheProbedKeyOnlyWhenItMatchesTheFingerprint() {
        val direct = PairingDeepLink.parse("http://10.0.2.2:8188/#pair=ABCD-1234&host=host-a&key=$key")!!
        val plan = PairingPlan.of(direct, existing = null, probedSpki = spki) as PairingPlan.Enroll
        assertEquals(spki, plan.spki)
        assertEquals(ConnectRouteKind.LAN, plan.routeKind)
        assertEquals("http://10.0.2.2:8188/", plan.routeUrl)

        val other = Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(91) { 7 })
        assertEquals(
            PairingPlan.ERROR_DIRECT_UNKNOWN,
            (PairingPlan.of(direct, existing = null, probedSpki = other) as PairingPlan.Refused).message,
        )
    }
}
